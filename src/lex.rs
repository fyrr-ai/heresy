//! Text to tokens. Every token knows its place, so every later message can point at it.

use crate::fault::{Fault, Result};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Span {
    pub file: u16,
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn to(self, other: Span) -> Span {
        Span { file: self.file, start: self.start.min(other.start), end: self.end.max(other.end) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Word(String),
    /// in quotes: never a word of the language
    Name(String),
    Text(String),
    Number(String),
    Date(String),
    Sym(&'static str),
    End,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
    /// the first word of its line
    pub fresh: bool,
}

/// Around a text in which nothing has a meaning but `{...}`.
pub const RAW: &str = "\"\"\"";

/// Longest first: `<=` must win over `<`.
const SYMBOLS: [&str; 24] =
    ["->", "<=", ">=", "!=", "<>", "||", "{", "}", "(", ")", "[", "]", ",", ".", ":", ";", "=", "<", ">", "+", "-", "*", "/", "%"];

/// The tokens of a file, or of a part of it.
pub fn tokens(file: u16, text: &str, part: std::ops::Range<usize>) -> Result<Vec<Token>> {
    let text = &text[..part.end];
    let b = text.as_bytes();
    let mut out = vec![];
    let mut i = part.start;
    let mut line = true;
    let span = |start: usize, end: usize| Span { file, start: start as u32, end: end as u32 };
    while i < b.len() {
        let c = b[i];
        let fresh = std::mem::replace(&mut line, false);
        if c.is_ascii_whitespace() {
            line = fresh || c == b'\n';
            i += 1;
        } else if text[i..].starts_with("--") {
            i += text[i..].find('\n').unwrap_or(text.len() - i);
            line = fresh;
        } else if text[i..].starts_with("/*") {
            let end = text[i..].find("*/").ok_or_else(|| Fault::new(span(i, i + 2), "this comment has no end"))?;
            i += end + 2;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Token { tok: Tok::Word(text[start..i].to_string()), span: span(start, i), fresh });
        } else if c.is_ascii_digit() {
            let start = i;
            if let Some(day) = date_at(&text[i..]) {
                i += day.len();
                out.push(Token { tok: Tok::Date(day.to_string()), span: span(start, i), fresh });
                continue;
            }
            while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))) {
                i += 1;
            }
            out.push(Token { tok: Tok::Number(text[start..i].to_string()), span: span(start, i), fresh });
        } else if text[i..].starts_with(RAW) {
            // the text of an engine, as it is
            let from = i + RAW.len();
            let end = from + text[from..].find(RAW).ok_or_else(|| Fault::new(span(i, from), "this text has no closing `\"\"\"`"))?;
            out.push(Token { tok: Tok::Text(text[from..end].to_string()), span: span(i, end + RAW.len()), fresh });
            i = end + RAW.len();
        } else if c == b'\'' || c == b'`' || c == b'"' {
            let (value, end) = quoted(text, i, c).ok_or_else(|| Fault::new(span(i, i + 1), "this text has no closing quote"))?;
            if c != b'\'' && (value.is_empty() || value.contains(['\'', '\\', '\n', '{', '}'])) {
                return Err(Fault::new(span(i, end), "a name in quotes holds no quotes, backslashes or braces"));
            }
            out.push(Token { tok: if c == b'\'' { Tok::Text(value) } else { Tok::Name(value) }, span: span(i, end), fresh });
            i = end;
        } else if let Some(s) = SYMBOLS.iter().find(|s| text[i..].starts_with(**s)) {
            out.push(Token { tok: Tok::Sym(s), span: span(i, i + s.len()), fresh });
            i += s.len();
        } else {
            let len = text[i..].chars().next().map_or(1, char::len_utf8);
            return Err(Fault::new(span(i, i + len), format!("`{}` has no meaning here", &text[i..i + len])));
        }
    }
    out.push(Token { tok: Tok::End, span: span(text.len(), text.len()), fresh: true });
    Ok(out)
}

/// `2026-11-01` is a day, not a subtraction.
fn date_at(s: &str) -> Option<&str> {
    let d = s.get(..10)?.as_bytes();
    let digit = |i: usize| d[i].is_ascii_digit();
    let ok = (0..4).all(digit) && d[4] == b'-' && digit(5) && digit(6) && d[7] == b'-' && digit(8) && digit(9);
    (ok && !s.as_bytes().get(10).is_some_and(|c| c.is_ascii_alphanumeric())).then(|| &s[..10])
}

/// A quoted text; a doubled quote stands for itself.
fn quoted(text: &str, start: usize, quote: u8) -> Option<(String, usize)> {
    let b = text.as_bytes();
    let (mut i, mut from, mut out) = (start + 1, start + 1, String::new());
    while i < b.len() {
        if b[i] == quote {
            out.push_str(&text[from..i]);
            if b.get(i + 1) != Some(&quote) {
                return Some((out, i + 1));
            }
            out.push(quote as char);
            i += 2;
            from = i;
        } else {
            i += 1;
        }
    }
    None
}
