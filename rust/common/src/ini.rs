//! Settings files, read and written the way minIni does it for the C app.

use std::fs;
use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Ini {
    lines: Vec<String>,
}

enum Line<'a> {
    Section(&'a str),
    Entry(&'a str, &'a str),
    Other,
}

/// minIni counts control characters as spaces.
fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c <= ' ')
}

fn parse(line: &str) -> Line<'_> {
    let line = trim(line);
    if let Some(rest) = line.strip_prefix('[') {
        return match rest.rfind(']') {
            Some(end) => Line::Section(trim(&rest[..end])),
            None => Line::Other,
        };
    }
    if line.starts_with([';', '#']) {
        return Line::Other;
    }
    match line.find('=').or_else(|| line.find(':')) {
        Some(at) => Line::Entry(trim(&line[..at]), &line[at + 1..]),
        None => Line::Other,
    }
}

/// Take off a comment and quotes.
fn clean(value: &str) -> String {
    let value = trim(value);
    let bytes = value.as_bytes();
    let (mut quoted, mut end, mut i) = (false, bytes.len(), 0);
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1)) {
            (b';' | b'#', _) if !quoted => {
                end = i;
                break;
            }
            (b'"' | b'\\', Some(b'"')) => i += 1,
            (b'"', _) => quoted = !quoted,
            _ => {}
        }
        i += 1;
    }
    let value = trim(&value[..end]);
    match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        Some(inner) => inner.replace("\\\"", "\"").replace("\"\"", "\""),
        None => value.to_owned(),
    }
}

/// C's strtol: as many digits as there are, 0 if there are none.
fn number(text: &str) -> i32 {
    let text = text.trim_start();
    let hex = text.as_bytes().get(1).is_some_and(|c| c.eq_ignore_ascii_case(&b'x'));
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (radix, digits) = if hex { (16, digits.get(2..).unwrap_or("")) } else { (10, digits) };
    let mut value = 0i64;
    for digit in digits.chars().map_while(|c| c.to_digit(radix)) {
        value = (value * radix as i64 + digit as i64).min(1 << 40);
    }
    (if negative { -value } else { value }).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

impl Ini {
    /// A file that is missing or unreadable is an empty one, so every setting
    /// falls back to its default.
    pub fn load(path: impl AsRef<Path>) -> Self {
        let bytes = fs::read(path).unwrap_or_default();
        Self::parse(&String::from_utf8_lossy(&bytes))
    }

    pub fn parse(text: &str) -> Self {
        Self { lines: text.lines().map(str::to_owned).collect() }
    }

    /// The first section with this name decides, as in minIni.
    fn find(&self, section: &str, key: &str) -> Option<(usize, &str)> {
        let start = self.section(section)? + 1;
        for (i, line) in self.lines.iter().enumerate().skip(start) {
            match parse(line) {
                Line::Entry(name, value) if name.eq_ignore_ascii_case(key) => return Some((i, value)),
                _ if trim(line).starts_with('[') => return None,
                _ => {}
            }
        }
        None
    }

    fn section(&self, section: &str) -> Option<usize> {
        self.lines.iter().position(|l| matches!(parse(l), Line::Section(name) if name.eq_ignore_ascii_case(section)))
    }

    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        self.find(section, key).map(|(_, value)| clean(value)).filter(|value| !value.is_empty())
    }

    pub fn int(&self, section: &str, key: &str, default: i32) -> i32 {
        self.get(section, key).map_or(default, |value| number(&value))
    }

    /// The number, moved into the range if it is outside.
    pub fn clamped(&self, section: &str, key: &str, default: i32, min: i32, max: i32) -> i32 {
        self.int(section, key, default).clamp(min, max)
    }

    pub fn bool(&self, section: &str, key: &str, default: bool) -> bool {
        match self.get(section, key).and_then(|v| v.chars().next()) {
            Some('1' | 'y' | 'Y' | 't' | 'T') => true,
            Some('0' | 'n' | 'N' | 'f' | 'F') => false,
            _ => default,
        }
    }

    pub fn set(&mut self, section: &str, key: &str, value: impl ToString) {
        let value = value.to_string();
        let quote = value.contains(['"', ';', '#']) || value.ends_with(' ');
        let line = if quote { format!("{key}=\"{}\"", value.replace('"', "\\\"")) } else { format!("{key}={value}") };
        if let Some((at, _)) = self.find(section, key) {
            self.lines[at] = line;
        } else if let Some(at) = self.section(section) {
            let next = self.lines[at + 1..].iter().position(|l| trim(l).starts_with('['));
            self.lines.insert(next.map_or(self.lines.len(), |n| at + 1 + n), line);
        } else {
            self.lines.push(format!("[{section}]"));
            self.lines.push(line);
        }
    }

    pub fn text(&self) -> String {
        let mut text = self.lines.join("\n");
        text.push('\n');
        text
    }

    /// Replace the file in one step, so that losing power leaves the old file or
    /// the new one, never half of one.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let mut name = path.file_name().ok_or(ErrorKind::InvalidInput)?.to_owned();
        name.push("~");
        let temporary: PathBuf = path.with_file_name(name);
        let file = fs::File::create(&temporary)?;
        std::io::Write::write_all(&mut &file, self.text().as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "; comment\nstray=1\n[ Record ]\ntype = mp4 ; not ts\nlabel=\"a;b \\\"c\\\"\"\nsize:0x10\nbig=99999999999\nneg=-5x\nempty=\naudio=Yes\n[venc_live]\t\nfps=30\n[record]\nlate=1\n";

    #[test]
    fn reads_what_minini_reads() {
        let ini = Ini::parse(TEXT);
        assert_eq!(ini.get("record", "TYPE").as_deref(), Some("mp4"));
        assert_eq!(ini.get("record", "label").as_deref(), Some("a;b \"c\""));
        assert_eq!(ini.int("record", "size", 1), 16);
        assert_eq!(ini.int("record", "big", 1), i32::MAX);
        assert_eq!(ini.int("record", "neg", 1), -5);
        assert_eq!(ini.int("record", "empty", 7), 7);
        assert_eq!(ini.int("record", "type", 7), 0);
        assert!(ini.bool("record", "audio", false) && ini.bool("record", "missing", true));
        assert_eq!(ini.int("venc_live", "fps", 60), 30);
        assert_eq!(ini.get("record", "late"), None); // Only the first section counts.
        assert_eq!(ini.get("record", "stray"), None);
        assert_eq!(ini.clamped("venc_live", "fps", 60, 50, 90), 50);
    }

    #[test]
    fn writes_keep_everything_else() {
        let path = std::env::temp_dir().join(format!("ini-{}.conf", std::process::id()));
        fs::write(&path, TEXT).unwrap();
        let mut ini = Ini::load(&path);
        ini.set("record", "type", "ts");
        ini.set("record", "new", 5);
        ini.set("ai", "note", "x;y ");
        ini.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            TEXT.replace("type = mp4 ; not ts", "type=ts").replace("audio=Yes\n", "audio=Yes\nnew=5\n")
                + "[ai]\nnote=\"x;y \"\n"
        );
        assert_eq!(Ini::load(&path).get("ai", "note").as_deref(), Some("x;y "));
        fs::remove_file(&path).unwrap();
        assert_eq!(Ini::load(&path).int("a", "b", 3), 3);
    }
}
