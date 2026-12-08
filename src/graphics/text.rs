//! Glyph rasterisation into a single-channel texture atlas.
//!
//! Every glyph the UI uses is packed into one R8 texture; a 1x1 white pixel at
//! the atlas origin lets solid rectangles share the same pipeline and shader.

use fontdue::{Font, FontSettings};
use std::collections::HashMap;

pub const ATLAS_SIZE: u32 = 1024;

/// A glyph packed into the atlas.
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    /// UV rectangle in atlas pixels: `[x, y, width, height]`.
    pub uv: [f32; 4],
    pub width: u32,
    pub height: u32,
    pub advance: f32,
    /// Offset from the text origin to the glyph's top-left corner.
    pub bearing_x: f32,
    pub bearing_y: f32,
}

pub struct TextEngine {
    font: Font,
    atlas: Vec<u8>,
    /// Next free position in the current shelf.
    shelf_x: u32,
    shelf_y: u32,
    shelf_height: u32,
    glyphs: HashMap<(char, u32), Glyph>,
    /// UV of the fully opaque white pixel.
    white_uv: [f32; 4],
    /// Set when new glyphs were packed and the GPU copy is stale.
    dirty: bool,
}

impl TextEngine {
    pub fn new(font_data: &[u8]) -> Result<Self, String> {
        let font = Font::from_bytes(font_data, FontSettings::default())
            .map_err(|e| format!("failed to load font: {}", e))?;

        let mut atlas = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize];
        // Reserve the top-left pixel as opaque white.
        atlas[0] = 255;

