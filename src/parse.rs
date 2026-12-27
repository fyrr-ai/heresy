//! The grammar. An expression is SQL; everything around it is not.

use crate::ast::*;
use crate::db::{backslash, named};
use crate::fault::{Fault, Result};
use crate::lex::{RAW, Span, Tok, Token, tokens};
use crate::native;

pub fn parse(files: &[(String, String)]) -> Result<Program> {
    let mut p = Program::default();
    for (i, (_, text)) in files.iter().enumerate() {
        let file = i as u16;
        let mut parser = Parser { t: tokens(file, text, 0..text.len())?, i: 0, asking: false, loose: None, reasons: vec![], source: text, file };
        parser.program(&mut p)?;
        p.reasons.append(&mut parser.reasons);
    }
    Ok(p)
}

struct Parser<'s> {
    t: Vec<Token>,
    i: usize,
    /// inside a question `by` ends the numbers, and `x per month` is a total
    asking: bool,
    /// a column called `at` in the middle of a line, and its type
    loose: Option<(Span, String)>,
    reasons: Vec<Reason>,
    source: &'s str,
    file: u16,
}

type Holes = Vec<std::ops::Range<usize>>;

const AGGREGATES: [&str; 7] = ["sum", "count", "min", "max", "avg", "first", "last"];

