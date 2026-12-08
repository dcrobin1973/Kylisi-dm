use super::Rect;
use zeroize::Zeroize;

#[derive(Debug, Clone)]
pub struct InputField {
    /// Accepted for symmetry with the other UI types; the view computes field
    /// rectangles from the card layout instead.
    #[allow(dead_code)]
    pub rect: Rect,
    pub text: String,
    pub placeholder: String,
    pub is_password: bool,
    pub is_focused: bool,
    /// Cursor position in *characters*, not bytes.
    pub cursor_pos: usize,
    pub cursor_visible: bool,
    cursor_blink_timer: f32,
}

impl InputField {
    pub fn new(rect: Rect, placeholder: &str, is_password: bool) -> Self {
        Self {
            rect,
            text: String::new(),
            placeholder: placeholder.to_string(),
            is_password,
            is_focused: false,
            cursor_pos: 0,
            cursor_visible: true,
            cursor_blink_timer: 0.0,
        }
    }

    pub fn set_text(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
        self.cursor_pos = self.text.chars().count();
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.is_focused = focused;
        if focused {
            self.cursor_visible = true;
            self.cursor_blink_timer = 0.0;
        }
    }

    pub fn update(&mut self, dt: f32) {
        if self.is_focused {
            self.cursor_blink_timer += dt;
            if self.cursor_blink_timer >= 0.5 {
                self.cursor_blink_timer = 0.0;
                self.cursor_visible = !self.cursor_visible;
            }
        }
    }

    /// Number of characters (not bytes) in the field.
    fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    /// Byte offset of a character index, clamped to the end of the string.
    fn byte_index(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map(|(byte, _)| byte)
            .unwrap_or(self.text.len())
    }

    pub fn handle_char(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        let at = self.byte_index(self.cursor_pos);
        self.text.insert(at, c);
        self.cursor_pos += 1;
        self.cursor_visible = true;
        self.cursor_blink_timer = 0.0;
    }

    pub fn handle_backspace(&mut self) {
        if self.cursor_pos > 0 {
            self.cursor_pos -= 1;
            let at = self.byte_index(self.cursor_pos);
            self.text.remove(at);
        }
    }

    pub fn handle_delete(&mut self) {
        if self.cursor_pos < self.char_count() {
            let at = self.byte_index(self.cursor_pos);
            self.text.remove(at);
        }
    }

    pub fn handle_left(&mut self) {
        if self.cursor_pos > 0 {
            self.cursor_pos -= 1;
        }
    }

    pub fn handle_right(&mut self) {
        if self.cursor_pos < self.char_count() {
            self.cursor_pos += 1;
        }
    }

    pub fn handle_home(&mut self) {
        self.cursor_pos = 0;
    }

    pub fn handle_end(&mut self) {
        self.cursor_pos = self.char_count();
    }

    /// Wipe the buffer. Password fields are zeroed, not just emptied, so the
    /// secret does not linger in freed memory.
    pub fn clear(&mut self) {
        if self.is_password {
            self.text.zeroize();
        }
        self.text.clear();
        self.cursor_pos = 0;
    }

    pub fn display_text(&self) -> String {
        if self.is_password {
            "●".repeat(self.char_count())
        } else if self.text.is_empty() {
            self.placeholder.clone()
        } else {
            self.text.clone()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn value(&self) -> &str {
        &self.text
    }
}

impl Drop for InputField {
    fn drop(&mut self) {
        if self.is_password {
            self.text.zeroize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> InputField {
        InputField::new(Rect::new(0.0, 0.0, 100.0, 20.0), "user", false)
    }

    #[test]
    fn edits_multi_byte_text_without_panicking() {
        let mut f = field();
        f.handle_char('é');
        f.handle_char('a');
        f.handle_char('🦀');
        assert_eq!(f.text, "éa🦀");
        assert_eq!(f.cursor_pos, 3);

        f.handle_left();
        f.handle_backspace();
        assert_eq!(f.text, "é🦀");

        f.handle_home();
        f.handle_delete();
        assert_eq!(f.text, "🦀");

        f.handle_end();
        assert_eq!(f.cursor_pos, 1);
        f.handle_right();
        assert_eq!(f.cursor_pos, 1, "cursor stops at the end");
    }

    #[test]
    fn delete_at_boundaries_is_a_no_op() {
        let mut f = field();
        f.handle_delete();
        f.handle_backspace();
        assert!(f.text.is_empty());

        f.handle_char('x');
        f.handle_end();
        f.handle_delete();
        assert_eq!(f.text, "x");
    }

    #[test]
    fn password_masking_is_per_character_not_per_byte() {
        let mut f = InputField::new(Rect::new(0.0, 0.0, 1.0, 1.0), "pw", true);
        for c in "aé🦀".chars() {
            f.handle_char(c);
        }
        assert_eq!(f.display_text(), "●●●");
    }
}