        Ok(Self {
            font,
            atlas,
            shelf_x: 1,
            shelf_y: 0,
            shelf_height: 1,
            glyphs: HashMap::new(),
            white_uv: [0.0, 0.0, 1.0, 1.0],
            dirty: true,
        })
    }

    pub fn atlas(&self) -> &[u8] {
        &self.atlas
    }

    pub fn white_uv(&self) -> [f32; 4] {
        self.white_uv
    }

    /// Shorten `text` so it fits in `max_width`.
    ///
    /// `keep_tail` drops characters from the front, which is what an editable
    /// field wants (the caret stays visible); otherwise the text is truncated
    /// and an ellipsis is appended.
    pub fn fit_text(&mut self, text: &str, size: f32, max_width: f32, keep_tail: bool) -> String {
        let advance = |engine: &mut Self, c: char| -> f32 {
            engine.glyph(c, size).map(|g| g.advance).unwrap_or(0.0)
        };

        let total: f32 = text.chars().map(|c| advance(self, c)).sum();
        if total <= max_width {
            return text.to_string();
        }

        if keep_tail {
            // Walk backwards from the end, keeping the suffix that fits.
            let mut width = 0.0;
            let mut kept = Vec::new();
            for c in text.chars().rev() {
                let w = advance(self, c);
                if width + w > max_width {
                    break;
                }
                width += w;
                kept.push(c);
            }
            kept.reverse();
            return kept.into_iter().collect();
        }

        let ellipsis = '…';
        let ellipsis_width = advance(self, ellipsis);
        let budget = (max_width - ellipsis_width).max(0.0);

        let mut width = 0.0;
        let mut out = String::new();
        for c in text.chars() {
            let w = advance(self, c);
            if width + w > budget {
                break;
            }
            width += w;
            out.push(c);
        }
        out.push(ellipsis);
        out
    }

    /// Whether the atlas changed since the last upload.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// Distance from the top of a line box to the baseline.
    pub fn ascent(&self, size: f32) -> f32 {
        self.font
            .horizontal_line_metrics(size)
            .map(|metrics| metrics.ascent)
            .unwrap_or(size * 0.8)
    }

    #[allow(dead_code)] // used once multi-line text lands
    pub fn line_height(&self, size: f32) -> f32 {
        self.font
            .horizontal_line_metrics(size)
            .map(|metrics| metrics.ascent - metrics.descent + metrics.line_gap)
            .unwrap_or(size * 1.2)
    }

    /// Width of `text` in pixels at `size`.
    pub fn measure(&mut self, text: &str, size: f32) -> f32 {
        text.chars()
            .map(|c| self.glyph(c, size).map(|g| g.advance).unwrap_or(0.0))
            .sum()
    }

    /// Glyph for a character at a pixel size, rasterising and packing it if needed.
    pub fn glyph(&mut self, c: char, size: f32) -> Option<Glyph> {
        let size_px = size.round().max(1.0) as u32;
        if let Some(glyph) = self.glyphs.get(&(c, size_px)) {
            return Some(*glyph);
        }

        let (metrics, bitmap) = self.font.rasterize(c, size_px as f32);
        let width = metrics.width as u32;
        let height = metrics.height as u32;

        // Glyphs without a bitmap (spaces, control characters) still advance
        // the pen, so they get an entry that draws nothing.
        if width == 0 || height == 0 {
            let glyph = Glyph {
                uv: [0.0, 0.0, 0.0, 0.0],
                width: 0,
                height: 0,
                advance: metrics.advance_width,
                bearing_x: metrics.xmin as f32,
                bearing_y: 0.0,
            };
            self.glyphs.insert((c, size_px), glyph);
            return Some(glyph);
        }

        let (uv_x, uv_y) = self.allocate(width, height)?;

        // Copy the glyph bitmap into the atlas, row by row.
        for row in 0..height {
            let src = (row * width) as usize..((row + 1) * width) as usize;
            let dst_start = ((uv_y + row) * ATLAS_SIZE + uv_x) as usize;
            self.atlas[dst_start..dst_start + width as usize].copy_from_slice(&bitmap[src]);
        }

        let glyph = Glyph {
            uv: [uv_x as f32, uv_y as f32, width as f32, height as f32],
            width,
            height,
            advance: metrics.advance_width,
            bearing_x: metrics.xmin as f32,
            // fontdue reports ymin as the distance from the baseline up to the
            // bottom of the bitmap, so the top sits (ymin + height) above it.
            bearing_y: -(metrics.ymin as f32 + height as f32),
        };

        self.glyphs.insert((c, size_px), glyph);
        self.dirty = true;
        Some(glyph)
    }

    /// Shelf-pack a `width` x `height` block. Returns `None` when the atlas is full.
    fn allocate(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        if width == 0 || height == 0 {
            return None;
        }
        if self.shelf_x + width > ATLAS_SIZE {
            self.shelf_y += self.shelf_height + 1;
            self.shelf_x = 1;
            self.shelf_height = 0;
        }
        if self.shelf_y + height > ATLAS_SIZE {
            log::warn!("glyph atlas is full; dropping glyph");
            return None;
        }

        let position = (self.shelf_x, self.shelf_y);
        self.shelf_x += width + 1;
        self.shelf_height = self.shelf_height.max(height);
        Some(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font_bytes() -> Vec<u8> {
        // Any monospace TTF on a test machine works; skip if none is present.
        for path in [
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/TTF/FiraCodeNerdFont-Regular.ttf",
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                return bytes;
            }
        }
        Vec::new()
    }

    #[test]
    fn glyphs_are_packed_and_cached() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            eprintln!("no test font available, skipping");
            return;
        }

        let mut engine = TextEngine::new(&bytes).unwrap();
        let first = engine.glyph('A', 16.0).expect("glyph fits in the atlas");
        let second = engine.glyph('A', 16.0).unwrap();
        assert_eq!(first.uv, second.uv, "cached glyph must reuse its atlas slot");

        assert!(first.advance > 0.0);
        assert!(first.width > 0 && first.height > 0);
        assert!(engine.measure("A", 16.0) > 0.0);
        assert_eq!(engine.measure("", 16.0), 0.0);

        // The white pixel keeps solid rectangles opaque.
        let atlas = engine.atlas();
        assert_eq!(atlas[0], 255);
    }

    #[test]
    fn text_is_fitted_to_the_available_width() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let mut engine = TextEngine::new(&bytes).unwrap();
        let text = "abcdefghijklmnopqrstuvwxyz";

        // Fits: untouched.
        let wide = engine.measure(text, 16.0) + 1.0;
        assert_eq!(engine.fit_text(text, 16.0, wide, false), text);

        // Truncated with an ellipsis, and actually narrower than before.
        let narrow = engine.measure(text, 16.0) / 3.0;
        let fitted = engine.fit_text(text, 16.0, narrow, false);
        assert!(fitted.ends_with('…'));
        assert!(engine.measure(&fitted, 16.0) <= narrow + 0.5);

        // Tail kept for editable fields: the end of the text survives.
        let tail = engine.fit_text(text, 16.0, narrow, true);
        assert!(text.ends_with(&tail));
        assert!(tail.len() < text.len());
        assert!(engine.measure(&tail, 16.0) <= narrow + 0.5);
    }

    #[test]
    fn spacers_advance_without_drawing() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let mut engine = TextEngine::new(&bytes).unwrap();

        let space = engine.glyph(' ', 16.0).expect("space has metrics");
        assert_eq!(space.width, 0, "a space draws no pixels");
        assert!(space.advance > 0.0, "but it must move the pen");

        // Otherwise words collapse into each other.
        assert!(engine.measure("a b", 16.0) > engine.measure("ab", 16.0));
    }
}