impl Parser<'_> {
    fn peek(&self) -> &Tok {
        &self.t[self.i].tok
    }
    fn ahead(&self, n: usize) -> &Tok {
        &self.t[(self.i + n).min(self.t.len() - 1)].tok
    }
    fn here(&self) -> Span {
        self.t[self.i].span
    }
    fn back(&self) -> Span {
        self.t[self.i.saturating_sub(1)].span
    }
    fn next(&mut self) -> Tok {
        let t = self.t[self.i].tok.clone();
        if self.i + 1 < self.t.len() {
            self.i += 1;
        }
        t
    }
    fn is(&self, word: &str) -> bool {
        matches!(self.peek(), Tok::Word(w) if w == word)
    }
    fn eat(&mut self, word: &str) -> bool {
        let yes = self.is(word);
        if yes {
            self.next();
        }
        yes
    }
    fn is_sym(&self, s: &str) -> bool {
        matches!(self.peek(), Tok::Sym(x) if *x == s)
    }
    fn eat_sym(&mut self, s: &str) -> bool {
        let yes = self.is_sym(s);
        if yes {
            self.next();
        }
        yes
    }
    fn shown(&self) -> String {
        match self.peek() {
            Tok::Word(w) | Tok::Number(w) | Tok::Date(w) => format!("`{w}`"),
            Tok::Name(w) => format!("`\"{w}\"`"),
            Tok::Text(t) => format!("'{t}'"),
            Tok::Sym(s) => format!("`{s}`"),
            Tok::End => "the end of the file".into(),
        }
    }
    fn expected<T>(&self, what: &str) -> Result<T> {
        Err(Fault::new(self.here(), format!("expected {what}, found {}", self.shown())))
    }
    fn sym(&mut self, s: &str) -> Result<()> {
        if self.eat_sym(s) { Ok(()) } else { self.expected(&format!("`{s}`")) }
    }
    fn word(&mut self, w: &str) -> Result<()> {
        if self.eat(w) { Ok(()) } else { self.expected(&format!("`{w}`")) }
    }
    fn name(&mut self) -> Result<String> {
        match self.peek().clone() {
            Tok::Word(w) | Tok::Name(w) => {
                self.next();
                Ok(w)
            }
            _ => self.expected("a name"),
        }
    }
    /// `mart.sales`, `raw."Order Lines"`: a part keeps its quotes if it needs them.
    fn dotted(&mut self) -> Result<String> {
        let mut all = vec![self.name()?];
        while self.eat_sym(".") {
            all.push(self.name()?);
        }
        Ok(native::whole_name(&all))
    }
    /// The name of something that this language makes: also a part of other names.
    fn plain_name(&mut self) -> Result<String> {
        let here = self.here();
        let n = self.name()?;
        if native::is_plain(&n) { Ok(n) } else { Err(Fault::new(here, format!("`{n}`: the name of a thing is made of letters, digits and `_`"))) }
    }
    fn names(&mut self) -> Result<Vec<String>> {
        let mut v = vec![self.name()?];
        while self.eat_sym(",") {
            v.push(self.name()?);
        }
        Ok(v)
    }
    fn text(&mut self) -> Result<String> {
        match self.next() {
            Tok::Text(t) => Ok(t),
            _ => {
                self.i -= 1;
                self.expected("a text in single quotes")
            }
        }
    }

    /// The word of an engine, if one stands here.
    fn at_engine(&self, n: usize) -> bool {
        matches!(self.ahead(n), Tok::Word(w) if named(w).is_some())
    }

    /// Behind the parenthesis that opens at this token.
    fn behind(&self, open: usize) -> Option<usize> {
        let mut depth = 0;
        for (i, t) in self.t.iter().enumerate().skip(open) {
            match t.tok {
                Tok::Sym("(") => depth += 1,
                Tok::Sym(")") => depth -= 1,
                _ => (),
            }
            if depth == 0 {
                return Some(i + 1);
            }
        }
        None
    }

    /// `text`, `text[]`, `click.Array(String)`: where the type ends that begins at this token.
    fn type_ends(&self, at: usize) -> Option<usize> {
        let tok = |i: usize| self.t.get(i).map(|t| &t.tok);
        // `state in ('paid', ...)`, `kind in (...) or other`: texts, and what sort of texts
        if matches!(tok(at)?, Tok::Word(w) if w == "state" || w == "kind") && matches!(tok(at + 1), Some(Tok::Word(w)) if w == "in") && tok(at + 2) == Some(&Tok::Sym("(")) {
            return Some(at + 1);
        }
        if is_type(tok(at)?) {
            return Some(if tok(at + 1) == Some(&Tok::Sym("[")) && tok(at + 2) == Some(&Tok::Sym("]")) { at + 3 } else { at + 1 });
        }
        let own = matches!(tok(at)?, Tok::Word(w) if named(w).is_some()) && tok(at + 1) == Some(&Tok::Sym(".")) && matches!(tok(at + 2), Some(Tok::Word(_)));
        if !own {
            return None;
        }
        if tok(at + 3) == Some(&Tok::Sym("(")) { self.behind(at + 3) } else { Some(at + 3) }
    }
    fn at_type(&self, n: usize) -> bool {
        self.type_ends(self.i + n).is_some()
    }
    fn ty(&mut self) -> Option<String> {
        let end = self.type_ends(self.i)?;
        let from = self.here().start as usize;
        self.i = end;
        Some(self.source[from..self.back().end as usize].to_string())
    }

    /// The text of an engine: what stands between the holes, and where the holes are. Only between `"""` there are any.
    fn raw(&mut self, engine: &str) -> Result<(Vec<String>, Holes)> {
        let span = self.here();
        let whole = self.text()?;
        let (from, to) = (span.start as usize, span.end as usize);
        if !self.source[from..to].starts_with(RAW) {
            return Ok((vec![whole], vec![]));
        }
        let (from, to) = (from + RAW.len(), to - RAW.len());
        let b = &self.source.as_bytes()[..to];
        let left = native::indentation(&self.source[from..to]);
        let (mut texts, mut holes, mut now) = (vec![], vec![], String::new());
        let (mut i, mut last) = (from, from);
        let backslash = backslash(engine);
        while i < to {
            if let Some(j) = native::skip(b, i, backslash) {
                i = j.min(to);
                continue;
            }
            match b[i] {
                // doubled, it is only a brace
                c @ (b'{' | b'}') if b.get(i + 1) == Some(&c) => {
                    now += &self.source[last..=i];
                    i += 2;
                    last = i;
                }
                b'{' => {
                    let mut end = i + 1;
                    while end < to && b[end] != b'}' {
                        end = native::skip(b, end, false).unwrap_or(end + 1);
                    }
                    if end >= to {
                        return Err(Fault::new(Span { file: self.file, start: i as u32, end: i as u32 + 1 }, "this hole has no closing `}`").fix("a brace that belongs to the text is written twice: `{{`"));
                    }
                    now += &self.source[last..i];
                    texts.push(std::mem::take(&mut now));
                    holes.push(i + 1..end);
                    i = end + 1;
                    last = i;
                }
                _ => i += 1,
            }
        }
        now += &self.source[last..to];
        texts.push(now);
        // how far the text stands from the left is a matter of the program
        let mut texts: Vec<String> = texts.iter().map(|t| native::moved_left(t, left)).collect();
        texts[0] = texts[0].trim_start().to_string();
        let end = texts.len() - 1;
        texts[end] = texts[end].trim_end().to_string();
        Ok((texts, holes))
    }

    /// What stands in a hole is ours again.
    fn hole<T>(&self, at: std::ops::Range<usize>, read: impl Fn(&mut Parser) -> Result<T>) -> Result<T> {
        let mut p = Parser { t: tokens(self.file, self.source, at)?, i: 0, asking: false, loose: None, reasons: vec![], source: self.source, file: self.file };
        let x = read(&mut p)?;
        if matches!(p.peek(), Tok::End) { Ok(x) } else { p.expected("the end of this hole, `}`") }
    }

    /// `sql """..."""`, `click """..."""`: rows, a statement, a way to store. A hole holds a name or a question.
    fn own(&mut self) -> Result<Own> {
        let start = self.here();
        let engine = if self.at_engine(0) { self.name()? } else { self.word("sql").map(|()| "sql".to_string())? };
        let (texts, holes) = self.raw(&engine)?;
        let mut pieces = vec![];
        let mut holes = holes.into_iter();
        for t in texts {
            pieces.push(Piece::Text(t));
            let Some(h) = holes.next() else { break };
            pieces.push(self.hole(h, |p| {
                let (at, from) = (p.here(), p.i);
                if let Ok(n) = p.dotted()
                    && matches!(p.peek(), Tok::End)
                {
                    return Ok(Piece::Name(n, at.to(p.back())));
                }
                p.i = from;
                p.question().map(Piece::Rows)
            })?);
        }
        Ok(Own { engine, pieces, unknown: vec![], objects: vec![], span: start.to(self.back()) })
    }

    /// `click"""..."""` as a value: a hole holds an expression.
    fn fragment(&mut self, engine: &str, start: Span) -> Result<X> {
        let (text, holes) = self.raw(engine)?;
        let args = holes.into_iter().map(|h| self.hole(h, |p| p.expr())).collect::<Result<Vec<_>>>()?;
        let many = native::calls(&text.join("x"), backslash(engine)).iter().any(|f| native::many(engine, f));
        let unit = if self.is_sym("[") { Some(self.unit()?) } else { None };
        let c = Call { name: format!("{engine}.sql"), args, text, many, unit, ..Call::default() };
        Ok(X { e: E::Call(Box::new(c)), span: start.to(self.back()) })
    }

    /// `because 'finance reports paid orders only' not 'orders in transit'`, behind any definition
    fn reason(&mut self, start: Span) -> Result<()> {
        let mut r = Reason { because: None, not: vec![], span: start };
        loop {
            let word = if self.is("because") { "because" } else if self.is("not") { "not" } else { "" };
            if word.is_empty() || !matches!(self.ahead(1), Tok::Text(_)) {
                break;
            }
            self.next();
            let words = self.text()?;
            if word == "not" {
                r.not.push(words);
            } else if r.because.replace(words).is_some() {
                return Err(Fault::new(self.back(), "one definition has one reason").fix("one `because '...'`; what it does not mean stands behind it: `not '...'`"));
            }
        }
        if r.because.is_some() || !r.not.is_empty() {
            r.span = start.to(self.back());
            self.reasons.push(r);
        }
        Ok(())
    }

    fn program(&mut self, p: &mut Program) -> Result<()> {
        loop {
            let start = self.here();
            match self.peek().clone() {
                Tok::End => return Ok(()),
                Tok::Word(w) => match w.as_str() {
                    "days" => {
                        self.next();
                        self.word("in")?;
                        p.zone = Some(self.text()?);
                        p.zone_span = start.to(self.back());
                    }
                    "now" => {
                        self.next();
                        self.sym("=")?;
                        let full = self.dotted()?;
                        let (s, c) = full.rsplit_once('.').ok_or_else(|| Fault::new(start, "the clock is `now = source.column`"))?;
                        p.clock = Some((s.to_string(), c.to_string()));
                    }
                    "source" => {
                        self.next();
                        let s = self.source(start)?;
                        if p.source(&s.name).is_some() {
                            return Err(Fault::new(s.span, format!("source `{}` is described twice", s.name)));
                        }
                        p.sources.push(s);
                    }
                    "each" => {
                        self.next();
                        self.entity(start, p)?;
                    }
                    "example" => {
                        self.next();
                        p.examples.push(self.example()?);
                    }
                    "measure" => {
                        self.next();
                        self.measure(p, String::new(), start)?;
                        self.reason(start)?;
                    }
                    "session" => {
                        self.next();
                        let own = self.own()?;
                        p.sessions.push(own);
                    }
                    "object" => {
                        self.next();
                        let name = self.dotted()?;
                        let span = start.to(self.back());
                        self.sym("=")?;
                        if p.object(&name).is_some() {
                            return Err(Fault::new(span, format!("the object `{name}` is described twice")).rule("one-definition"));
                        }
                        let own = self.own()?;
                        let mut follows = vec![];
                        let alone = self.is("follows") && matches!(self.ahead(1), Tok::Word(w) if w == "nothing");
                        if alone {
                            self.next();
                            self.next();
                        }
                        while !alone && self.eat(if follows.is_empty() { "follows" } else { "," }) || (!follows.is_empty() && self.eat_sym(",")) {
                            let at = self.here();
                            follows.push((self.dotted()?, at.to(self.back())));
                        }
                        let then = if self.eat("then") { Some(self.own()?) } else { None };
                        p.objects.push(Object { name, own, then, follows, alone, reads: vec![], late: false, span });
                    }
                    "table" | "panel" | "alert" | "export" => {
                        self.next();
                        let kind = match w.as_str() {
                            "table" => Kind::Table,
                            "panel" => Kind::Panel,
                            "export" => Kind::Export,
                            _ => Kind::Alert,
                        };
                        let name = if let Tok::Text(_) = self.peek() { self.text()? } else { self.dotted()? };
                        let span = start.to(self.back());
                        self.sym("=")?;
                        let question = self.question()?;
                        let (mut stored, mut closes) = (None, None);
                        loop {
                            if self.is("closes") {
                                closes = Some(self.closes()?);
                            } else if self.eat("stored") {
                                stored = Some(self.own()?);
                            } else {
                                break;
                            }
                        }
                        p.outputs.push(Output { kind, name, question, stored, closes, span });
                        self.reason(start)?;
                    }
                    "require" => {
                        self.next();
                        let c = self.claim(start)?;
                        p.claims.push(c);
                        self.reason(start)?;
                    }
                    _ => return self.expected("`source`, `each`, `measure`, `table`, `panel`, `alert`, `export`, `require`, `example`, `object`, `session`, `days in` or `now =`"),
                },
                _ => return self.expected("a declaration"),
            }
        }
    }

    /// `closes after 5 days moves up to 0.5 %`
    fn closes(&mut self) -> Result<Closes> {
        self.next();
        let after = self.after()?;
        let moves = if self.eat("moves") {
            self.word("up")?;
            self.word("to")?;
            let (n, percent) = self.size()?;
            if !percent {
                return self.expected("a share: `moves up to 0.5 %`");
            }
            n
        } else {
            "1".into()
        };
        Ok(Closes { after, moves })
    }

    /// `after 5 days`
    fn after(&mut self) -> Result<u32> {
        self.word("after")?;
        match self.next() {
            Tok::Number(n) if n.parse::<u32>().is_ok() && (self.eat("days") || self.eat("day")) => Ok(n.parse().expect("just tried")),
            _ => self.expected("a number of days: `after 5 days`"),
        }
    }

    /// `0.5 %`, `100`
    fn size(&mut self) -> Result<(String, bool)> {
        let Tok::Number(n) = self.next() else {
            self.i -= 1;
            return self.expected("how much: `0.5 %`, `100`");
        };
        Ok((n, self.eat_sym("%")))
    }

    /// `require revenue = paid by month within 0.5 % after 5 days 'words'`
    fn claim(&mut self, start: Span) -> Result<Claim> {
        self.asking = true;
        let x = self.expr()?;
        self.asking = false;
        let span = start.to(self.back());
        let (op, left, right) = match x.e {
            E::Bin(op @ ("=" | "<" | "<=" | ">" | ">="), a, b) => (op, *a, *b),
            _ => return Err(Fault::new(span, "a rule about numbers compares two of them").fix("`require revenue = paid by month 'finance counts the same money'`").fix("a rule about single rows stands inside of `each`")),
        };
        let mut c = Claim { question: Question { items: vec![], by: vec![], each: None, only: None, having: None, span }, op, within: None, after: 0, words: None, span };
        c.question.items = [(left, "left__"), (right, "right__")].map(|(expr, n)| Named { expr, name: Some(n.into()) }).into();
        loop {
            if self.eat("by") {
                c.question.by = self.list()?;
            } else if self.eat("where") {
                c.question.only = Some(self.expr()?);
            } else if self.eat("within") {
                c.within = Some(self.size()?);
            } else if self.is("after") {
                c.after = self.after()?;
            } else if let Tok::Text(_) = self.peek() {
                c.words = Some(self.text()?);
            } else {
                break;
            }
        }
        c.span = start.to(self.back());
        Ok(c)
    }

    fn example(&mut self) -> Result<Example> {
        let title = self.text()?;
        let mut e = Example { title, span: self.back(), given: vec![], then: vec![] };
        self.sym("{")?;
        while !self.eat_sym("}") {
            if self.eat("given") {
                let source = self.dotted()?;
                let row = self.row()?;
                e.given.push((source, row));
            } else if self.eat("then") {
                let output = self.dotted()?;
                let row = if self.eat("nothing") { None } else { Some(self.row()?) };
                e.then.push((output, row));
            } else {
                return self.expected("`given <source> column value, ...` or `then <table> column value, ...`");
            }
        }
        Ok(e)
    }

    /// `order_id 1, status 'paid'`
    fn row(&mut self) -> Result<Vec<(String, X)>> {
        let mut v = vec![];
        loop {
            let name = self.name()?;
            v.push((name, self.unary()?));
            if !self.eat_sym(",") {
                return Ok(v);
            }
        }
    }

    /// `revenue [EUR] = sum(amount)`
    fn measure(&mut self, p: &mut Program, entity: String, start: Span) -> Result<()> {
        let name = self.plain_name()?;
        let ty = self.ty();
        let unit = if self.is_sym("[") { Some(self.unit()?) } else { None };
        let span = start.to(self.back());
        self.sym("=")?;
        let mut expr = self.expr()?;
        told(&mut expr, ty.as_ref(), unit.as_ref());
        if matches!(&expr.e, E::Call(c) if !c.text.is_empty()) && self.is("where") {
            return Err(Fault::new(self.here(), "a condition stands inside the engine's own text").fix("as the engine writes it: `click\"\"\"sumIf({amount}, {is_paid})\"\"\"`"));
        }
        self.add_measure(p, Measure { name, entity, ty, expr, unit, made: false, span })
    }

    fn add_measure(&self, p: &mut Program, m: Measure) -> Result<()> {
        if p.measure(&m.name).is_some() {
            return Err(Fault::new(m.span, format!("the number `{}` is defined twice", m.name))
                .rule("one-definition")
                .why("a name that means two things is how reports start to disagree")
                .fix("use the first definition, or give this number a name of its own"));
        }
        p.measures.push(m);
        Ok(())
    }

    fn source(&mut self, start: Span) -> Result<Source> {
        let name = self.dotted()?;
        let span = start.to(self.back());
        let mut s = Source { name, columns: vec![], arrives: None, key: vec![], ignores: vec![], merges: false, span };
        self.sym("{")?;
        while !self.eat_sym("}") {
            if self.is("arrives") && matches!(self.ahead(1), Tok::Word(w) if w == "by") {
                self.next();
                self.next();
                s.arrives = Some(self.name()?);
            } else if self.is("key") && matches!(self.ahead(1), Tok::Word(_) | Tok::Name(_)) && !self.at_type(1) {
                self.next();
                s.key = self.names()?;
            } else if self.is("ignores") && matches!(self.ahead(1), Tok::Word(_) | Tok::Name(_)) && !self.at_type(1) {
                let start = self.here();
                self.next();
                loop {
                    let at = self.here();
                    let name = self.name()?;
                    s.ignores.push((name, at.to(self.back())));
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.reason(start)?;
            } else {
                let start = self.here();
                let c = self.column(&s.columns)?;
                s.columns.push(c);
                self.reason(start)?;
            }
        }
        self.settled(&s.columns)?;
        Ok(s)
    }

    /// `kind text at time`: a second column. But if there is a column `time` as well, it could be the day of a level.
    fn settled(&mut self, columns: &[Column]) -> Result<()> {
        match self.loose.take() {
            Some((span, ty)) if columns.iter().any(|c| c.name == ty) => Err(Fault::new(span, format!("is this a column called `at`, or is the one before it a level at `{ty}`?")).fix("write every column on a line of its own")),
            _ => Ok(()),
        }
    }

    fn column(&mut self, before: &[Column]) -> Result<Column> {
        let start = self.here();
        let fresh = self.t[self.i].fresh;
        let name = self.name()?;
        let Some(ty) = self.ty() else {
            if let Tok::Word(w) = self.peek() {
                if let Some(ours) = of_sql(w) {
                    return Err(Fault::new(self.here(), format!("`{w}` is called `{ours}` here")).fix(format!("`{name} {ours}`")));
                }
                if w == "state" || w == "kind" {
                    return Err(Fault::new(self.here(), format!("which values can `{name}` have?")).fix(format!("`{name} {w} in ('a', 'b')`, and `or other` behind it if there can be more")));
                }
                if w == "in" {
                    return Err(Fault::new(self.here(), format!("what is `{name}`?")).fix(format!("something that a thing goes through (paid, sent back): `{name} state in (...)`")).fix(format!("a sort of things (web, desk): `{name} kind in (...)`")));
                }
            }
            return self.expected("a type (int, decimal, float, text, bool, date, time, a list such as text[], or one of the engine: click.Array(String))");
        };
        if name == "at" && !fresh {
            self.loose = Some((start, ty.clone()));
        }
        let role = match ty.as_str() {
            "state" => Role::State,
            "kind" => Role::Kind,
            _ => Role::Plain,
        };
        let ty = if role == Role::Plain { ty } else { "text".into() };
        let mut c = Column { name, ty, optional: false, null: false, blank: false, unit: None, level_at: None, values: None, open: false, role, means: None, span: start.to(self.back()) };
        // the promises stand in any order
        loop {
            if self.is("or") && matches!(self.ahead(1), Tok::Word(w) if w == "null") {
                self.next();
                self.next();
                (c.optional, c.null) = (true, true);
                c.means = self.means()?.or(c.means);
            } else if self.is("or") && matches!(self.ahead(1), Tok::Text(t) if t.is_empty()) {
                self.next();
                self.next();
                (c.optional, c.blank) = (true, true);
                c.means = self.means()?.or(c.means);
            } else if self.is("or") && matches!(self.ahead(1), Tok::Word(w) if w == "other") {
                self.next();
                self.next();
                c.open = true;
            } else if self.is_sym("[") {
                c.unit = Some(self.unit()?);
            } else if self.is("at") && !self.t[self.i].fresh && !(is_type(self.ahead(1)) && !matches!(self.ahead(1), Tok::Word(w) if before.iter().any(|c| c.name == *w))) {
                self.next();
                c.level_at = Some(self.name()?);
            } else if self.is("in") && matches!(self.ahead(1), Tok::Sym("(")) {
                self.next();
                self.next();
                let mut v = vec![self.text()?];
                while self.eat_sym(",") {
                    v.push(self.text()?);
                }
                self.sym(")")?;
                c.values = Some(v);
            } else {
                return if let Some(f) = self.slip(&c) { Err(f) } else { Ok(c) };
            }
        }
    }

    /// What people who come from SQL write behind a type.
    fn slip(&self, c: &Column) -> Option<Fault> {
        let (n, ty) = (&c.name, &c.ty);
        let next = |w: &str| matches!(self.ahead(1), Tok::Word(a) if a == w);
        let says = |what: String| Some(Fault::new(self.here(), what));
        if self.is_sym("(") && is_type(&Tok::Word(ty.clone())) {
            return says(format!("`{ty}` has no size")).map(|f| if ty == "decimal" { f.fix(format!("an amount says its unit instead: `{n} decimal [EUR]`, or `[1]` for a plain number")) } else { f.fix(format!("`{n} {ty}`")) });
        }
        let Tok::Word(w) = self.peek() else { return None };
        match w.as_str() {
            "not" if next("null") => says("a value is always there, unless the column says `or null`".into()).map(|f| f.fix("leave `not null` out")),
            "null" => says("may it be missing?".into()).map(|f| f.fix(format!("`{n} {ty} or null`"))),
            "or" => says("or what?".into()).map(|f| f.fix("`or null`, `or ''` for an empty text, `or other` behind a list of values")),
            "state" | "kind" if next("in") => says(format!("`{w} in` stands in the place of the type")).map(|f| f.fix(format!("`{n} {w} in (...)`"))),
            "in" => says("a list of values stands in parentheses, a unit in brackets".into()).map(|f| f.fix(format!("`{n} kind in ('a', 'b')`, `{n} {ty} [EUR]`"))),
            "primary" | "unique" => says("a key is said where a row gets its meaning".into()).map(|f| f.fix(format!("`each thing is one {n} in ...`"))),
            _ if w.len() > 1 && w.chars().all(|c| c.is_ascii_uppercase()) && !matches!(self.ahead(1), Tok::Sym(".")) && !is_type(self.ahead(1)) && !next("state") && !next("kind") => {
                let known = matches!(self.ahead(1), Tok::Word(a) if of_sql(a).is_some() || named(a).is_some());
                if known { None } else { says(format!("is `{w}` a unit?")).map(|f| f.fix(format!("a unit stands in brackets: `{n} {ty} [{w}]`"))) }
            }
            _ => None,
        }
    }

    /// `or null means 0`, `... means unknown`, `... means none`
    fn means(&mut self) -> Result<Option<Means>> {
        if !self.eat("means") {
            return Ok(None);
        }
        Ok(Some(if self.eat("unknown") {
            Means::Unknown
        } else if self.eat("none") {
            Means::Nothing
        } else {
            let x = self.unary()?;
            let plain = |x: &X| matches!(x.e, E::Num(_) | E::Text(_) | E::Date(_) | E::Bool(_));
            if !plain(&x) && !matches!(&x.e, E::Neg(a) if plain(a)) {
                return Err(Fault::new(x.span, "what does it mean that the value is missing?").fix("a value: `means 0`, `means 'none'`; or `means unknown`: rows wait for it; or `means none`: there is no such thing"));
            }
            Means::Value(x)
        }))
    }

    /// `up to 3 days`
    fn up_to(&mut self) -> Result<Option<u32>> {
        if !(self.is("up") && matches!(self.ahead(1), Tok::Word(w) if w == "to")) {
            return Ok(None);
        }
        self.next();
        self.next();
        let n = match self.next() {
            Tok::Number(n) => n.parse().ok(),
            _ => None,
        };
        match n {
            Some(n) if self.eat("days") || self.eat("day") => Ok(Some(n)),
            _ => self.expected("a number of days: `up to 3 days`"),
        }
    }

    fn unit(&mut self) -> Result<UnitText> {
        self.sym("[")?;
        let mut u = UnitText::default();
        let mut under = false;
        loop {
            let n = match self.next() {
                Tok::Word(w) | Tok::Name(w) => {
                    let mut w = w;
                    while self.eat_sym(".") {
                        w = format!("{w}.{}", self.name()?);
                    }
                    w
                }
                Tok::Number(n) if n == "1" => String::new(),
                _ => {
                    self.i -= 1;
                    return self.expected("a unit such as EUR, piece or the name of the column that holds the currency");
                }
            };
            if !n.is_empty() {
                if under { u.under.push(n) } else { u.over.push(n) }
            }
            if self.eat_sym("*") {
                continue;
            }
            if self.eat_sym("/") {
                under = true;
                continue;
            }
            break;
        }
        self.sym("]")?;
        Ok(u)
    }

    /// `each order is one order_id in raw.orders latest by updated_at { ... }`
    fn entity(&mut self, start: Span, p: &mut Program) -> Result<()> {
        let name = self.plain_name()?;
        let span = start.to(self.back());
        if p.entity(&name).is_some() {
            return Err(Fault::new(span, format!("`each {name}` is described twice")).rule("one-definition"));
        }
        self.word("is")?;
        self.word("one")?;
        let mut links = vec![];
        let (key, from) = if self.eat_sym("(") {
            let a = self.name()?;
            self.sym(",")?;
            let b = self.name()?;
            self.sym(")")?;
            if !self.eat("where") {
                return Err(Fault::new(self.here(), format!("which pairs of `{a}` and `{b}`?"))
                    .why("without a condition every row would meet every row")
                    .fix(if b == "day" { format!("`one ({a}, day) where day between {a}.first_day and {a}.last_day`") } else { format!("`one ({a}, {b}) where {a}.x = {b}.x`") }));
            }
            (vec![], From::Pair { a, b, only: self.expr()? })
        } else {
            let key = self.names()?;
            if self.eat("from") {
                let own = self.own()?;
                self.sym("{")?;
                let (mut columns, mut follows) = (vec![], vec![]);
                while !self.eat_sym("}") {
                    if self.is("follows") && !self.at_type(1) {
                        let start = self.here();
                        self.next();
                        let input = self.dotted()?;
                        self.word("by")?;
                        let by = self.list()?;
                        follows.push(Follow { input, by, span: start.to(self.back()) });
                        continue;
                    }
                    let c = self.column(&columns)?;
                    columns.push(c);
                }
                self.settled(&columns)?;
                (key, From::Sql { own, columns, follows })
            } else {
                self.word("in")?;
                let name = self.dotted()?;
                let ahead = |s: &Self, w: &str| s.is_sym(",") && matches!(s.ahead(1), Tok::Word(x) if x == w);
                if ahead(self, "latest") {
                    self.next();
                }
                let latest = if self.eat("latest") {
                    self.word("by")?;
                    Some(self.name()?)
                } else {
                    None
                };
                let only = if self.eat("where") { Some(self.expr()?) } else { None };
                if ahead(self, "part") {
                    self.next();
                }
                (key, From::Source { name, latest, only })
            }
        };
        if self.is("part") && matches!(self.ahead(1), Tok::Word(w) if w == "of") {
            let here = self.here();
            self.next();
            self.next();
            let to = self.name()?;
            let mut l = self.link(to.clone(), to, here)?;
            l.whole = true;
            links.push(l);
        }
        let mut e = Entity { name: name.clone(), key, from, time: None, counts: None, rules: vec![], links, attrs: vec![], requires: vec![], stored: None, span };
        self.reason(start)?;
        if self.eat_sym("{") {
            while !self.eat_sym("}") {
                let start = self.here();
                self.member(&mut e, p)?;
                self.reason(start)?;
            }
        }
        p.entities.push(e);
        Ok(())
    }

    fn member(&mut self, e: &mut Entity, p: &mut Program) -> Result<()> {
        let here = self.here();
        // a name that is followed by `=`, `[` or `->` is a name, whatever it is
        let typed = |s: &Self| !["measure", "require", "time", "counts", "since", "until"].iter().any(|w| s.is(w)) && s.type_ends(s.i + 1).is_some_and(|i| matches!(s.t[i.min(s.t.len() - 1)].tok, Tok::Sym("=" | "[")));
        let named = matches!(self.ahead(1), Tok::Sym("=" | "->" | "[")) || typed(self);
        if named {
            let n = self.name()?;
            let ty = self.ty();
            if self.eat_sym("->") {
                let to = self.name()?;
                let l = self.link(n, to, here)?;
                e.links.push(l);
                return Ok(());
            }
            let unit = if self.is_sym("[") { Some(self.unit()?) } else { None };
            let span = here.to(self.back());
            self.sym("=")?;
            let mut expr = self.expr()?;
            told(&mut expr, ty.as_ref(), unit.as_ref());
            if e.attr(&n).is_some() {
                return Err(Fault::new(span, format!("`{n}` is defined twice")).rule("one-definition").fix(format!("if the rule changed on a day: `since 2026-11-01 {n} = ...`")));
            }
            e.attrs.push(Attr { name: n, ty, expr, unit, dated: None, span });
        } else if self.eat_sym("->") {
            let to = self.name()?;
            let l = self.link(to.clone(), to, here)?;
            e.links.push(l);
        } else if self.eat("time") {
            // `time day = day(at)`: the clock and what it shows, in one line
            let n = self.name()?;
            let span = here.to(self.back());
            if self.eat_sym("=") {
                if e.attr(&n).is_some() {
                    return Err(Fault::new(span, format!("`{n}` is defined twice")).rule("one-definition"));
                }
                let expr = self.expr()?;
                e.attrs.push(Attr { name: n.clone(), ty: None, expr, unit: None, dated: None, span });
            }
            e.time = Some(n);
        } else if self.eat("counts") {
            self.word("when")?;
            let x = self.expr()?;
            e.rule(x);
        } else if self.is("since") || self.is("until") {
            let from = if self.eat("since") { Some(self.date()?) } else { None };
            let till = if self.eat("until") { Some(self.date()?) } else { None };
            let bx = Box::new;
            // the day of the row, unless another clock is named
            let clock = if self.eat("by") {
                let x = self.expr_at(5)?;
                X { span: x.span, e: E::Call(Box::new(Call { name: "day".into(), args: vec![x], ..Call::default() })) }
            } else {
                X { e: E::Null, span: here }
            };
            // `new` on the days that are named, `old` on all others
            let dated = |old: X, new: X, span: Span| {
                let mut x = if let Some(d) = &from { X { span, e: E::Until(bx(old.clone()), d.clone(), bx(new), bx(clock.clone())) } } else { new };
                if let Some(d) = &till {
                    x = X { span, e: E::Until(bx(x), d.clone(), bx(old), bx(clock.clone())) };
                }
                X { span, ..x }
            };
            if self.eat("counts") {
                self.word("when")?;
                let new = self.expr()?;
                let any = X { e: E::Bool(true), span: here };
                e.rule(dated(any, new, here.to(self.back())));
            } else if self.is("measure") {
                return Err(Fault::new(self.here(), "a number over many rows has no single day").fix("date the value that it adds up, or `counts when`"));
            } else {
                let n = self.name()?;
                self.sym("=")?;
                let new = self.expr()?;
                let span = here.to(self.back());
                let Some(a) = e.attrs.iter_mut().find(|a| a.name == n) else {
                    return Err(Fault::new(span, format!("there is no earlier `{n}` that this could change")).fix(format!("define it first: `{n} = ...`")));
                };
                // the later line wins where two rules meet, so a rule that begins earlier would silently bury the one above it
                let first = from.clone().unwrap_or_default();
                if let Some(d) = a.dated.as_ref().filter(|d| **d >= first) {
                    let said = |d: &str| if d.is_empty() { "the one without a first day".to_string() } else { format!("the one since {d}") };
                    return Err(Fault::new(span, format!("this rule about `{n}` begins no later than the one above it"))
                        .rule("one-definition")
                        .why(format!("where both hold the lower line wins, and {} would silently be gone", said(d)))
                        .fix("write the rules in the order of their first days"));
                }
                a.dated = Some(first);
                a.expr = dated(a.expr.clone(), new, span);
            }
        } else if self.eat("require") {
            let x = self.expr()?;
            let words = if let Tok::Text(_) = self.peek() { Some(self.text()?) } else { None };
            e.requires.push((x, words));
        } else if self.eat("measure") {
            self.measure(p, e.name.clone(), here)?;
        } else if self.is("stored") && self.at_engine(1) {
            self.next();
            e.stored = Some(self.own()?);
        } else {
            return self.expected("`name = ...`, `-> entity`, `measure`, `counts when`, `since`, `time`, `require` or `stored`");
        }
        Ok(())
    }

    fn date(&mut self) -> Result<String> {
        match self.next() {
            Tok::Date(d) => Ok(d),
            _ => {
                self.i -= 1;
                self.expected("a day such as 2026-11-01")
            }
        }
    }

    fn link(&mut self, name: String, to: String, start: Span) -> Result<Link> {
        let mut on = vec![];
        if self.eat_sym("(") {
            loop {
                on.push(self.expr()?);
                if !self.eat_sym(",") {
                    break;
                }
            }
            self.sym(")")?;
        }
        let as_of = if self.is("as") && matches!(self.ahead(1), Tok::Word(w) if w == "of") {
            self.next();
            self.next();
            Some(self.expr_at(5)?)
        } else {
            None
        };
        let mut oldest = self.up_to()?.map(Some);
        if self.is("however") && matches!(self.ahead(1), Tok::Word(w) if w == "old") {
            self.next();
            self.next();
            oldest = Some(None);
        }
        let (mut absent, mut patience) = (Absent::Never, None);
        if self.eat("or") {
            absent = if self.eat("wait") {
                patience = self.up_to()?;
                Absent::Wait
            } else if self.eat("missing") {
                Absent::Missing
            } else if self.eat("skip") {
                Absent::Skip
            } else {
                return self.expected("`wait`, `missing` or `skip`");
            };
        }
        Ok(Link { name, to, on, absent, whole: false, as_of, oldest, patience, span: start.to(self.back()) })
    }

    pub fn question(&mut self) -> Result<Question> {
        let start = self.here();
        self.asking = true;
        let items = self.list()?;
        self.asking = false;
        let by = if self.eat("by") { self.list()? } else { vec![] };
        let mut q = Question { items, by, each: None, only: None, having: None, span: start };
        loop {
            if self.eat("of") {
                self.word("each")?;
                q.each = Some(self.name()?);
            } else if self.eat("where") {
                q.only = Some(self.expr()?);
            } else if self.eat("when") || self.eat("having") {
                self.asking = true;
                q.having = Some(self.expr()?);
                self.asking = false;
            } else {
                break;
            }
        }
        q.span = start.to(self.back());
        Ok(q)
    }

    fn list(&mut self) -> Result<Vec<Named>> {
        let mut v = vec![];
        loop {
            let star = self.here();
            let expr = if self.eat_sym("*") { X { e: E::Path(vec!["*".into()]), span: star } } else { self.expr()? };
            let name = if self.eat("as") { Some(self.name()?) } else { None };
            v.push(Named { expr, name });
            if !self.eat_sym(",") {
                return Ok(v);
            }
        }
    }

    fn expr(&mut self) -> Result<X> {
        self.expr_at(0)
    }

    /// Precedence: or 1 < and 2 < not 3 < comparison 4 < else, split by 5 < + - || 6 < * / % 7 < per 8
    fn expr_at(&mut self, min: u8) -> Result<X> {
        let start = self.here();
        let bx = Box::new;
        let mut a = if min <= 3 && self.eat("not") {
            let x = self.expr_at(3)?;
            X { span: start.to(x.span), e: E::Not(bx(x)) }
        } else {
            self.unary()?
        };
        loop {
            let done = |s: &Self, e: E| X { e, span: start.to(s.back()) };
            let sym = match self.peek() {
                Tok::Sym(s) => *s,
                Tok::Word(w) => match w.as_str() {
                    "or" if !matches!(self.ahead(1), Tok::Word(w) if w == "wait" || w == "missing" || w == "skip") => "or",
                    "and" => "and",
                    "in" => "in",
                    "not" => "not",
                    "between" => "between",
                    "is" => "is",
                    "like" => "like",
                    "else" => "else",
                    "split" if matches!(self.ahead(1), Tok::Word(w) if w == "by") => "split",
                    "per" if self.asking => "per",
                    _ => break,
                },
                _ => break,
            };
            let level = match sym {
                "or" => 1,
                "and" => 2,
                "=" | "!=" | "<>" | "<" | ">" | "<=" | ">=" | "in" | "not" | "between" | "is" | "like" => 4,
                "else" | "split" => 5,
                "+" | "-" | "||" => 6,
                "*" | "/" | "%" => 7,
                "per" => 8,
                _ => break,
            };
            if level < min {
                break;
            }
            self.next();
            a = match sym {
                "not" => {
                    if self.eat("in") {
                        let list = self.in_list()?;
                        done(self, E::In(bx(a), list, true, vec![]))
                    } else {
                        self.word("like")?;
                        let b = self.pattern()?;
                        done(self, E::Like(bx(a), bx(b), true))
                    }
                }
                "in" => {
                    let start = self.here();
                    let list = self.in_list()?;
                    // `status in ('paid') not ('void')`: every value is on one of the two sides
                    let mut rest = vec![];
                    if self.is("not") && self.ahead(1) == &Tok::Sym("(") && (matches!(self.ahead(2), Tok::Text(_)) || matches!(self.ahead(2), Tok::Word(w) if w == "other")) {
                        self.next();
                        self.next();
                        loop {
                            rest.push(if self.eat("other") { OTHER.to_string() } else { self.text()? });
                            if !self.eat_sym(",") {
                                break;
                            }
                        }
                        self.sym(")")?;
                    }
                    let is_other = |x: &X| matches!(&x.e, E::Path(p) if p.len() == 1 && p[0] == "other");
                    let mut named: Vec<String> = list.iter().filter_map(|x| if let E::Text(t) = &x.e { Some(t.clone()) } else { None }).collect();
                    if list.iter().any(is_other) && (!named.is_empty() || !rest.is_empty()) {
                        // everything that is not on the other side
                        if rest.is_empty() || rest.iter().any(|t| t == OTHER) {
                            return Err(Fault::new(start.to(self.back()), "`other` are the values that nobody has listed: they stand on one side").rule("closed-list").fix("all but some: `in ('web', other) not ('test')`").fix("some and no more: `in ('web') not ('test', other)`"));
                        }
                        named.push(OTHER.to_string());
                        let not = rest.into_iter().map(|t| X { e: E::Text(t), span: start }).collect();
                        done(self, E::In(bx(a), not, true, named))
                    } else {
                        done(self, E::In(bx(a), list, false, rest))
                    }
                }
                "between" => {
                    let lo = self.expr_at(5)?;
                    self.word("and")?;
                    let hi = self.expr_at(5)?;
                    done(self, E::Between(bx(a), bx(lo), bx(hi)))
                }
                "is" => {
                    let not = self.eat("not");
                    self.word("null")?;
                    done(self, E::IsNull(bx(a), not))
                }
                "like" => {
                    let b = self.pattern()?;
                    done(self, E::Like(bx(a), bx(b), false))
                }
                "else" => {
                    let b = self.expr_at(6)?;
                    done(self, E::Else(bx(a), bx(b)))
                }
                "split" => {
                    self.word("by")?;
                    let b = self.expr_at(6)?;
                    done(self, E::Call(Box::new(Call { name: "split".into(), args: vec![a, b], ..Call::default() })))
                }
                "per" => {
                    let per = self.paths()?;
                    done(self, E::Call(Box::new(Call { name: "total".into(), args: vec![a], per: Some((per, vec![])), ..Call::default() })))
                }
                op => {
                    let b = self.expr_at(level + 1)?;
                    done(self, E::Bin(if op == "<>" { "!=" } else { op }, bx(a), bx(b)))
                }
            };
        }
        Ok(a)
    }

    /// What stands behind `like`. Before any other sign the databases do not agree what a backslash is.
    fn pattern(&mut self) -> Result<X> {
        let x = self.expr_at(5)?;
        if let E::Text(t) = &x.e {
            let mut signs = t.chars();
            while let Some(c) = signs.next() {
                if c == '\\' && !matches!(signs.next(), Some('%' | '_' | '\\')) {
                    return Err(Fault::new(x.span, "in a pattern a backslash stands before `%`, `_` or another backslash").fix("write two of them for a backslash itself"));
                }
            }
        }
        Ok(x)
    }

    fn in_list(&mut self) -> Result<Vec<X>> {
        self.sym("(")?;
        let mut v = vec![self.expr()?];
        while self.eat_sym(",") {
            v.push(self.expr()?);
        }
        self.sym(")")?;
        Ok(v)
    }

    fn unary(&mut self) -> Result<X> {
        let start = self.here();
        if self.eat_sym("-") {
            let x = self.unary()?;
            return Ok(X { span: start.to(x.span), e: E::Neg(Box::new(x)) });
        }
        if self.eat_sym("(") {
            let x = self.expr()?;
            self.sym(")")?;
            return Ok(X { e: x.e, span: start.to(self.back()) });
        }
        let e = match self.next() {
            Tok::Number(n) => E::Num(n),
            Tok::Text(t) => E::Text(t),
            Tok::Date(d) => E::Date(d),
            Tok::Word(w) => match w.as_str() {
                "true" => E::Bool(true),
                "false" => E::Bool(false),
                "null" => E::Null,
                word if named(word).is_some() && matches!(self.peek(), Tok::Text(_)) && self.here().start == self.back().end => return self.fragment(&w, start),
                "case" => self.case()?,
                "date" if matches!(self.peek(), Tok::Text(t) if is_day(t)) => {
                    let Tok::Text(d) = self.next() else { unreachable!("just seen") };
                    E::Date(d)
                }
                "interval" if matches!(self.peek(), Tok::Text(_) | Tok::Number(_)) => {
                    return Err(Fault::new(start, "there are no intervals here").fix("a difference: `later - earlier <= 30` for days, `hours(later - earlier) <= 48` for moments").fix("a later day: `day + 30`"));
                }
                _ if self.is_sym("(") => return self.call(w, start),
                _ => return self.way(w, start),
            },
            Tok::Name(w) => return self.way(w, start),
            _ => {
                self.i -= 1;
                return self.expected("a value");
            }
        };
        Ok(X { e, span: start.to(self.back()) })
    }

    /// `customer.country`, or a function of an engine.
    fn way(&mut self, first: String, start: Span) -> Result<X> {
        let mut path = vec![first];
        while self.is_sym(".") {
            self.next();
            path.push(if self.eat_sym("*") { "*".into() } else { self.name()? });
        }
        if self.is_sym("(") {
            return self.call(path.join("."), start);
        }
        Ok(X { e: E::Path(path), span: start.to(self.back()) })
    }

    fn case(&mut self) -> Result<E> {
        let subject = if self.is("when") { None } else { Some(self.expr()?) };
        let mut whens = vec![];
        while self.eat("when") {
            let mut c = self.expr()?;
            if let Some(s) = &subject {
                c = X { span: c.span, e: E::Bin("=", Box::new(s.clone()), Box::new(c)) };
            }
            self.word("then")?;
            // `else` closes the case here, it is not the infix `else`
            whens.push((c, self.branch()?));
        }
        let other = if self.eat("else") { Some(Box::new(self.expr()?)) } else { None };
        self.word("end")?;
        Ok(E::Case(whens, other))
    }

    /// A value inside `case`: the word `else` belongs to the case.
    fn branch(&mut self) -> Result<X> {
        // comparisons and logic are allowed in parentheses only; this keeps `then a else b` unambiguous
        self.expr_at(6)
    }

    fn call(&mut self, mut name: String, start: Span) -> Result<X> {
        let native = name.contains('.');
        // `quantile(0.9)(amount)`: the first parentheses belong to the name
        if native
            && let Some(end) = self.behind(self.i)
            && matches!(self.t.get(end).map(|t| &t.tok), Some(Tok::Sym("(")))
        {
            name = native::with_parameters(&name, &self.source[self.here().start as usize..self.t[end - 1].span.end as usize]);
            self.i = end;
        }
        let from = self.i;
        self.arguments(name, start).map_err(|f| {
            // lambdas, lists, casts: things that only the engine has
            if native && self.i < self.behind(from).unwrap_or(0) { f.fix("what this language has no words for is written as the engine writes it: `click\"\"\"arrayMap(x -> x + 1, {numbers})\"\"\"`") } else { f }
        })
    }

    fn arguments(&mut self, name: String, start: Span) -> Result<X> {
        self.sym("(")?;
        let mut c = Call { name, ..Call::default() };
        if let Some((engine, f)) = c.native() {
            c.many = native::many(engine, f);
        }
        c.distinct = self.eat("distinct");
        // `count(distinct (a, b))`: pairs, as in SQL
        if c.distinct && self.is_sym("(") {
            let at = self.i;
            self.next();
            loop {
                c.args.push(self.expr()?);
                if !self.eat_sym(",") {
                    break;
                }
            }
            if c.args.len() > 1 && self.eat_sym(")") {
                self.sym(")")?;
            } else {
                self.i = at;
                c.args.clear();
            }
        }
        if c.args.is_empty() && !self.eat_sym(")") {
            loop {
                c.args.push(self.expr()?);
                if !self.eat_sym(",") {
                    break;
                }
            }
            self.sym(")")?;
        }
        let aggregate = c.many || AGGREGATES.contains(&c.name.as_str());
        if c.native().is_some() && self.is_sym("[") {
            c.unit = Some(self.unit()?);
        }
        if aggregate && self.is("at") && matches!(self.ahead(1), Tok::Word(w) if w == "last") {
            self.next();
            self.next();
            let over = X { span: self.here(), e: E::Path(vec![self.name()?]) };
            self.word("per")?;
            c.at_last = Some((over, self.paths()?));
        } else if c.name == "avg" && self.is("at") && matches!(self.ahead(1), Tok::Word(w) if w == "every") {
            self.next();
            self.next();
            self.name()?;
            c.at_every = true;
        // `waiting(revenue) per month`: the whole number of a larger group, said by the word behind it
        } else if (!self.asking || matches!(c.name.as_str(), "rank" | "running")) && self.eat("per") {
            let per = self.paths()?;
            if self.is_sym(",") && !self.asking {
                return Err(Fault::new(self.here(), "only the first name after `per` is taken").fix("several names stand in parentheses: `min(day) per (account_id, site_id)`"));
            }
            let mut order = vec![];
            if !self.asking && self.eat("by") {
                loop {
                    let x = self.expr_at(6)?;
                    let desc = self.eat("desc");
                    order.push((x, desc));
                    if !self.eat_sym(",") {
                        break;
                    }
                }
            }
            c.per = Some((per, order));
        }
        if aggregate && self.eat("where") {
            c.filter = Some(self.expr_at(1)?);
        }
        Ok(X { e: E::Call(Box::new(c)), span: start.to(self.back()) })
    }

    fn paths(&mut self) -> Result<Vec<X>> {
        let one = |s: &mut Self| -> Result<X> {
            let start = s.here();
            let mut p = vec![s.name()?];
            while s.eat_sym(".") {
                p.push(s.name()?);
            }
            Ok(X { e: E::Path(p), span: start.to(s.back()) })
        };
        if self.eat_sym("(") {
            let mut v = vec![one(self)?];
            while self.eat_sym(",") {
                v.push(one(self)?);
            }
            self.sym(")")?;
            Ok(v)
        } else {
            Ok(vec![one(self)?])
        }
    }
}

