//! Just enough SQL: a lexer. Whether a text is a query at all, and what it means, is the engine's decision.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Word,
    Quoted,
    Number,
    Text,
    Sign,
    Open,
    Close,
}

/// A piece of the text, from `a` to `b`, inside `depth` brackets.
#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub kind: Kind,
    pub a: usize,
    pub b: usize,
    pub depth: usize,
}

pub struct Sql<'a> {
    pub text: &'a str,
    pub tokens: Vec<Token>,
}

const SIGNS: [&str; 14] = ["->>", "<=>", "!~~", "<=", ">=", "!=", "<>", "==", "->", "::", "||", "=>", "//", "**"];

impl<'a> Sql<'a> {
    pub fn new(text: &'a str) -> Sql<'a> {
        let bytes = text.as_bytes();
        let part = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 128;
        let (mut tokens, mut at, mut depth) = (vec![], 0, 0usize);
        while at < bytes.len() {
            let (a, c, rest) = (at, bytes[at], &text[at..]);
            if c.is_ascii_whitespace() {
                at += 1;
                continue;
            }
            if rest.starts_with("--") {
                at += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with("/*") {
                at += rest.find("*/").map_or(rest.len(), |end| end + 2);
                continue;
            }
            let kind = match c {
                b'\'' | b'"' | b'`' => {
                    at += 1;
                    while at < bytes.len() && (bytes[at] != c || bytes.get(at + 1) == Some(&c)) {
                        at += if bytes[at] == c { 2 } else { 1 };
                    }
                    at = (at + 1).min(bytes.len());
                    if c == b'\'' { Kind::Text } else { Kind::Quoted }
                }
                b'$' if rest[1..].find('$').is_some_and(|i| rest.as_bytes()[1..=i].iter().all(|c| part(*c) && *c != b'$')) => {
                    let tag = &rest[..rest[1..].find('$').unwrap() + 2];
                    at += rest[tag.len()..].find(tag).map_or(rest.len(), |end| end + 2 * tag.len());
                    Kind::Text
                }
                b'0'..=b'9' => {
                    while at < bytes.len() && (part(bytes[at]) || bytes[at] == b'.') {
                        at += 1;
                    }
                    Kind::Number
                }
                b'(' | b'[' | b'{' => {
                    at += 1;
                    Kind::Open
                }
                b')' | b']' | b'}' => {
                    at += 1;
                    depth = depth.saturating_sub(1);
                    Kind::Close
                }
                _ if part(c) => {
                    while at < bytes.len() && part(bytes[at]) {
                        at += 1;
                    }
                    Kind::Word
                }
                _ => {
                    at += SIGNS.iter().find(|s| rest.starts_with(**s)).map_or(1, |s| s.len());
                    Kind::Sign
                }
            };
            tokens.push(Token { kind, a, b: at, depth });
            depth += usize::from(kind == Kind::Open);
        }
        Sql { text, tokens }
    }

    /// The text of a token, or nothing past the end.
    pub fn raw(&self, i: usize) -> &'a str {
        self.tokens.get(i).map_or("", |t| &self.text[t.a..t.b])
    }

    /// The token in lower case; names lose their quotes, so `"Order_ID"` and `order_id` are the same.
    pub fn low(&self, i: usize) -> String {
        match self.tokens.get(i).map(|t| t.kind) {
            Some(Kind::Quoted) => unquote(self.raw(i)).to_ascii_lowercase(),
            Some(Kind::Text) | None => String::new(),
            _ => self.raw(i).to_ascii_lowercase(),
        }
    }

    pub fn is(&self, i: usize, word: &str) -> bool {
        self.tokens.get(i).is_some_and(|t| t.kind != Kind::Quoted && t.kind != Kind::Text)
            && self.raw(i).eq_ignore_ascii_case(word)
    }

    pub fn kind(&self, i: usize) -> Option<Kind> {
        self.tokens.get(i).map(|t| t.kind)
    }

    pub fn name(&self, i: usize) -> bool {
        matches!(self.kind(i), Some(Kind::Word | Kind::Quoted))
    }

    /// The bracket that closes the one at `i`.
    pub fn close(&self, i: usize) -> usize {
        let depth = self.tokens[i].depth;
        (i + 1..self.tokens.len())
            .find(|j| self.tokens[*j].kind == Kind::Close && self.tokens[*j].depth == depth)
            .unwrap_or(self.tokens.len() - 1)
    }

    /// The conditions after `when`, in `filter (where …)` and at the start of `if(…)`: the first token and the one behind the last.
    pub fn conditions(&self) -> Vec<(usize, usize)> {
        let from = |i: usize| match self.low(i).as_str() {
            "when" => Some(i + 1),
            "filter" if self.is(i + 1, "(") => Some(i + 2 + usize::from(self.is(i + 2, "where"))),
            "if" if self.is(i + 1, "(") => Some(i + 2),
            _ => None,
        };
        let whole = |from: usize| {
            let (depth, mut cases) = (self.tokens.get(from)?.depth, 0);
            let ends = |i: &usize| {
                let own = self.tokens[*i].depth == depth;
                cases += i32::from(own && self.is(*i, "case")) - i32::from(own && self.is(*i, "end"));
                self.tokens[*i].depth < depth || own && cases == 0 && (self.is(*i, "then") || self.is(*i, ","))
            };
            (from..self.tokens.len()).find(ends).filter(|to| *to > from).map(|to| (from, to))
        };
        (0..self.tokens.len()).filter_map(from).filter_map(whole).collect()
    }

    /// Its clauses: what stands between two of these words, and each item of a list of columns.
    pub fn clauses(&self) -> Vec<(usize, usize)> {
        const WORDS: [&str; 21] = [
            "select", "from", "join", "where", "on", "using", "and", "or", "when", "then", "else", "end", "case", "having",
            "qualify", "union", "values", "by", "limit", "with", "as",
        ];
        let (mut found, mut from, mut level) = (vec![], 0, 0);
        for i in 0..self.tokens.len() {
            let depth = self.tokens[i].depth;
            let word = self.kind(i) == Some(Kind::Word) && WORDS.contains(&self.low(i).as_str());
            level = if word { depth } else { level.min(depth) };
            if word || depth == level && self.is(i, ",") {
                found.push((from, i));
                from = i + 1;
            }
        }
        found.push((from, self.tokens.len()));
        found.retain(|(from, to)| from < to);
        found
    }

    /// The text with some of its pieces replaced.
    pub fn replace(&self, mut edits: Vec<(usize, usize, String)>) -> String {
        edits.sort_by_key(|e| e.0);
        let (mut out, mut at) = (String::new(), 0);
        for (a, b, new) in edits {
            out.push_str(&self.text[at..a]);
            out.push_str(&new);
            at = b;
        }
        out + &self.text[at..]
    }

    /// Every name with its dots, and every file that is read: `"shop"."raw"."orders"`, `read_csv('orders.csv')`, `'orders.parquet'`.
    /// Token ranges; a column looks like a table here.
    pub fn tables(&self) -> Vec<(usize, usize)> {
        let (mut found, mut i) = (vec![], 0);
        while i < self.tokens.len() {
            let mut end = i;
            if self.reads_file(i) {
                end = if self.is(i + 1, "(") { self.close(i + 1) + 1 } else { i + 1 };
            } else if self.name(i) {
                end += 1;
                while self.is(end, ".") && self.name(end + 1) {
                    end += 2;
                }
            }
            if end > i {
                found.push((i, end));
            }
            i = end.max(i + 1);
        }
        found
    }

    /// Does the token begin a file that is read as a table?
    pub fn reads_file(&self, i: usize) -> bool {
        let name = self.low(i);
        let reader = self.kind(i) == Some(Kind::Word)
            && self.is(i + 1, "(")
            && (name.starts_with("read_") || name.ends_with("_scan") || name == "st_read");
        // `from 'orders.csv'`, but neither `extract(day from '2026-01-01')` nor `status is distinct from 'paid'`
        let depth = self.tokens.get(i).map_or(0, |t| t.depth);
        let selected = || {
            (0..i)
                .rev()
                .take_while(|j| self.tokens[*j].depth >= depth)
                .any(|j| self.tokens[j].depth == depth && self.is(j, "select"))
        };
        let clause = |i: usize| self.is(i, "join") || self.is(i, "from") && !(i > 0 && self.is(i - 1, "distinct"));
        reader || self.kind(i) == Some(Kind::Text) && i > 0 && clause(i - 1) && selected()
    }

    /// Tokens as something that can be compared: names in lower case and without quotes, texts as they are.
    pub fn tags(&self, from: usize, to: usize) -> Vec<String> {
        (from..to).map(|i| if self.kind(i) == Some(Kind::Text) { self.raw(i).to_string() } else { self.low(i) }).collect()
    }

    /// Reads every table from somewhere else: the tags of a table, and what stands there instead.
    pub fn redirect(&self, tables: &[(&[String], String)]) -> String {
        let mut edits = vec![];
        for (from, to) in self.tables() {
            let tags = self.tags(from, to);
            let Some((_, with)) = tables.iter().find(|(table, _)| *table == tags) else { continue };
            let alias = self.is(to, "as")
                || (self.name(to) && (self.kind(to) == Some(Kind::Quoted) || !AFTER.contains(&self.low(to).as_str())));
            let name = if alias { String::new() } else { format!(" as {}", quote(&short(&tags))) };
            edits.push((self.tokens[from].a, self.tokens[to - 1].b, format!("{with}{name}")));
        }
        self.replace(edits)
    }

    /// Stops the clock at noon of a day: the same check must give the same answer tomorrow.
    pub fn stop_clock(&self, day: &str) -> String {
        let mut edits = vec![];
        for i in 0..self.tokens.len() {
            let call = self.is(i + 1, "(") && self.is(i + 2, ")");
            let new = match self.low(i).as_str() {
                _ if self.kind(i) != Some(Kind::Word) || (i > 0 && self.is(i - 1, ".")) => continue,
                "current_date" => format!("date '{day}'"),
                "today" if call => format!("date '{day}'"),
                "current_timestamp" => format!("timestamptz '{day} 12:00:00+00'"),
                "now" | "get_current_timestamp" | "transaction_timestamp" if call => format!("timestamptz '{day} 12:00:00+00'"),
                "localtimestamp" => format!("timestamp '{day} 12:00:00'"),
                "current_localtimestamp" if call => format!("timestamp '{day} 12:00:00'"),
                "current_time" => "timetz '12:00:00+00'".to_string(),
                "localtime" => "time '12:00:00'".to_string(),
                "current_localtime" if call => "time '12:00:00'".to_string(),
                _ => continue,
            };
            edits.push((self.tokens[i].a, self.tokens[if call { i + 2 } else { i }].b, new));
        }
        self.replace(edits)
    }

    /// Why nobody can say what the query gives, if that is so.
    pub fn moody(&self) -> Option<String> {
        const LUCKY: [&str; 7] = ["random", "uuid", "gen_random_uuid", "uuidv4", "uuidv7", "nextval", "currval"];
        let lucky =
            |i: &usize| self.is(i + 1, "(") && self.kind(*i) == Some(Kind::Word) && LUCKY.contains(&self.low(*i).as_str());
        if let Some(i) = (0..self.tokens.len()).find(lucky) {
            return Some(format!("{}() gives another result each time", self.low(i)));
        }
        if self.says("tablesample") || (1..self.tokens.len()).any(|i| self.is(i - 1, "using") && self.is(i, "sample")) {
            return Some("a sample has other rows each time".into());
        }
        // `pivot sales on country using sum(amount)`, without the countries
        let unlisted = |i: usize| {
            let mut on = if self.is(i + 1, "(") { self.close(i + 1) + 1 } else { i + 2 };
            while self.is(on, ".") {
                on += 2;
            }
            let own = |j: &usize| self.tokens[*j].depth == self.tokens[i].depth;
            let ends = |j: &usize| ["using", "group", "order", "limit", ")"].iter().any(|word| self.is(*j, word));
            self.is(on, "on") && !(on..self.tokens.len()).filter(own).take_while(|j| !ends(j)).any(|j| self.is(j, "in"))
        };
        let pivot = |i: &usize| (self.is(*i, "pivot") || self.is(*i, "pivot_wider")) && unlisted(*i);
        let some = (0..self.tokens.len()).any(|i| pivot(&i));
        some.then(|| "it has other columns when the data are others: tell `pivot` with `in` which ones there are".into())
    }

    /// By what its rows are sorted at its end, for a query that reads it and has one more column in front.
    pub fn order(&self) -> Option<String> {
        let outside = |i: &usize| self.tokens[*i].depth == 0;
        let all = self.tokens.len();
        let from = (0..all).filter(outside).rfind(|i| self.is(*i, "order") && self.is(i + 1, "by"))? + 2;
        let ends = |i: &usize| ["limit", "offset", "fetch"].iter().any(|word| self.is(*i, word));
        let to = (from..all).filter(outside).find(ends).unwrap_or(all);
        let by = Sql::new(&self.text[self.tokens.get(from)?.a..self.tokens[to - 1].b]);
        let place = |i: &usize| {
            let whole = i + 1 == by.tokens.len() || [",", "asc", "desc", "nulls"].iter().any(|word| by.is(i + 1, word));
            by.tokens[*i].depth == 0 && whole && (*i == 0 || by.is(i - 1, ","))
        };
        let next = |i: usize| Some((by.tokens[i].a, by.tokens[i].b, (by.raw(i).parse::<usize>().ok()? + 1).to_string()));
        Some(by.replace((0..by.tokens.len()).filter(place).filter_map(next).collect()))
    }

    /// `with a as (…), b as (…) select …` as a query for each of these names: is there a row in it?
    pub fn steps(&self) -> Vec<(String, String)> {
        if !self.is(0, "with") {
            return vec![];
        }
        let (mut found, mut i) = (vec![], if self.is(1, "recursive") { 2 } else { 1 });
        while self.name(i) {
            let name = self.raw(i);
            // `name (columns) as materialized (…)`
            let Some(open) =
                (i + 1..self.tokens.len()).find(|j| self.is(*j, "(") && (self.is(j - 1, "as") || self.is(j - 1, "materialized")))
            else {
                break;
            };
            let close = self.close(open);
            found.push((name.to_ascii_lowercase(), format!("{}\nselect * from {name}", &self.text[..self.tokens[close].b])));
            if !self.is(close + 1, ",") {
                break;
            }
            i = close + 2;
        }
        found
    }

    /// The same query with the parts of every `union all` the other way round, if there is one: nothing says in which order they come. An empty
    /// part in front of them keeps the names of the columns.
    pub fn swapped(&self) -> Option<String> {
        let some = self.says("union") && !self.says("recursive");
        some.then(|| self.unions(0, self.tokens.len(), true)).filter(|new| new.contains("where false)"))
    }

    /// The same query with an order for what DuckDB takes in the order in which it is written: `union all` with a `limit` behind it.
    pub fn placed(&self) -> Option<String> {
        let some = self.says("union") && self.says("limit") && !self.says("recursive");
        some.then(|| self.unions(0, self.tokens.len(), false)).filter(|new| new.contains("_sin_part"))
    }

    fn unions(&self, from: usize, to: usize, swap: bool) -> String {
        if from >= to {
            return String::new();
        }
        let own = |i: &usize| self.tokens[*i].depth == self.tokens[from].depth;
        // these tokens as they are, but with everything in brackets the other way round
        let copy = |from: usize, to: usize| {
            let (mut out, mut at, mut i) = (String::new(), from, from);
            while i < to {
                if own(&i) && self.is(i, "(") {
                    let close = self.close(i);
                    out += &self.text[self.tokens[at].a..self.tokens[i].b];
                    out += &self.unions(i + 1, close, swap);
                    (at, i) = (close, close);
                }
                i += 1;
            }
            if from < to { out + &self.text[self.tokens[at].a..self.tokens[to - 1].b] } else { out }
        };
        let mut start = from;
        while self.is(from, "with") {
            let body = |j: &usize| own(j) && self.is(*j, "(") && (self.is(j - 1, "as") || self.is(j - 1, "materialized"));
            let Some(open) = (start + 1..to).find(body) else { return copy(from, to) };
            start = self.close(open) + 1;
            if !self.is(start, ",") {
                break;
            }
        }
        let found = |word: &str| (start..to).filter(own).filter(|i| self.is(*i, word)).collect::<Vec<usize>>();
        let named = |i: usize| self.is(i + 2, "by") && self.is(i + 3, "name");
        let unions = found("union");
        let plain = unions.iter().all(|i| self.is(i + 1, "all") && named(*i) == named(unions[0]));
        if unions.is_empty() || !plain || !found("except").is_empty() || !found("intersect").is_empty() {
            return copy(from, to);
        }
        let (word, length) = if named(unions[0]) { ("union all by name", 4) } else { ("union all", 2) };
        let last = unions[unions.len() - 1];
        let end = ["order", "limit", "offset"].iter().flat_map(|w| found(w)).filter(|i| *i > last).min().unwrap_or(to);
        let limited = self.is(end, "limit") && end < to;
        if limited == swap {
            return copy(from, to);
        }
        let starts = [start].into_iter().chain(unions.iter().map(|i| i + length));
        let parts: Vec<String> = starts.zip(unions.iter().copied().chain([end])).map(|(a, b)| copy(a, b)).collect();
        let (first, rest) = (copy(from, start), copy(end, to));
        if swap {
            let turned: String = parts.iter().rev().map(|part| format!(" {word} ({part}\n)")).collect();
            return format!("{first} (select * from ({}\n) where false){turned} {rest}", parts[0]);
        }
        let parts = parts.iter().enumerate().map(|(i, part)| format!("select *, {i} as _sin_part from ({part}\n)"));
        let parts = parts.collect::<Vec<_>>().join(&format!(" {word} "));
        format!("{first} select * exclude (_sin_part) from ({parts}) order by _sin_part {rest}")
    }

    pub fn says(&self, word: &str) -> bool {
        (0..self.tokens.len()).any(|i| self.is(i, word))
    }

    /// Does it judge each row by itself?
    pub fn row_by_row(&self) -> bool {
        const TOGETHER: [&str; 11] =
            ["join", "group", "having", "over", "distinct", "union", "except", "intersect", "exists", "in", "count"];
        !TOGETHER.into_iter().any(|w| self.says(w))
    }
}

/// The days of two runs, where a day goes by between them. Everything else is computed on the second one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clock {
    pub yesterday: &'static str,
    pub today: &'static str,
}

