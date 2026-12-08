//! Draw lists for the greeter.
//!
//! A [`Scene`] is built from application state without touching a GPU or a font,
//! which keeps the UI layout testable. The renderer turns it into vertices,
//! measuring text with the glyph atlas as it goes.

use crate::ui::{Color, Rect};


/// A rectangle filled with `color`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    pub rect: Rect,
    pub color: Color,
}

/// Horizontal placement of a label inside its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
}

/// A run of text.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    pub size: f32,
    pub color: Color,
    /// Top-left corner of the text box.
    pub pos: (f32, f32),
    pub align: Align,
    /// When set, `pos.0` is the centre of this width for `Align::Center`.
    pub width: Option<f32>,
    /// Clip the text to this many pixels instead of overrunning the box.
    pub max_width: Option<f32>,
    /// Keep the end of the text rather than its start when clipping.
    pub keep_tail: bool,
}

impl Label {
    pub fn new(text: impl Into<String>, pos: (f32, f32), size: f32, color: Color) -> Self {
        Self {
            text: text.into(),
            size,
            color,
            pos,
            align: Align::Left,
            width: None,
            max_width: None,
            keep_tail: false,
        }
    }

    /// Truncate to `max_width` pixels, keeping the start of the text.
    pub fn clipped(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self
    }

    /// Truncate to `max_width` pixels, keeping the end of the text (for fields
    /// where the caret must stay visible).
    pub fn clipped_tail(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self.keep_tail = true;
        self
    }

    pub fn centered(mut self, width: f32) -> Self {
        self.align = Align::Center;
        self.width = Some(width);
        self
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Scene {
    pub quads: Vec<Quad>,
    pub labels: Vec<Label>,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rect(&mut self, rect: Rect, color: Color) {
        self.quads.push(Quad { rect, color });
    }

    pub fn label(&mut self, label: Label) {
        self.labels.push(label);
    }

    #[allow(dead_code)] // used by the tests below
    pub fn is_empty(&self) -> bool {
        self.quads.is_empty() && self.labels.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_collects_quads_and_labels_in_order() {
        let mut scene = Scene::new();
        assert!(scene.is_empty());

        scene.rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::rgba(1.0, 1.0, 1.0, 1.0));
        scene.label(Label::new("hi", (0.0, 0.0), 12.0, Color::rgba(0.0, 0.0, 0.0, 1.0)));

        assert!(!scene.is_empty());
        assert_eq!(scene.quads.len(), 1);
        assert_eq!(scene.labels.len(), 1);
        assert_eq!(scene.labels[0].text, "hi");
    }

    #[test]
    fn centered_labels_carry_their_box_width() {
        let label = Label::new("title", (50.0, 10.0), 20.0, Color::rgba(1.0, 1.0, 1.0, 1.0)).centered(100.0);
        assert_eq!(label.align, Align::Center);
        assert_eq!(label.width, Some(100.0));
        assert_eq!(label.max_width, None, "unclipped by default");

        let clipped = Label::new("x", (0.0, 0.0), 12.0, Color::rgba(1.0, 1.0, 1.0, 1.0)).clipped(40.0);
        assert_eq!(clipped.max_width, Some(40.0));
        assert!(!clipped.keep_tail);

        let tail = Label::new("x", (0.0, 0.0), 12.0, Color::rgba(1.0, 1.0, 1.0, 1.0)).clipped_tail(40.0);
        assert!(tail.keep_tail);
    }
}