fn is_day(t: &str) -> bool {
    t.len() == 10 && t.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })
}

/// The word of SQL, and ours.
fn of_sql(w: &str) -> Option<&'static str> {
    Some(match w.to_ascii_lowercase().as_str() {
        "integer" | "bigint" | "smallint" | "tinyint" | "hugeint" | "int8" | "int16" | "int32" | "int64" | "uint8" | "uint16" | "uint32" | "uint64" | "serial" | "long" => "int",
        "numeric" | "number" | "money" => "decimal",
        "double" | "real" | "float32" | "float64" => "float",
        "varchar" | "string" | "char" | "uuid" | "nvarchar" => "text",
        "boolean" => "bool",
        "timestamp" | "datetime" | "timestamptz" | "datetime64" => "time",
        "date32" => "date",
        _ => return None,
    })
}

fn is_type(t: &Tok) -> bool {
    matches!(t, Tok::Word(w) if ["int", "decimal", "float", "text", "bool", "date", "time"].contains(&w.as_str()))
}

/// What is said of a name is said of the function of the engine that makes its value. A text or a day has no unit.
fn told(x: &mut X, ty: Option<&String>, unit: Option<&UnitText>) {
    if let E::Call(c) = &mut x.e
        && c.native().is_some()
    {
        let none = ty.filter(|t| matches!(t.as_str(), "text" | "date" | "time" | "bool")).map(|_| UnitText::default());
        c.unit = c.unit.take().or(unit.cloned()).or(none);
    }
}