impl Clock {
    /// Only a week ends between these two.
    const USUAL: Clock = Clock { yesterday: "2026-03-01", today: "2026-03-02" };
    /// And here a month, a quarter and a year end as well. Nearly no SQL says anything else about this new year.
    const TURN: Clock = Clock { yesterday: "2028-12-31", today: "2029-01-01" };

    /// The days for a model: SQL that asks the clock for the month has to see that another one begins.
    pub fn of<'a>(mut texts: impl Iterator<Item = &'a str>) -> Clock {
        const PARTS: [&str; 12] = [
            "month",
            "quarter",
            "year",
            "isoyear",
            "decade",
            "century",
            "monthname",
            "last_day",
            "yearweek",
            "dayofyear",
            "doy",
            "make_date",
        ];
        let turns = |text: &str| {
            let sql = Sql::new(text);
            let part = |i: usize| match sql.kind(i) {
                Some(Kind::Word) => {
                    let field = i > 1 && sql.is(i - 1, "(") && sql.is(i - 2, "extract");
                    PARTS.contains(&sql.low(i).as_str()) && (field || sql.is(i + 1, "("))
                }
                // `interval '1 month'` looks back from any day in the same way
                Some(Kind::Text) if i > 0 && sql.is(i - 1, "interval") => false,
                Some(Kind::Text) => {
                    let said = unquote(sql.raw(i)).to_ascii_lowercase();
                    PARTS.contains(&said.trim_end_matches('s')) || ["%m", "%y", "%b", "%j"].iter().any(|f| said.contains(f))
                }
                _ => false,
            };
            (0..sql.tokens.len()).any(part)
        };
        if texts.any(|text| Clock::asked(text) && turns(text)) { Clock::TURN } else { Clock::USUAL }
    }

    /// Does the SQL ask what time it is?
    pub fn asked(text: &str) -> bool {
        Sql::new(text).stop_clock("") != text
    }

    /// Does the SQL name the day on which everything is computed?
    pub fn named(text: &str) -> bool {
        [Clock::USUAL, Clock::TURN].iter().any(|clock| text.contains(clock.today))
    }
}

