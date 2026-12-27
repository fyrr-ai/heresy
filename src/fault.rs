//! A message is part of the language: what is wrong, where, why it matters, and what would be right.

use crate::lex::Span;

#[derive(Clone, Debug)]
pub struct Fault {
    pub span: Span,
    pub title: String,
    pub why: Vec<String>,
    pub fix: Vec<String>,
    /// Refused by a rule about meaning (true) or simply not understood (false).
    pub rule: Option<&'static str>,
}

pub type Result<T> = std::result::Result<T, Fault>;

impl Fault {
    pub fn new(span: Span, title: impl Into<String>) -> Fault {
        Fault { span, title: title.into(), why: vec![], fix: vec![], rule: None }
    }
    pub fn rule(mut self, name: &'static str) -> Fault {
        self.rule = Some(name);
        self
    }
    pub fn why(mut self, s: impl Into<String>) -> Fault {
        self.why.push(s.into());
        self
    }
    pub fn fix(mut self, s: impl Into<String>) -> Fault {
        self.fix.push(s.into());
        self
    }
}

/// So many letters of a line are shown.
const WIDE: usize = 160;

/// The files of a program: spans point into them.
#[derive(Default)]
pub struct Files(pub Vec<(String, String)>);

impl Files {
    pub fn place(&self, s: Span) -> (String, usize, usize) {
        let Some((name, text)) = self.0.get(s.file as usize) else { return ("?".into(), 0, 0) };
        let before = &text[..(s.start as usize).min(text.len())];
        let line = before.matches('\n').count() + 1;
        (name.clone(), line, before.len() - before.rfind('\n').map_or(0, |i| i + 1) + 1)
    }
    pub fn text(&self, s: Span) -> &str {
        self.0.get(s.file as usize).map_or("", |(_, t)| &t[s.start as usize..s.end as usize])
    }
    pub fn show(&self, f: &Fault) -> String {
        let (name, line, col) = self.place(f.span);
        let mut out = format!("error{}: {}\n  {name}:{line}:{col}\n", f.rule.map(|r| format!("[{r}]")).unwrap_or_default(), f.title);
        if let Some((_, text)) = self.0.get(f.span.file as usize) {
            let source = text.lines().nth(line - 1).unwrap_or("");
            // of a very long line only what is around the place
            let near = |i: usize| (0..=i.min(source.len())).rev().find(|i| source.is_char_boundary(*i)).unwrap_or(0);
            let (from, to) = if source.len() > WIDE { (near((col - 1).saturating_sub(WIDE / 4)), near(col - 1 + WIDE * 3 / 4)) } else { (0, source.len()) };
            let (left, right) = (if from > 0 { "... " } else { "" }, if to < source.len() { " ..." } else { "" });
            let width = ((f.span.end - f.span.start) as usize).clamp(1, to.saturating_sub(col - 1).max(1));
            out += &format!("  | {left}{}{right}\n  | {}{}\n", &source[from..to], " ".repeat(left.len() + col - 1 - from), "^".repeat(width));
        }
        for w in &f.why {
            out += &format!("  why: {w}\n");
        }
        for x in &f.fix {
            out += &format!("  fix: {x}\n");
        }
        out
    }
}
