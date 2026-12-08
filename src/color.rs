//! Hex colour parsing shared by the UI and the renderer.

/// Parse a CSS-style hex colour (`#rgb`, `#rrggbb` or `#rrggbbaa`, with or
/// without the leading `#`) into RGBA bytes.
///
/// Returns `None` for anything that is not pure ASCII hex, which keeps callers
/// from slicing multi-byte UTF-8 apart.
pub fn parse_hex(input: &str) -> Option<[u8; 4]> {
    let hex = input.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);

    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }

    // Safe to index the bytes directly: everything above is an ASCII hex digit.
    let nibble = |i: usize| -> u8 { char::from(hex.as_bytes()[i]).to_digit(16).unwrap() as u8 };
    let byte = |i: usize| -> u8 { nibble(i) << 4 | nibble(i + 1) };

    match hex.len() {
        3 => Some([nibble(0) * 17, nibble(1) * 17, nibble(2) * 17, 255]),
        6 => Some([byte(0), byte(2), byte(4), 255]),
        8 => Some([byte(0), byte(2), byte(4), byte(6)]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::parse_hex;

    #[test]
    fn parses_six_digit_hex_with_and_without_hash() {
        assert_eq!(parse_hex("#1a1a2e"), Some([0x1a, 0x1a, 0x2e, 255]));
        assert_eq!(parse_hex("1a1a2e"), Some([0x1a, 0x1a, 0x2e, 255]));
        assert_eq!(parse_hex("  #FFFFFF  "), Some([255, 255, 255, 255]));
    }

    #[test]
    fn parses_short_and_alpha_forms() {
        assert_eq!(parse_hex("#f0a"), Some([255, 0, 0xaa, 255]));
        assert_eq!(parse_hex("#11223380"), Some([0x11, 0x22, 0x33, 0x80]));
    }

    #[test]
    fn rejects_non_ascii_instead_of_panicking() {
        // Six bytes, three chars: the old byte-slicing code panicked here.
        assert_eq!(parse_hex("#ééé"), None);
        assert_eq!(parse_hex("🦀🦀"), None);
        assert_eq!(parse_hex("#zzzzzz"), None);
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex(""), None);
    }
}