impl Default for Clock {
    fn default() -> Clock {
        Clock::USUAL
    }
}

/// Words that can follow a table without being its new name.
const AFTER: [&str; 34] = [
    "where",
    "join",
    "left",
    "right",
    "inner",
    "full",
    "cross",
    "on",
    "using",
    "group",
    "order",
    "limit",
    "union",
    "except",
    "intersect",
    "qualify",
    "having",
    "window",
    "natural",
    "asof",
    "semi",
    "anti",
    "positional",
    "tablesample",
    "pivot",
    "unpivot",
    "offset",
    "fetch",
    "when",
    "then",
    "sample",
    "at",
    "set",
    "returning",
];

pub fn unquote(name: &str) -> String {
    let quote = &name[..1];
    name[1..name.len().max(2) - 1].replace(&format!("{quote}{quote}"), quote)
}

/// A name without its quotes, if it has some.
pub fn name(name: &str) -> String {
    if name.starts_with('"') { unquote(name) } else { name.to_string() }
}

pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub fn text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// What a query calls a table that has no alias: the last part of its name, or the name of a file without its folder and its ending.
pub fn short(tags: &[String]) -> String {
    match tags {
        [file] if file.starts_with('\'') => {
            unquote(file).rsplit('/').next().unwrap_or_default().split('.').next().unwrap_or_default().to_string()
        }
        [reader, open, ..] if open == "(" => reader.clone(),
        _ => tags.last().cloned().unwrap_or_default(),
    }
}
