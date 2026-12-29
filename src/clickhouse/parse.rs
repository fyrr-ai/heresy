//! Reads ClickHouse's SQL. It takes more than ClickHouse does: the text has already run there, so nobody needs a judge of its grammar here.
use super::kinds::{self, Type};
use crate::engine::Res;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Word,
    Quoted,
    Number,
    Text,
    Sign,
}

/// Names and texts are without their quotes.
#[derive(Clone, Debug)]
pub struct Token {
    pub shape: Shape,
    pub text: String,
}

pub struct Lexed {
    pub tokens: Vec<Token>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Name(Vec<String>),
    Number(String),
    Text(String),
    Null,
    Flag(bool),
    Call(Box<Call>), // an operator as well, by the name that ClickHouse has for it: `a + b` is plus(a, b)
    Case { of: Option<Box<Expr>>, when: Vec<(Expr, Expr)>, other: Option<Box<Expr>> },
    Cast(Box<Expr>, Type),
    Interval(Box<Expr>, String),
    Lambda(Vec<String>, Box<Expr>),
    Star(Vec<String>, Option<String>, Vec<Change>), // of a table, and only the columns that a pattern fits
    Query(Box<Query>),
    Named(Box<Expr>, String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Call {
    pub name: String,
    pub knobs: Vec<Expr>, // `quantile(0.5)(x)` has one
    pub args: Vec<Expr>,
    pub distinct: bool,
    pub filter: Option<Expr>,
    pub nulls: Option<bool>, // `respect nulls` is true, and `ignore nulls` false
    pub over: Option<Window>,
}

/// What stands behind a star.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Except(Vec<String>),
    Unlike(String),
    Replace(Vec<Expr>),
    Apply(Expr),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Window {
    pub base: Option<String>,
    pub by: Vec<Expr>,
    pub order: Vec<Order>,
    pub frame: Option<Frame>,
}

/// `rows between 1 preceding and current row`
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub unit: String,
    pub from: (Option<Expr>, String), // the text is what follows: `preceding`, `following`, `current row`, `unbounded preceding`
    pub to: (Option<Expr>, String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub by: Expr,
    pub down: bool,
    pub first: Option<bool>, // where the NULLs go
}

#[derive(Clone, Debug, PartialEq)]
pub enum With {
    Table(String, Vec<String>, Query),
    Value(String, Expr),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Query {
    pub with: Vec<With>,
    pub parts: Vec<(String, Part)>, // `union all`, `union distinct`, … before each part but the first
    pub settings: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Select(Box<Select>),
    Query(Box<Query>),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Select {
    pub distinct: bool,
    pub once: Vec<Expr>, // `distinct on (…)`
    pub items: Vec<Expr>,
    pub from: Vec<Join>,
    pub filters: Vec<Expr>, // `prewhere` and `where`
    pub group: Vec<Expr>,
    pub sets: Vec<Vec<Expr>>, // `grouping sets`, which `rollup` and `cube` are as well
    pub group_all: bool,
    pub having: Option<Expr>,
    pub windows: Vec<(String, Window)>,
    pub qualify: Option<Expr>,
    pub order: Vec<Order>,
    pub order_all: Option<Order>,
    pub each: Option<(Expr, Option<Expr>, Vec<Expr>)>, // `limit 1 offset 2 by a, b`
    pub limit: Option<Expr>,
    pub offset: Option<Expr>,
    pub ties: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    pub kind: String, // empty for the first table, else `inner`, `left`, `right`, `full`, `cross`, `array` or `left array`
    pub strict: String, // `any`, `semi`, `anti`, `asof`, or nothing
    pub table: Table,
    pub on: Option<Expr>,
    pub using: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub of: From,
    pub alias: Option<String>,
    pub last: bool, // `final`
}

#[derive(Clone, Debug, PartialEq)]
pub enum From {
    Name(Vec<String>),
    Query(Box<Query>),
    Call(String, Vec<Expr>),
    Arrays(Vec<Expr>),
}

/// The text of a quoted piece without its quotes and its escapes, and how long the piece is.
fn unquote(rest: &str) -> (String, usize) {
    let mut out = String::new();
    let mut chars = rest.char_indices();
    let quote = chars.next().unwrap().1;
    while let Some((i, c)) = chars.next() {
        if c == quote {
            if !rest[i + 1..].starts_with(quote) {
                return (out, i + 1);
            }
            chars.next();
            out.push(c);
        } else if c == '\\' {
            let Some((j, c)) = chars.next() else { break };
            match c {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '0' => out.push('\0'),
                'a' => out.push('\x07'),
                'b' => out.push('\x08'),
                'e' => out.push('\x1b'),
                'f' => out.push('\x0c'),
                'v' => out.push('\x0b'),
                'x' if rest.get(j + 1..j + 3).is_some_and(|hex| u8::from_str_radix(hex, 16).is_ok()) => {
                    out.push(u8::from_str_radix(&rest[j + 1..j + 3], 16).unwrap() as char);
                    chars.nth(1);
                }
                '\\' | '\'' | '"' | '`' | '/' => out.push(c),
                _ => out.extend(['\\', c]), // `\d` stays as it is
            }
        } else {
            out.push(c);
        }
    }
    (out, rest.len())
}

impl Lexed {
    pub fn new(text: &str) -> Lexed {
        const SIGNS: [&str; 10] = ["<=>", "->", "::", "||", "<=", ">=", "!=", "<>", "==", ".^"];
        let bytes = text.as_bytes();
        let part = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 128;
        let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
        let mut tokens: Vec<Token> = vec![];
        let mut at = 0;
        while at < bytes.len() {
            let (from, c, rest) = (at, bytes[at], &text[at..]);
            if c.is_ascii_whitespace() || rest.starts_with(['\u{a0}', '\u{feff}', '\u{200b}']) {
                at += rest.chars().next().map_or(1, char::len_utf8);
                continue;
            }
            if ["--", "# ", "#!"].iter().any(|start| rest.starts_with(start)) {
                at += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with("/*") {
                at += rest.find("*/").map_or(rest.len(), |end| end + 2);
                continue;
            }
            // `pair.1` is the first part of a tuple, and `.1` a number
            let last = tokens.last();
            let dot = last.is_some_and(|t| t.shape == Shape::Sign && t.text == ".");
            let part_of =
                tokens.len() > 1 && tokens[tokens.len() - 2].shape == Shape::Sign && tokens[tokens.len() - 2].text == ".";
            let value = last.is_some_and(|t| {
                t.shape != Shape::Sign && (t.shape != Shape::Number || part_of) || t.text == ")" || t.text == "]"
            });
            let tag = rest[1..].find('$').filter(|i| c == b'$' && rest.as_bytes()[1..=*i].iter().all(|c| part(*c) && *c != b'$'));
            let (shape, text) = match c {
                b'\'' | b'"' | b'`' => {
                    let (inside, length) = unquote(rest);
                    at += length;
                    (if c == b'\'' { Shape::Text } else { Shape::Quoted }, inside)
                }
                b'$' if tag.is_some() => {
                    let tag = &rest[..tag.unwrap() + 2];
                    let length = rest[tag.len()..].find(tag).unwrap_or(rest.len() - tag.len());
                    at = (at + length + 2 * tag.len()).min(bytes.len());
                    (Shape::Text, rest[tag.len()..tag.len() + length].to_string())
                }
                _ if digit(at) && dot => {
                    while digit(at) {
                        at += 1;
                    }
                    (Shape::Number, text[from..at].to_string())
                }
                _ if digit(at) || c == b'.' && digit(at + 1) && !value => {
                    let hex = rest.starts_with("0x") || rest.starts_with("0X");
                    while at < bytes.len() && (part(bytes[at]) || bytes[at] == b'.') {
                        at += 1;
                        // `1e-5`
                        if !hex && matches!(bytes[at - 1], b'e' | b'E') && matches!(bytes.get(at), Some(b'-' | b'+')) {
                            at += 1;
                        }
                    }
                    (Shape::Number, text[from..at].replace('_', ""))
                }
                _ if part(c) => {
                    while at < bytes.len() && part(bytes[at]) {
                        at += 1;
                    }
                    (Shape::Word, text[from..at].to_string())
                }
                _ => {
                    at += SIGNS.iter().find(|s| rest.starts_with(**s)).map_or(1, |s| s.len());
                    (Shape::Sign, text[from..at].to_string())
                }
            };
            tokens.push(Token { shape, text });
        }
        Lexed { tokens }
    }

    pub fn is(&self, at: usize, word: &str) -> bool {
        self.tokens.get(at).is_some_and(|t| matches!(t.shape, Shape::Word | Shape::Sign) && t.text.eq_ignore_ascii_case(word))
    }
}

/// Words that end an item of a list, so they are no name for it.
const AFTER: [&str; 56] = [
    "all",
    "and",
    "anti",
    "any",
    "array",
    "as",
    "asc",
    "asof",
    "between",
    "by",
    "cross",
    "desc",
    "div",
    "else",
    "end",
    "except",
    "final",
    "for",
    "format",
    "from",
    "full",
    "global",
    "group",
    "having",
    "ilike",
    "in",
    "inner",
    "interpolate",
    "intersect",
    "into",
    "is",
    "join",
    "left",
    "like",
    "limit",
    "mod",
    "not",
    "offset",
    "on",
    "or",
    "order",
    "paste",
    "prewhere",
    "qualify",
    "regexp",
    "right",
    "sample",
    "semi",
    "settings",
    "then",
    "union",
    "using",
    "when",
    "where",
    "window",
    "with",
];

struct Reader {
    lexed: Lexed,
    at: usize,
}

/// A whole query, as dbt writes it down for a model or a test.
pub fn query(text: &str) -> Res<Query> {
    whole(text, Reader::query)
}

/// Some expressions with commas between them, as `order_by` and `unique_key` of a model have them.
pub fn list(text: &str) -> Res<Vec<Expr>> {
    whole(text, |reader| reader.list(Reader::item))
}

fn whole<T>(text: &str, read: impl Fn(&mut Reader) -> Res<T>) -> Res<T> {
    let mut reader = Reader { lexed: Lexed::new(text), at: 0 };
    let read = read(&mut reader)?;
    while reader.eat(";") {}
    if reader.at < reader.lexed.tokens.len() { reader.lost() } else { Ok(read) }
}

pub fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call(Box::new(Call { name: name.to_string(), args, ..Call::default() }))
}

/// `a and b and c` is one call.
fn chain(name: &str, left: Expr, right: Expr) -> Expr {
    match left {
        Expr::Call(mut c) if c.name == name && ["and", "or", "concat"].contains(&name) => {
            c.args.push(right);
            Expr::Call(c)
        }
        left => call(name, vec![left, right]),
    }
}

/// The value of a text that is written down, maybe in pieces: `'a' || 'b'`.
pub fn said(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Text(text) => Some(text.clone()),
        Expr::Call(c) if c.name == "concat" => c.args.iter().map(said).collect::<Option<Vec<_>>>().map(|parts| parts.concat()),
        _ => None,
    }
}

pub fn missing(what: &str) -> String {
    format!("{what} is not translated from ClickHouse yet")
}

impl Reader {
    fn is(&self, word: &str) -> bool {
        self.lexed.is(self.at, word)
    }

    fn eat(&mut self, word: &str) -> bool {
        let found = self.is(word);
        self.at += usize::from(found);
        found
    }

    /// Several words in a row, or none of them.
    fn eats(&mut self, words: &[&str]) -> bool {
        let found = words.iter().enumerate().all(|(i, word)| self.lexed.is(self.at + i, word));
        self.at += if found { words.len() } else { 0 };
        found
    }

    fn need(&mut self, word: &str) -> Res<()> {
        if self.eat(word) { Ok(()) } else { self.lost() }
    }

    fn lost<T>(&self) -> Res<T> {
        let near: Vec<&str> = self.lexed.tokens.iter().skip(self.at.saturating_sub(3)).take(6).map(|t| t.text.as_str()).collect();
        Err(format!("sin cannot read this piece of its ClickHouse SQL: `{}`", near.join(" ")))
    }

    fn shape(&self) -> Option<Shape> {
        self.lexed.tokens.get(self.at).map(|t| t.shape)
    }

    fn name(&mut self) -> Res<String> {
        match self.lexed.tokens.get(self.at) {
            Some(t) if matches!(t.shape, Shape::Word | Shape::Quoted) => {
                self.at += 1;
                Ok(t.text.clone())
            }
            _ => self.lost(),
        }
    }

    fn names(&mut self) -> Res<Vec<String>> {
        let brackets = self.eat("(");
        let names = self.list(Reader::name)?;
        if brackets {
            self.need(")")?;
        }
        Ok(names)
    }

    fn list<T>(&mut self, one: impl Fn(&mut Reader) -> Res<T>) -> Res<Vec<T>> {
        let mut all = vec![one(self)?];
        while self.eat(",") {
            // a comma behind the last one is allowed
            if self.at == self.lexed.tokens.len() || self.is("from") {
                break;
            }
            all.push(one(self)?);
        }
        Ok(all)
    }

    fn query(&mut self) -> Res<Query> {
        let mut query = Query::default();
        if self.eat("with") {
            if self.eat("recursive") {
                return Err(missing("`with recursive`"));
            }
            query.with = self.list(Reader::with)?;
        }
        let mut set = String::new();
        loop {
            let part = if self.eat("(") {
                let inside = self.query()?;
                self.need(")")?;
                Part::Query(Box::new(inside))
            } else {
                Part::Select(Box::new(self.select(&mut query.settings)?))
            };
            query.parts.push((set, part));
            let Some(word) = ["union", "except", "intersect"].into_iter().find(|word| self.eat(word)) else { break };
            let how = ["all", "distinct"].into_iter().find(|word| self.eat(word));
            set = how.map_or(word.to_string(), |how| format!("{word} {how}"));
        }
        self.settings(&mut query.settings)?;
        if self.eat("format") {
            self.name()?;
        }
        Ok(query)
    }

    fn settings(&mut self, into: &mut Vec<(String, String)>) -> Res<()> {
        if self.eat("settings") {
            into.extend(self.list(|r| {
                let name = r.name()?;
                r.need("=")?;
                let minus = if r.eat("-") { "-" } else { "" };
                let value = r.lexed.tokens.get(r.at).map(|t| format!("{minus}{}", t.text));
                r.at += 1;
                Ok((name, value.unwrap_or_default()))
            })?);
        }
        Ok(())
    }

    fn with(&mut self) -> Res<With> {
        // `a as (select …)` and `a (x, y) as (select …)`
        let start = self.at;
        if let Ok(name) = self.name() {
            let columns = if self.is("(") { self.names().unwrap_or_default() } else { vec![] };
            if self.eat("as") {
                self.eat("materialized");
                let open = (self.at..).take_while(|i| self.lexed.is(*i, "(")).count();
                if open > 0 && ["select", "with", "from"].iter().any(|word| self.lexed.is(self.at + open, word)) {
                    self.at += 1;
                    let query = self.query()?;
                    self.need(")")?;
                    return Ok(With::Table(name, columns, query));
                }
            }
        }
        self.at = start;
        match self.item()? {
            Expr::Named(value, name) => Ok(With::Value(name, *value)),
            _ => self.lost(),
        }
    }

    fn select(&mut self, settings: &mut Vec<(String, String)>) -> Res<Select> {
        let mut select = Select::default();
        let first = self.is("from");
        if first {
            select.from = self.from()?;
        }
        self.need("select")?;
        if self.eat("distinct") {
            if self.eat("on") {
                self.need("(")?;
                select.once = self.list(Reader::item)?;
                self.need(")")?;
            } else {
                select.distinct = true;
            }
        }
        self.eat("all");
        select.items = self.list(Reader::output)?;
        if !first && self.is("from") {
            select.from = self.from()?;
        }
        for word in ["prewhere", "where"] {
            if self.eat(word) {
                select.filters.push(self.item()?);
            }
        }
        if self.eats(&["group", "by"]) {
            if self.eat("all") {
                select.group_all = true;
            } else if self.eats(&["grouping", "sets"]) {
                self.need("(")?;
                select.sets = self.list(|r| match r.item()? {
                    Expr::Call(c) if c.name == "tuple" => Ok(c.args),
                    one => Ok(vec![one]),
                })?;
                self.need(")")?;
                for key in select.sets.iter().flatten() {
                    if !select.group.contains(key) {
                        select.group.push(key.clone());
                    }
                }
            } else {
                let how = ["rollup", "cube"].into_iter().find(|word| self.is(word) && self.lexed.is(self.at + 1, "("));
                self.at += usize::from(how.is_some());
                select.group = self.list(Reader::item)?;
                if let (Some(_), [Expr::Call(c)]) = (how, select.group.as_slice()) {
                    select.group = c.args.clone();
                }
                let how = how.or_else(|| ["rollup", "cube"].into_iter().find(|word| self.eats(&["with", word])));
                let keys = &select.group;
                select.sets = match how {
                    Some("rollup") => (0..=keys.len()).rev().map(|n| keys[..n].to_vec()).collect(),
                    Some(_) if keys.len() < 10 => {
                        let set = |n: usize| (0..keys.len()).filter(|i| n >> i & 1 == 1).map(|i| keys[i].clone()).collect();
                        (0..1 << keys.len()).rev().map(set).collect()
                    }
                    _ => vec![],
                };
            }
            if self.eat("with") {
                return Err(missing(&format!("`group by … with {}`", self.name()?)));
            }
        }
        if self.eat("having") {
            select.having = Some(self.item()?);
        }
        if self.eat("window") {
            select.windows = self.list(|r| {
                let name = r.name()?;
                r.need("as")?;
                Ok((name, r.window()?))
            })?;
        }
        if self.eat("qualify") {
            select.qualify = Some(self.item()?);
        }
        if self.eats(&["order", "by"]) {
            if self.is("all") && !self.lexed.is(self.at + 1, "(") {
                select.order_all = Some(self.order()?);
            } else {
                select.order = self.list(Reader::order)?;
            }
            if self.is("interpolate") {
                return Err(missing("`interpolate`"));
            }
        }
        while self.eat("limit") {
            let mut count = self.item()?;
            let mut skip = None;
            if self.eat(",") {
                skip = Some(std::mem::replace(&mut count, self.item()?));
            } else if self.eat("offset") {
                skip = Some(self.item()?);
            }
            if self.eat("by") {
                select.each = Some((count, skip, self.list(Reader::item)?));
            } else {
                (select.limit, select.offset) = (Some(count), skip);
                select.ties = self.eats(&["with", "ties"]);
            }
        }
        if self.eat("offset") {
            select.offset = Some(self.item()?);
            let _ = self.eat("rows") || self.eat("row");
        }
        if self.eat("fetch") {
            let _ = self.eat("first") || self.eat("next");
            select.limit = Some(self.item()?);
            let _ = self.eat("rows") || self.eat("row");
            select.ties = self.eats(&["with", "ties"]);
            self.eat("only");
        }
        self.settings(settings)?;
        Ok(select)
    }

    fn from(&mut self) -> Res<Vec<Join>> {
        self.need("from")?;
        let first = self.table()?;
        let mut joins = vec![Join { kind: String::new(), strict: String::new(), table: first, on: None, using: vec![] }];
        loop {
            let start = self.at;
            if self.eat(",") {
                joins.push(Join { kind: "cross".into(), strict: String::new(), table: self.table()?, on: None, using: vec![] });
                continue;
            }
            let (mut kind, mut strict) = (String::new(), String::new());
            self.eat("global");
            loop {
                if let Some(word) = ["inner", "left", "right", "full", "cross", "paste"].into_iter().find(|word| self.eat(word)) {
                    kind = word.to_string();
                } else if let Some(word) = ["any", "all", "asof", "semi", "anti"].into_iter().find(|word| self.eat(word)) {
                    strict = if word == "all" { String::new() } else { word.to_string() };
                } else if !self.eat("outer") {
                    break;
                }
            }
            if self.eats(&["array", "join"]) {
                let kind = if kind == "left" { "left array" } else { "array" };
                let table = Table { of: From::Arrays(self.list(Reader::output)?), alias: None, last: false };
                joins.push(Join { kind: kind.into(), strict, table, on: None, using: vec![] });
                continue;
            }
            if !self.eat("join") {
                self.at = start;
                return Ok(joins);
            }
            if kind == "paste" {
                return Err(missing("`paste join`"));
            }
            let mut join = Join { kind, strict, table: self.table()?, on: None, using: vec![] };
            if join.kind.is_empty() {
                join.kind = "inner".into();
            }
            if self.eat("on") {
                join.on = Some(self.item()?);
            } else if self.eat("using") {
                join.using = self.names()?;
            }
            joins.push(join);
        }
    }

    fn table(&mut self) -> Res<Table> {
        let of = if self.eat("(") {
            // `((select …))`, and joins in brackets are not known
            let query = self.query()?;
            self.need(")")?;
            From::Query(Box::new(query))
        } else {
            let mut name = vec![self.name()?];
            while self.eat(".") {
                name.push(self.name()?);
            }
            if self.is("(") && name.len() == 1 {
                self.at += 1;
                let args = if self.is(")") { vec![] } else { self.list(Reader::item)? };
                self.need(")")?;
                From::Call(name.remove(0), args)
            } else {
                From::Name(name)
            }
        };
        let mut table = Table { of, alias: None, last: self.eat("final") };
        if self.eat("as")
            || self.shape() == Some(Shape::Quoted)
            || self.shape() == Some(Shape::Word) && !AFTER.iter().any(|w| self.is(w))
        {
            table.alias = Some(self.name()?);
        }
        table.last |= self.eat("final");
        if self.is("sample") {
            return Err("it reads a sample, which has other rows each time".into());
        }
        Ok(table)
    }

    fn window(&mut self) -> Res<Window> {
        let mut window = Window::default();
        if !self.eat("(") {
            window.base = Some(self.name()?);
            return Ok(window);
        }
        if matches!(self.shape(), Some(Shape::Word | Shape::Quoted))
            && !["partition", "order", "rows", "range", "groups"].iter().any(|w| self.is(w))
        {
            window.base = Some(self.name()?);
        }
        if self.eats(&["partition", "by"]) {
            window.by = self.list(Reader::item)?;
        }
        if self.eats(&["order", "by"]) {
            window.order = self.list(Reader::order)?;
        }
        if let Some(unit) = ["rows", "range", "groups"].into_iter().find(|word| self.eat(word)) {
            let between = self.eat("between");
            let from = self.edge()?;
            let mut to = (None, "current row".to_string());
            if between {
                self.need("and")?;
                to = self.edge()?;
            }
            window.frame = Some(Frame { unit: unit.to_string(), from, to });
        }
        self.need(")")?;
        Ok(window)
    }

    fn edge(&mut self) -> Res<(Option<Expr>, String)> {
        for words in [["current", "row"], ["unbounded", "preceding"], ["unbounded", "following"]] {
            if self.eats(&words) {
                return Ok((None, words.join(" ")));
            }
        }
        let by = self.level(8)?;
        let word = ["preceding", "following"].into_iter().find(|word| self.eat(word));
        word.map_or_else(|| self.lost(), |word| Ok((Some(by), word.to_string())))
    }

    fn order(&mut self) -> Res<Order> {
        let by = self.item()?;
        let down = self.eat("desc") || self.eat("descending");
        if !down {
            let _ = self.eat("asc") || self.eat("ascending");
        }
        let mut first = None;
        if self.eat("nulls") {
            first = Some(self.eat("first"));
            self.eat("last");
        }
        if self.is("collate") {
            return Err(missing("`collate`"));
        }
        if self.eats(&["with", "fill"]) {
            return Err(missing("`with fill`"));
        }
        Ok(Order { by, down, first })
    }

    /// An expression that can have a name: ClickHouse allows `sum(price * n as amount)`.
    fn item(&mut self) -> Res<Expr> {
        let expr = self.level(0)?;
        if self.eat("as") { Ok(Expr::Named(Box::new(expr), self.name()?)) } else { Ok(expr) }
    }

    /// One of a `select`, where the name needs no `as`.
    fn output(&mut self) -> Res<Expr> {
        let expr = self.item()?;
        let named = self.shape() == Some(Shape::Quoted) || self.shape() == Some(Shape::Word) && !AFTER.iter().any(|w| self.is(w));
        if named && !matches!(expr, Expr::Named(..)) { Ok(Expr::Named(Box::new(expr), self.name()?)) } else { Ok(expr) }
    }

    /// Everything that binds at least as strongly as this.
    fn level(&mut self, least: u8) -> Res<Expr> {
        const PAIRS: [(&str, &str, u8); 21] = [
            ("or", "or", 3),
            ("and", "and", 4),
            ("=", "equals", 9),
            ("==", "equals", 9),
            ("!=", "notEquals", 9),
            ("<>", "notEquals", 9),
            ("<=>", "isNotDistinctFrom", 9),
            ("<", "less", 9),
            (">", "greater", 9),
            ("<=", "lessOrEquals", 9),
            (">=", "greaterOrEquals", 9),
            ("like", "like", 9),
            ("ilike", "ilike", 9),
            ("regexp", "match", 9),
            ("||", "concat", 10),
            ("+", "plus", 11),
            ("-", "minus", 11),
            ("*", "multiply", 12),
            ("/", "divide", 12),
            ("%", "modulo", 12),
            ("mod", "modulo", 12),
        ];
        let mut left = if least <= 5 && self.is("not") && !self.lexed.is(self.at + 1, "between") {
            self.at += 1;
            call("not", vec![self.level(5)?])
        } else {
            self.unary()?
        };
        loop {
            if self.shape() == Some(Shape::Quoted) || self.shape() == Some(Shape::Text) {
                return Ok(left);
            }
            if let Some((sign, name, strength)) = PAIRS.into_iter().find(|p| self.is(p.0)).filter(|p| p.2 >= least) {
                self.need(sign)?;
                let right = self.level(strength + 1)?;
                left = chain(name, left, right);
                continue;
            }
            if least <= 12 && self.eat("div") {
                left = call("intDiv", vec![left, self.level(13)?]);
                continue;
            }
            if least <= 6 && self.eat("is") {
                let not = self.eat("not");
                if self.eats(&["distinct", "from"]) {
                    left = call(if not { "isNotDistinctFrom" } else { "isDistinctFrom" }, vec![left, self.level(7)?]);
                } else {
                    self.need("null")?;
                    left = call(if not { "isNotNull" } else { "isNull" }, vec![left]);
                }
                continue;
            }
            if least <= 2 && self.eat("?") {
                let yes = self.level(0)?;
                self.need(":")?;
                left = call("if", vec![left, yes, self.level(2)?]);
                continue;
            }
            let start = self.at;
            let not = self.eat("not");
            if least <= 7 && self.eat("between") {
                let from = self.level(8)?;
                self.need("and")?;
                left = call("between", vec![left, from, self.level(8)?]);
            } else if least <= 9 && (self.eat("in") || self.eats(&["global", "in"]) || self.eats(&["global", "not", "in"])) {
                let not = not || self.lexed.is(self.at - 2, "not");
                left = call(if not { "notIn" } else { "in" }, vec![left, self.set()?]);
                continue;
            } else if let Some(word) = ["like", "ilike", "regexp"].into_iter().find(|word| not && least <= 9 && self.eat(word)) {
                left = call(if word == "regexp" { "match" } else { word }, vec![left, self.level(10)?]);
            } else {
                self.at = start;
                return Ok(left);
            }
            if not {
                left = call("not", vec![left]);
            }
        }
    }

    /// What stands behind `in`: a query, or values, of which one in brackets is one as well.
    fn set(&mut self) -> Res<Expr> {
        if !self.is("(") || self.asks(self.at + 1) {
            return self.level(13);
        }
        self.at += 1;
        let list = if self.is(")") { vec![] } else { self.list(Reader::item)? };
        self.need(")")?;
        Ok(call("tuple", list))
    }

    /// Does a query start here?
    fn asks(&self, at: usize) -> bool {
        let open = (at..).take_while(|i| self.lexed.is(*i, "(")).count();
        self.lexed.is(at + open, "select") || self.lexed.is(at + open, "with") || self.lexed.is(at + open, "from")
    }

    fn unary(&mut self) -> Res<Expr> {
        if self.eat("-") {
            return Ok(match self.level(13)? {
                Expr::Number(n) if !n.starts_with('-') => Expr::Number(format!("-{n}")),
                other => call("negate", vec![other]),
            });
        }
        if self.eat("+") {
            return self.level(13);
        }
        let mut left = self.primary()?;
        loop {
            if self.eat("[") {
                let at = self.item()?;
                self.need("]")?;
                left = call("arrayElement", vec![left, at]);
            } else if self.eat("::") {
                left = Expr::Cast(Box::new(left), self.kind()?);
            } else if self.is(".") {
                self.at += 1;
                left = match self.shape() {
                    Some(Shape::Number) => {
                        self.at += 1;
                        call("tupleElement", vec![left, Expr::Number(self.lexed.tokens[self.at - 1].text.clone())])
                    }
                    _ => call("tupleElement", vec![left, Expr::Text(self.name()?)]),
                };
            } else {
                return Ok(left);
            }
        }
    }

    fn kind(&mut self) -> Res<Type> {
        kinds::one(&self.lexed, &mut self.at).map_or_else(|| self.lost(), Ok)
    }

    fn primary(&mut self) -> Res<Expr> {
        let Some(token) = self.lexed.tokens.get(self.at).cloned() else { return self.lost() };
        let next = |reader: &Reader, word: &str| reader.lexed.is(reader.at + 1, word);
        match token.shape {
            Shape::Number => {
                self.at += 1;
                Ok(Expr::Number(token.text))
            }
            Shape::Text => {
                self.at += 1;
                Ok(Expr::Text(token.text))
            }
            Shape::Sign => match token.text.as_str() {
                "(" => {
                    self.at += 1;
                    // `((select 1) + 1)` is no query, though it starts like one
                    let start = self.at;
                    if self.asks(start) {
                        match self.query() {
                            Ok(query) if self.eat(")") => return Ok(Expr::Query(Box::new(query))),
                            Err(why) if !self.is("(") && !self.lexed.is(start, "(") => return Err(why),
                            _ => self.at = start,
                        }
                    }
                    let mut list = if self.is(")") { vec![] } else { self.list(Reader::item)? };
                    // `(x,)` is a tuple as well
                    let tuple = list.len() != 1 || self.lexed.is(self.at - 1, ",");
                    self.need(")")?;
                    if self.eat("->") {
                        let names = list.into_iter().map(|e| if let Expr::Name(n) = e { Ok(n.concat()) } else { self.lost() });
                        return Ok(Expr::Lambda(names.collect::<Res<_>>()?, Box::new(self.level(1)?)));
                    }
                    Ok(if tuple { call("tuple", list) } else { list.remove(0) })
                }
                "[" => {
                    self.at += 1;
                    let list = if self.is("]") { vec![] } else { self.list(Reader::item)? };
                    self.need("]")?;
                    Ok(call("array", list))
                }
                "{" => {
                    self.at += 1;
                    let mut list = vec![];
                    while !self.eat("}") {
                        list.push(self.level(4)?);
                        let _ = self.eat(":") || self.eat(",");
                    }
                    Ok(call("map", list))
                }
                "*" => {
                    self.at += 1;
                    self.star(vec![], None)
                }
                _ => self.lost(),
            },
            Shape::Word => match token.text.to_ascii_lowercase().as_str() {
                "null" => {
                    self.at += 1;
                    Ok(Expr::Null)
                }
                word @ ("true" | "false") => {
                    self.at += 1;
                    Ok(Expr::Flag(word == "true"))
                }
                "case" => self.case(),
                // a column can have this name as well
                "interval" => {
                    let at = self.at;
                    self.interval().or_else(|_| {
                        self.at = at;
                        self.path()
                    })
                }
                word @ ("date" | "timestamp" | "datetime")
                    if self.lexed.tokens.get(self.at + 1).is_some_and(|t| t.shape == Shape::Text) =>
                {
                    self.at += 2;
                    let text = Expr::Text(self.lexed.tokens[self.at - 1].text.clone());
                    Ok(Expr::Cast(Box::new(text), Type::read(if word == "date" { "Date" } else { "DateTime" })))
                }
                "cast" if next(self, "(") => {
                    self.at += 2;
                    let of = self.level(0)?;
                    let cast = if self.eat("as") {
                        Expr::Cast(Box::new(of), self.kind()?)
                    } else {
                        self.need(",")?;
                        let Some(kind) = said(&self.level(0)?) else { return self.lost() };
                        Expr::Cast(Box::new(of), Type::read(&kind))
                    };
                    self.need(")")?;
                    Ok(cast)
                }
                "columns" if next(self, "(") => {
                    self.at += 2;
                    let Some(Expr::Text(like)) = self.list(Reader::item)?.pop() else {
                        return Err(missing("`columns` with a list"));
                    };
                    self.need(")")?;
                    self.star(vec![], Some(like))
                }
                "exists" if next(self, "(") => {
                    self.at += 1;
                    Ok(call("exists", vec![self.primary()?]))
                }
                _ => self.path(),
            },
            Shape::Quoted => self.path(),
        }
    }

    /// A name with its dots, a call, a star of a table, or the head of a lambda.
    fn path(&mut self) -> Res<Expr> {
        let mut name = vec![self.name()?];
        if self.is("(") {
            return self.call(name.remove(0));
        }
        if self.eat("->") {
            return Ok(Expr::Lambda(name, Box::new(self.level(1)?)));
        }
        while self.is(".") {
            if self.lexed.is(self.at + 1, "*") {
                self.at += 2;
                return self.star(name, None);
            }
            if self.lexed.is(self.at + 1, "columns") && self.lexed.is(self.at + 2, "(") {
                self.at += 3;
                let Expr::Text(like) = self.item()? else { return self.lost() };
                self.need(")")?;
                return self.star(name, Some(like));
            }
            if self.lexed.tokens.get(self.at + 1).is_none_or(|t| t.shape == Shape::Number) {
                break;
            }
            self.at += 1;
            name.push(self.name()?);
        }
        Ok(Expr::Name(name))
    }

    fn star(&mut self, table: Vec<String>, like: Option<String>) -> Res<Expr> {
        let mut changes = vec![];
        loop {
            if self.is("except") && !self.lexed.is(self.at + 1, "select") && !self.asks(self.at + 1) {
                self.at += 1;
                self.eat("strict");
                let text =
                    self.lexed.tokens.get(self.at + 1).filter(|t| self.is("(") && t.shape == Shape::Text).map(|t| t.text.clone());
                if let Some(text) = text {
                    self.at += 3;
                    changes.push(Change::Unlike(text));
                } else {
                    changes.push(Change::Except(if self.is("(") { self.names()? } else { vec![self.name()?] }));
                }
            } else if self.eat("replace") {
                self.eat("strict");
                let brackets = self.eat("(");
                changes.push(Change::Replace(if brackets { self.list(Reader::item)? } else { vec![self.item()?] }));
                if brackets {
                    self.need(")")?;
                }
            } else if self.eat("apply") {
                let brackets = self.eat("(");
                changes.push(Change::Apply(self.level(0)?));
                if brackets {
                    self.need(")")?;
                }
            } else {
                return Ok(Expr::Star(table, like, changes));
            }
        }
    }

    fn call(&mut self, name: String) -> Res<Expr> {
        let mut call = Call { name, ..Call::default() };
        call.args = self.arguments(&mut call.distinct, &call.name)?;
        if self.is("(") {
            call.knobs = std::mem::take(&mut call.args);
            call.args = self.arguments(&mut call.distinct, &call.name)?;
        }
        for (word, keep) in [("ignore", false), ("respect", true)] {
            if self.eats(&[word, "nulls"]) {
                call.nulls = Some(keep);
            }
        }
        if self.is("filter") && self.lexed.is(self.at + 1, "(") {
            self.at += 2;
            self.need("where")?;
            call.filter = Some(self.item()?);
            self.need(")")?;
        }
        if self.eat("over") {
            call.over = Some(self.window()?);
        }
        Ok(Expr::Call(Box::new(call)))
    }

    /// What is in the brackets of a call. `from` and `for` stand for commas in `substring(a from 2 for 3)` and `extract(day from a)`.
    fn arguments(&mut self, distinct: &mut bool, name: &str) -> Res<Vec<Expr>> {
        self.need("(")?;
        *distinct = self.eat("distinct");
        let mut args = vec![];
        if let Some(side) =
            ["both", "leading", "trailing"].into_iter().find(|word| name.eq_ignore_ascii_case("trim") && self.eat(word))
        {
            args.push(Expr::Text(side.to_string()));
        }
        while !self.eat(")") {
            let query =
                self.is("select") || self.is("with") && !self.lexed.is(self.at + 1, ",") && !self.lexed.is(self.at + 1, ")");
            args.push(if query { Expr::Query(Box::new(self.query()?)) } else { self.item()? });
            for (word, keep) in [("ignore", false), ("respect", true)] {
                if self.eats(&[word, "nulls"]) {
                    return Err(missing(if keep { "`respect nulls` in brackets" } else { "`ignore nulls` in brackets" }));
                }
            }
            if self.is("order") {
                return Err(missing(&format!("`order by` in `{name}`")));
            }
            if !(self.eat(",") || self.eat("from") || self.eat("for") || self.is(")")) {
                return self.lost();
            }
        }
        Ok(args)
    }

    fn case(&mut self) -> Res<Expr> {
        self.need("case")?;
        let of = if self.is("when") { None } else { Some(Box::new(self.level(0)?)) };
        let mut when = vec![];
        while self.eat("when") {
            let test = self.level(0)?;
            self.need("then")?;
            when.push((test, self.item()?));
        }
        let other = if self.eat("else") { Some(Box::new(self.item()?)) } else { None };
        self.need("end")?;
        Ok(Expr::Case { of, when, other })
    }

    /// `interval 1 day`, `interval '1' day` and `interval '1 day'`
    fn interval(&mut self) -> Res<Expr> {
        self.at += 1;
        if let Some(text) = self.lexed.tokens.get(self.at).filter(|t| t.shape == Shape::Text && t.text.contains(' ')) {
            let words: Vec<String> = text.text.split_whitespace().map(str::to_string).collect();
            self.at += 1;
            return match words.as_slice() {
                [number, unit] => Ok(Expr::Interval(Box::new(Expr::Number(number.clone())), unit.clone())),
                _ => Err(missing("an interval of several parts")),
            };
        }
        let by = match self.level(11)? {
            Expr::Text(number) => Expr::Number(number),
            other => other,
        };
        let unit = self.name()?;
        if super::functions::unit(&unit).is_none() { self.lost() } else { Ok(Expr::Interval(Box::new(by), unit)) }
    }
}
