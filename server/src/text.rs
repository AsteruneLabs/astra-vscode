use std::path::{Path, PathBuf};
use std::str::FromStr;

use asterune_luau_lang::LineIndex;
use lsp_types::{Position, Range, Uri};

pub struct Text<'a> {
    pub source: &'a str,
    pub lines: &'a LineIndex,
}

impl Text<'_> {
    pub fn position(&self, offset: u32) -> Position {
        let offset = (offset as usize).min(self.source.len()) as u32;
        let at = self.lines.position(offset);
        let start = self.lines.line_start(at.line) as usize;
        let mut end = offset as usize;
        while end > start && !self.source.is_char_boundary(end) {
            end -= 1;
        }
        let character = self.source[start..end].encode_utf16().count() as u32;
        Position::new(at.line, character)
    }

    pub fn range(&self, start: u32, end: u32) -> Range {
        Range::new(self.position(start), self.position(end))
    }

    pub fn offset(&self, position: Position) -> u32 {
        if position.line as usize >= self.lines.line_count() {
            return self.source.len() as u32;
        }
        let start = self.lines.line_start(position.line) as usize;
        let end = self.lines.line_end(position.line) as usize;
        let mut units = 0;
        for (index, c) in self.source[start..end].char_indices() {
            if units >= position.character {
                return (start + index) as u32;
            }
            units += c.len_utf16() as u32;
        }
        end as u32
    }
}

pub fn utf16_range(label: &str, start: u32, end: u32) -> [u32; 2] {
    let units = |to: u32| {
        let mut to = (to as usize).min(label.len());
        while to > 0 && !label.is_char_boundary(to) {
            to -= 1;
        }
        label[..to].encode_utf16().count() as u32
    };
    [units(start), units(end)]
}

fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/')
}

pub fn path_to_uri(path: &Path) -> Uri {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut encoded = String::from("file://");
    if !text.starts_with('/') {
        encoded.push('/');
    }
    for byte in text.bytes() {
        if is_unreserved(byte) || byte == b':' {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Uri::from_str(&encoded).expect("an encoded file URI")
}

pub fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    let text = uri.as_str();
    let rest = text.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && bytes[index + 1].is_ascii_hexdigit()
            && bytes[index + 2].is_ascii_hexdigit()
        {
            let hex = |byte: u8| (byte as char).to_digit(16).unwrap_or(0) as u8;
            out.push(hex(bytes[index + 1]) * 16 + hex(bytes[index + 2]));
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    let mut path = String::from_utf8(out).ok()?;
    // Strip leading slash from Windows drive paths (/C:/...).
    if path.len() > 2 && path.as_bytes()[0] == b'/' && path.as_bytes()[2] == b':' {
        path.remove(0);
    }
    Some(PathBuf::from(path))
}

pub fn builtin_uri(file: &str) -> Uri {
    Uri::from_str(&format!("astra-builtin:/{file}")).expect("a builtin URI")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_units() {
        let source = "local s = \"é😀\" x\nnext";
        let lines = LineIndex::new(source);
        let text = Text { source, lines: &lines };
        let x = source.find(" x").unwrap() as u32 + 1;
        assert_eq!(text.position(x), Position::new(0, 16));
        assert_eq!(text.offset(Position::new(0, 16)), x);
        assert_eq!(text.offset(Position::new(1, 2)), source.find("xt").unwrap() as u32);
        assert_eq!(text.offset(Position::new(0, 999)), source.find('\n').unwrap() as u32);
        assert_eq!(text.offset(Position::new(9, 0)), source.len() as u32);
    }

    #[test]
    fn paths_round_trip_through_uris() {
        let path = PathBuf::from("/mnt/ssd/My Game/Shared/Héllo%.astra");
        let uri = path_to_uri(&path);
        assert_eq!(uri.as_str(), "file:///mnt/ssd/My%20Game/Shared/H%C3%A9llo%25.astra");
        assert_eq!(uri_to_path(&uri), Some(path));
    }

    #[test]
    fn signature_offsets_are_utf16() {
        assert_eq!(utf16_range("f(é: number)", 2, 4), [2, 3]);
    }
}
