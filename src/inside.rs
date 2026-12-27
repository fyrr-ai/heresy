//! What a text of SQL decides. Nobody here understands SQL as an engine does. But the places where rows are chosen, where one value
//! stands for another, where a join finds nobody and where somebody wrote a number can be seen, and they are asked for like
//! everywhere else: with a sentence in the program, and with a look at the rows.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::db::Db;
use crate::native::{last_part, name_parts, names, skip};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Name,
    Number,
    Text,
    Open,
    Close,
    Sign,
}

/// A word, a number, a sign: what stands between blanks and comments.
#[derive(Clone, Debug)]
struct Bit {
    at: Range<usize>,
    kind: Kind,
    /// in capitals, with its dots; a name in quotes is no word of SQL, whatever it says
    up: String,
    /// so many parentheses are open around it
    depth: usize,
    /// the other parenthesis
    pair: usize,
}

const SIGNS: [&str; 9] = ["->>", "<=", ">=", "<>", "!=", "==", "||", "::", "->"];

fn bits(text: &str, backslash: bool) -> Vec<Bit> {
    let b = text.as_bytes();
    let all = names(text, backslash);
    let (mut out, mut open, mut i, mut n): (Vec<Bit>, Vec<usize>, usize, usize) = (vec![], vec![], 0, 0);
    while i < b.len() {
        let depth = open.len();
        let mut bit = |to: usize, kind: Kind, up: String, depth: usize| out.push(Bit { at: i..to, kind, up, depth, pair: usize::MAX });
        while n < all.len() && all[n].from < i {
            n += 1;
        }
        if n < all.len() && all[n].from == i && all[n].name != "*" {
            let word = &all[n];
            bit(word.to, Kind::Name, if word.quoted { "\"".into() } else { word.name.to_uppercase() }, depth);
            i = word.to;
        } else if let Some(j) = skip(b, i, backslash) {
            if b[i] == b'\'' || b[i] == b'$' {
                bit(j, Kind::Text, String::new(), depth);
            }
            i = j;
        } else if b[i].is_ascii_digit() || b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'.' || b[j] == b'_') {
                j += 1;
            }
            bit(j, Kind::Number, String::new(), depth);
            i = j;
        } else if b[i].is_ascii_whitespace() {
            i += 1;
        } else if matches!(b[i], b'(' | b'[' | b'{') {
            bit(i + 1, Kind::Open, String::new(), depth);
            open.push(out.len() - 1);
            i += 1;
        } else if matches!(b[i], b')' | b']' | b'}') {
            let from = open.pop();
            bit(i + 1, Kind::Close, String::new(), open.len());
            if let Some(from) = from {
                let last = out.len() - 1;
                out[from].pair = last;
                out[last].pair = from;
            }
            i += 1;
        } else {
            let sign = SIGNS.iter().find(|s| text[i..].starts_with(**s)).map_or_else(|| text[i..].chars().next().expect("not at the end").to_string(), |s| s.to_string());
            bit(i + sign.len(), Kind::Sign, sign.clone(), depth);
            i += sign.len();
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// rows without a partner are left out
    Inner,
    Left,
    /// what it does is not looked at
    Other,
}

#[derive(Clone, Debug)]
pub struct Join {
    pub way: Way,
    /// where its first word stands: what is before it is joined already
    at: usize,
    table: Range<usize>,
    pub alias: String,
    /// `on ...` or `using (...)`, with that word
    on: Range<usize>,
}

/// One SELECT of a text.
#[derive(Clone, Debug)]
pub struct Step {
    /// `cultures as (...)`; empty for the last one
    pub name: String,
    /// what it can read of the `with` around it
    with: Vec<Range<usize>>,
    recursive: bool,
    /// it reads only what stands in `with` and in its own FROM, so it can be asked alone
    pub alone: bool,
    items: Range<usize>,
    from: Range<usize>,
    pub joins: Vec<Join>,
    filter: Range<usize>,
    /// `where a and b`: a, b
    conditions: Vec<Range<usize>>,
    group: Range<usize>,
    having: Vec<Range<usize>>,
    /// `settings join_use_nulls = 1`
    settings: Range<usize>,
}

/// A column that is compared with words.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Asked {
    pub column: String,
    pub word: String,
}

pub struct Inside<'t> {
    text: &'t str,
    /// the database that it is written for
    d: Db,
    b: Vec<Bit>,
    pub steps: Vec<Step>,
}

const JOINS: [&str; 16] = ["JOIN", "INNER", "LEFT", "RIGHT", "FULL", "OUTER", "CROSS", "ASOF", "ANY", "ALL", "SEMI", "ANTI", "GLOBAL", "NATURAL", "POSITIONAL", "ARRAY"];
const COMPARE: [&str; 5] = ["=", "==", "<>", "!=", "<=>"];
const ORDERED: [&str; 4] = ["<", ">", "<=", ">="];
const AGGREGATES: [&str; 9] = ["SUM", "COUNT", "SUMIF", "COUNTIF", "UNIQ", "UNIQEXACT", "MAX", "MIN", "AVG"];

/// Does it make one value out of many rows? `max`, `argMaxIf`, `quantileExactOrNull`, `string_agg`
fn aggregate(up: &str) -> bool {
    let mut w = up;
    while let Some(short) = ["IF", "ORNULL", "ORDEFAULT", "DISTINCT", "ARRAY", "STATE", "MERGE"].iter().find_map(|end| w.strip_suffix(end).filter(|w| w.len() > 2 && *w != "GROUP" && *w != "GROUPUNIQ")) {
        w = short;
    }
    const ONES: [&str; 24] = ["SUM", "COUNT", "AVG", "MIN", "MAX", "ANY", "ANYLAST", "ANY_VALUE", "ARBITRARY", "ARGMAX", "ARGMIN", "ARG_MAX", "ARG_MIN", "FIRST", "LAST", "LIST", "MEDIAN", "MODE", "BOOL_OR", "BOOL_AND", "LISTAGG", "SUMMAP", "TOPK", "CORR"];
    ONES.contains(&w) || w.ends_with("_AGG") || ["UNIQ", "QUANTILE", "GROUP", "STDDEV", "VAR_", "VARPOP", "VARSAMP", "APPROX_", "SUMWITH", "SUMKAHAN"].iter().any(|b| w.starts_with(b))
}
/// Between two of them stands one condition.
const BREAKS: [&str; 16] = ["AND", "OR", "WHEN", "THEN", "ELSE", "END", "CASE", "WHERE", "ON", "HAVING", "SELECT", "FROM", "QUALIFY", "BY", "NOT", ","];
/// Words that are no columns.
const NO_COLUMN: [&str; 60] = [
    "AS", "VARCHAR", "TEXT", "STRING", "DATE", "TIMESTAMP", "INTEGER", "INT", "BIGINT", "DOUBLE", "DECIMAL", "BOOLEAN", "NULL", "TRUE", "FALSE", "DISTINCT", "NOT", "AND", "OR", "IS", "IN", "LIKE", "ILIKE", "BETWEEN", "CASE", "WHEN", "THEN", "ELSE", "END",
    "INTERVAL", "OVER", "PARTITION", "BY", "ORDER", "ASC", "DESC", "NULLS", "FIRST", "LAST", "ROWS", "RANGE", "UNBOUNDED", "PRECEDING", "FOLLOWING", "CURRENT", "ROW", "FILTER", "WHERE", "BOTH", "LEADING", "TRAILING", "FROM", "SELECT", "GROUP", "HAVING", "LIMIT",
    "EXISTS", "ALL", "ANY", "USING",
];
/// Conversions that nobody chose.
const KNOWN: [&str; 14] = ["7", "1440", "10", "12", "24", "60", "100", "1000", "3600", "86400", "1000000", "1000000000", "1e6", "1e9"];

pub fn read(text: &str, d: Db) -> Inside<'_> {
    let mut x = Inside { text, d, b: bits(text, d.about().backslash), steps: vec![] };
    let all = 0..x.b.len();
    x.query(all, vec![], false, String::new(), true);
    x
}

impl<'t> Inside<'t> {
    fn up(&self, i: usize) -> &str {
        self.b.get(i).map_or("", |b| b.up.as_str())
    }

    fn is(&self, i: usize, kind: Kind) -> bool {
        self.b.get(i).is_some_and(|b| b.kind == kind)
    }

    fn cut(&self, r: &Range<usize>) -> &'t str {
        if r.is_empty() { "" } else { &self.text[self.b[r.start].at.start..self.b[r.end - 1].at.end] }
    }

    /// On one line, without comments.
    fn said(&self, r: &Range<usize>) -> String {
        let mut s = String::new();
        for i in r.clone() {
            let b = &self.b[i];
            if i > r.start && self.text[self.b[i - 1].at.end..b.at.start].contains(|c: char| c.is_whitespace()) {
                s.push(' ');
            }
            s += &self.text[b.at.clone()];
        }
        if s.chars().count() > 90 { s.chars().take(87).chain("...".chars()).collect() } else { s }
    }

    fn begins_query(&self, i: usize) -> bool {
        matches!(self.up(i), "SELECT" | "WITH" | "FROM") || self.is(i, Kind::Open) && self.b[i].pair != usize::MAX && self.begins_query(i + 1)
    }

    /// The first place in `r` that lies as deep as its beginning and is one of these.
    fn find(&self, r: &Range<usize>, is: impl Fn(usize) -> bool) -> Option<usize> {
        let depth = self.b.get(r.start)?.depth;
        r.clone().find(|i| self.b[*i].depth == depth && is(*i))
    }

    fn query(&mut self, r: Range<usize>, mut with: Vec<Range<usize>>, mut recursive: bool, name: String, alone: bool) {
        if r.is_empty() {
            return;
        }
        let mut i = r.start;
        if self.up(i) == "WITH" {
            let again = self.up(i + 1) == "RECURSIVE";
            recursive |= again;
            i += 1 + usize::from(again);
            while i < r.end {
                let end = self.find(&(i..r.end), |k| self.up(k) == "," || k > i && matches!(self.up(k), "SELECT" | "FROM" | "VALUES") && self.up(k - 1) != "AS").unwrap_or(r.end);
                let open = (i..end).find(|k| self.is(*k, Kind::Open) && self.b[*k].depth == self.b[i].depth && self.begins_query(*k + 1));
                match open.filter(|o| self.b[*o].pair < end) {
                    // `cultures as (select ...)`
                    Some(o) if (i + 1..o).any(|k| self.up(k) == "AS") => {
                        let own = last_part(&self.text[self.b[i].at.clone()]).replace('`', "");
                        self.query(o + 1..self.b[o].pair, with.clone(), recursive, own, alone && !again);
                    }
                    _ => self.nested(i..end, &with, recursive, &name),
                }
                with.push(i..end);
                i = end;
                if self.up(i) != "," {
                    break;
                }
                i += 1;
            }
        }
        // `select ... union all select ...`
        let mut from = i;
        while from < r.end {
            let set = |k: usize| matches!(self.up(k), "UNION" | "INTERSECT") || self.up(k) == "EXCEPT" && (matches!(self.up(k + 1), "SELECT" | "ALL" | "DISTINCT") || self.is(k + 1, Kind::Open) && self.begins_query(k + 2));
            let to = self.find(&(from..r.end), |k| k > from && set(k)).unwrap_or(r.end);
            if self.is(from, Kind::Open) && self.b[from].pair != usize::MAX && self.begins_query(from + 1) {
                self.query(from + 1..self.b[from].pair, with.clone(), recursive, name.clone(), alone);
            } else {
                self.select(from..to, &with, recursive, &name, alone);
            }
            from = to + 1;
            while matches!(self.up(from), "ALL" | "DISTINCT") || self.up(from) == "BY" && self.up(from + 1) == "NAME" {
                from += 1 + usize::from(self.up(from) == "BY");
            }
        }
    }

    /// Queries inside of an expression: they may speak of the rows around them.
    fn nested(&mut self, r: Range<usize>, with: &[Range<usize>], recursive: bool, name: &str) {
        let mut i = r.start;
        while i < r.end {
            if self.is(i, Kind::Open) && self.b[i].pair < r.end && matches!(self.up(i + 1), "SELECT" | "WITH" | "FROM") {
                let end = self.b[i].pair;
                self.query(i + 1..end, with.to_vec(), recursive, name.to_string(), false);
                i = end;
            }
            i += 1;
        }
    }

    fn select(&mut self, r: Range<usize>, with: &[Range<usize>], recursive: bool, name: &str, alone: bool) {
        let clause = |i: usize| match self.up(i) {
            // `is distinct from`
            "FROM" => !(self.up(i.wrapping_sub(1)) == "DISTINCT" && matches!(self.up(i.wrapping_sub(2)), "IS" | "NOT")),
            "GROUP" | "ORDER" => self.up(i + 1) == "BY",
            "WINDOW" => self.up(i + 2) == "AS",
            w => matches!(w, "SELECT" | "WHERE" | "PREWHERE" | "HAVING" | "QUALIFY" | "LIMIT" | "OFFSET" | "SETTINGS" | "FETCH"),
        };
        let depth = self.b[r.start].depth;
        let heads: Vec<usize> = r.clone().filter(|i| self.b[*i].depth == depth && clause(*i)).collect();
        let part = |w: &str| -> Range<usize> {
            let Some(n) = heads.iter().position(|h| self.up(*h) == w) else { return 0..0 };
            let from = heads[n] + 1 + usize::from(matches!(w, "GROUP" | "ORDER"));
            from..heads.get(n + 1).copied().unwrap_or(r.end).max(from)
        };
        let (items, from, group) = (part("SELECT"), part("FROM"), part("GROUP"));
        let filter = if part("WHERE").is_empty() { part("PREWHERE") } else { part("WHERE") };
        let both = !part("PREWHERE").is_empty() && !part("WHERE").is_empty();
        let step = Step {
            name: name.to_string(),
            with: with.to_vec(),
            recursive,
            alone: alone && !both && !from.is_empty(),
            joins: self.joins(&from),
            conditions: self.ands(&filter),
            having: self.ands(&part("HAVING")),
            items,
            from: from.clone(),
            filter,
            group,
            settings: part("SETTINGS"),
        };
        self.steps.push(step);
        // `from (select ...) as x` stands alone as this one does; anywhere else it may speak of the rows around it
        let mut i = r.start;
        while i < r.end {
            if self.is(i, Kind::Open) && self.b[i].pair < r.end && matches!(self.up(i + 1), "SELECT" | "WITH" | "FROM") {
                let end = self.b[i].pair;
                let table = from.contains(&i) && self.b[i].depth == depth && matches!(self.up(i - 1), "FROM" | "JOIN" | ",");
                let own = if table && self.up(end + 1) == "AS" && self.is(end + 2, Kind::Name) { self.text[self.b[end + 2].at.clone()].to_string() } else { name.to_string() };
                self.query(i + 1..end, with.to_vec(), recursive, own, alone && table);
                i = end;
            }
            i += 1;
        }
    }

    /// Does a join begin here, where does its table begin, and which words stand between?
    fn join_at(&self, i: usize) -> Option<(usize, Vec<&str>)> {
        let mut words = vec![];
        for k in i.. {
            let w = self.up(k);
            if !JOINS.contains(&w) || self.is(k + 1, Kind::Open) && w != "JOIN" {
                return None;
            }
            words.push(w);
            if w == "JOIN" {
                return Some((k + 1, words));
            }
        }
        None
    }

    fn joins(&self, from: &Range<usize>) -> Vec<Join> {
        let mut out = vec![];
        let next = |i: usize| self.find(&(i..from.end), |k| self.up(k) == "," || self.join_at(k).is_some()).unwrap_or(from.end);
        let mut at = next(from.start);
        while at < from.end {
            let (start, way) = match self.join_at(at) {
                Some((s, w)) if w.iter().all(|w| matches!(*w, "JOIN" | "INNER" | "GLOBAL" | "ALL")) => (s, Way::Inner),
                Some((s, w)) if w.contains(&"LEFT") && w.iter().all(|w| matches!(*w, "JOIN" | "LEFT" | "OUTER" | "GLOBAL" | "ALL")) => (s, Way::Left),
                Some((s, _)) => (s, Way::Other),
                None => (at + 1, Way::Other),
            };
            if start >= from.end {
                break;
            }
            let end = next(start);
            let on = self.find(&(start..end), |k| matches!(self.up(k), "ON" | "USING")).unwrap_or(end);
            let lateral = self.up(start) == "LATERAL" || self.is(start, Kind::Name) && self.is(start + 1, Kind::Open);
            out.push(Join { way: if lateral || on == end { Way::Other } else { way }, at, alias: self.alias(&(start..on)), table: start..on, on: on..end });
            at = end;
        }
        out
    }

    /// The name of a table in a query, and where the table itself ends.
    fn alias(&self, table: &Range<usize>) -> String {
        let after = if self.is(table.start, Kind::Open) { self.b[table.start].pair.saturating_add(1) } else { table.start + 1 };
        let word = |i: usize| Some(last_part(&self.text[self.b.get(i).filter(|b| table.contains(&i) && b.kind == Kind::Name)?.at.clone()]).replace('`', ""));
        let named = if self.up(after) == "AS" { word(after + 1) } else { word(after).filter(|_| !matches!(self.up(after), "FINAL" | "SAMPLE" | "TABLESAMPLE")) };
        named.or_else(|| word(table.start)).unwrap_or_default()
    }

    /// The table without its alias.
    fn table(&self, j: &Join) -> String {
        let last = if self.is(j.table.start, Kind::Open) { self.b[j.table.start].pair.min(j.table.end - 1) } else { j.table.start };
        let read_last = j.table.clone().any(|i| self.up(i) == "FINAL");
        let table = self.cut(&(j.table.start..last + 1)).to_string();
        match (self.is(j.table.start, Kind::Open), read_last) {
            (true, _) => format!("{table} AS t__"),
            (_, true) => format!("{table} FINAL"),
            _ => table,
        }
    }

    /// `a and b between 1 and 2`: a, b between 1 and 2. With an `or` on the same level it is one condition.
    fn ands(&self, r: &Range<usize>) -> Vec<Range<usize>> {
        if r.is_empty() {
            return vec![];
        }
        let depth = self.b[r.start].depth;
        let (mut out, mut from, mut cases, mut between) = (vec![], r.start, 0, false);
        for i in r.clone().filter(|i| self.b[*i].depth == depth) {
            match self.up(i) {
                "CASE" => cases += 1,
                "END" => cases -= 1,
                "BETWEEN" if cases == 0 => between = true,
                "OR" if cases == 0 => return vec![r.clone()],
                "AND" if cases == 0 && between => between = false,
                "AND" if cases == 0 => {
                    out.push(from..i);
                    from = i + 1;
                }
                _ => (),
            }
        }
        out.push(from..r.end);
        out.retain(|r| !r.is_empty());
        out
    }

    /// `lower(trim(x))`, `x::text`, `(x)`: the expression that ends before `i`.
    fn before(&self, i: usize) -> Range<usize> {
        let mut from = i;
        loop {
            let Some(last) = from.checked_sub(1) else { break };
            from = match self.b[last].kind {
                Kind::Close => {
                    let open = self.b[last].pair;
                    if open == usize::MAX {
                        return i..i;
                    }
                    if open > 0 && self.is(open - 1, Kind::Name) && !BREAKS.contains(&self.up(open - 1)) && self.up(open - 1) != "IN" { open - 1 } else { open }
                }
                Kind::Name | Kind::Number | Kind::Text => last,
                _ => return i..i,
            };
            // `x::text`, `x[1]`
            if from > 0 && self.up(from - 1) == "::" {
                from -= 1;
                continue;
            }
            if self.is(from, Kind::Open) && from > 0 && self.text.as_bytes()[self.b[from].at.start] == b'[' {
                continue;
            }
            break;
        }
        from..i
    }

    fn columns_in(&self, r: &Range<usize>) -> BTreeSet<String> {
        let name = |i: &usize| self.is(*i, Kind::Name) && !self.is(i + 1, Kind::Open) && !NO_COLUMN.contains(&self.up(*i)) && self.up(i.wrapping_sub(1)) != "::";
        r.clone().filter(name).map(|i| self.text[self.b[i].at.clone()].replace('`', "")).collect()
    }

    fn word(&self, i: usize) -> Option<String> {
        let t = &self.text[self.b.get(i).filter(|b| b.kind == Kind::Text)?.at.clone()];
        t.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')).map(|t| t.replace("''", "'"))
    }

    /// Which columns are compared with which words: `x = 'a'`, `lower(x) in ('a', 'b')`, `case x when 'a'`.
    pub fn words(&self) -> BTreeSet<Asked> {
        let mut out = BTreeSet::new();
        let mut add = |of: Range<usize>, words: Vec<String>| {
            let columns = self.columns_in(&of);
            if let (1, Some(column)) = (columns.len(), columns.first()) {
                out.extend(words.into_iter().filter(|w| !w.is_empty()).map(|word| Asked { column: column.clone(), word }));
            }
        };
        for i in 0..self.b.len() {
            if COMPARE.contains(&self.up(i)) {
                if let Some(w) = self.word(i + 1) {
                    add(self.before(i), vec![w]);
                }
            } else if self.up(i) == "IN" && self.is(i + 1, Kind::Open) && self.b[i + 1].pair != usize::MAX {
                let of = if self.up(i.wrapping_sub(1)) == "NOT" { self.before(i - 1) } else { self.before(i) };
                add(of, (i + 2..self.b[i + 1].pair).filter_map(|k| self.word(k)).collect());
            } else if self.up(i) == "CASE" && self.up(i + 1) != "WHEN" {
                let Some(first) = self.find(&(i..self.b.len()), |k| self.up(k) == "WHEN") else { continue };
                let end = self.find(&(first..self.b.len()), |k| self.up(k) == "END").unwrap_or(self.b.len());
                add(i + 1..first, (first..end).filter(|k| self.up(*k) == "WHEN").filter_map(|k| self.word(k + 1)).collect());
            }
        }
        out
    }

    /// Numbers and moments that somebody chose, as they are written. A comment on the line, or on the one above, speaks of them.
    pub fn numbers(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut add = |i: usize, n: String| {
            if !out.contains(&n) && !self.explained(self.b[i].at.start) {
                out.push(n);
            }
        };
        for i in 0..self.b.len() {
            let (last, next) = (self.up(i.wrapping_sub(1)), self.up(i + 1));
            if let Some(t) = self.word(i) {
                // `interval '72 hours'`, `timestamp '2026-01-01'`
                if last == "INTERVAL" {
                    let n: String = t.chars().take_while(|c| !c.is_whitespace()).collect();
                    if !matches!(n.as_str(), "0" | "1") && n.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
                        add(i, n.trim_start_matches('-').to_string());
                    }
                } else if matches!(last, "TIMESTAMP" | "DATE" | "DATETIME" | "TODATE" | "TODATETIME" | "TIMESTAMPTZ") || self.is(i.wrapping_sub(1), Kind::Open) && matches!(self.up(i.wrapping_sub(2)), "TODATE" | "TODATETIME" | "TODATETIME64" | "TODATE32") {
                    let day: String = t.chars().take(10).collect();
                    // the first day and the last one: a word for `always`
                    if !matches!(&day[..], "1970-01-01" | "1900-01-01" | "0001-01-01" | "2099-12-31" | "2999-12-31" | "9999-12-31") {
                        add(i, day);
                    }
                }
                continue;
            }
            if !self.is(i, Kind::Number) {
                continue;
            }
            let n = &self.text[self.b[i].at.clone()];
            let n = if n.contains('.') { n.trim_end_matches('0').trim_end_matches('.') } else { n };
            if n.is_empty() || n.parse::<f64>().is_ok_and(|n| n == 0.0 || n == 1.0) {
                continue;
            }
            let compared = |w: &str| COMPARE.contains(&w) || ORDERED.contains(&w);
            let sign = |w: &str| matches!(w, "+" | "-");
            let scale = |w: &str| matches!(w, "*" | "/" | "%");
            // `in (1, 2)`, but not `round(x, 2)`
            let listed = || {
                let open = (0..i).rev().find(|k| self.is(*k, Kind::Open) && self.b[*k].pair > i);
                open.is_some_and(|o| self.up(o.wrapping_sub(1)) == "IN")
            };
            let between = || last == "BETWEEN" || last == "AND" && (i.saturating_sub(6)..i).any(|k| self.up(k) == "BETWEEN");
            if (scale(last) || scale(next)) && KNOWN.contains(&n) {
                continue;
            }
            if compared(last) || compared(next) || last == "INTERVAL" || matches!(last, "THEN" | "ELSE") || between() || sign(last) && !self.is(i.wrapping_sub(2), Kind::Open) || sign(next) || scale(last) || scale(next) || listed() {
                add(i, n.to_string());
            }
        }
        out
    }

    /// `coalesce(a, b)`: something stands where `a` is missing. Its first argument, and the whole.
    pub fn fallbacks(&self) -> Vec<(String, String)> {
        let mut out = vec![];
        // the same words twice, in SELECT and in GROUP BY: it is enough to speak of them once
        let told: BTreeSet<String> = self.replaced().iter().filter(|(all, _)| self.explained(self.b[all.start].at.start)).map(|(all, _)| self.said(all)).collect();
        for (all, args) in self.replaced() {
            if told.contains(&self.said(&all)) {
                continue;
            }
            // `coalesce(sum(x), 0)`: a sum over nothing
            if self.is(args[0].start + 1, Kind::Open) && AGGREGATES.contains(&self.up(args[0].start)) || self.explained(self.b[all.start].at.start) {
                continue;
            }
            // inside of a condition it only says how something missing is compared
            let last = args.last().expect("two");
            let constant = last.clone().all(|k| matches!(self.b[k].kind, Kind::Number | Kind::Text) || matches!(self.up(k), "-" | "NULL" | "FALSE" | "TRUE"));
            let nothing = constant && (self.word(last.start).is_some_and(|w| w.is_empty()) || matches!(self.up(last.start), "NULL" | "FALSE" | "TRUE"));
            let compared = COMPARE.contains(&self.up(all.end)) || ORDERED.contains(&self.up(all.end)) || matches!(self.up(all.end), "IN" | "NOT" | "LIKE" | "ILIKE") || self.wrapped(all.start);
            if nothing || compared && args.len() == 2 && constant {
                continue;
            }
            let columns = self.columns_in(&args[0]);
            if let Some(c) = columns.first() {
                let one = (last_part(c), self.said(&all));
                if !out.contains(&one) {
                    out.push(one);
                }
            }
        }
        out
    }

    /// `upper(coalesce(x, ''))` in front of a comparison
    fn wrapped(&self, mut i: usize) -> bool {
        while i >= 2 && self.is(i - 1, Kind::Open) && self.is(i - 2, Kind::Name) {
            let end = self.b[i - 1].pair;
            if end == usize::MAX {
                return false;
            }
            if COMPARE.contains(&self.up(end + 1)) || matches!(self.up(end + 1), "IN" | "NOT" | "LIKE" | "ILIKE") {
                return true;
            }
            i -= 2;
        }
        false
    }

    /// `coalesce(a, b)`, `ifNull(a, b)`: the whole, and its arguments.
    fn replaced(&self) -> Vec<(Range<usize>, Vec<Range<usize>>)> {
        let calls = (0..self.b.len()).filter(|i| matches!(self.up(*i), "COALESCE" | "IFNULL" | "NVL") && self.is(i + 1, Kind::Open) && self.b[i + 1].pair != usize::MAX);
        calls.map(|i| (i..self.b[i + 1].pair + 1, self.list(i + 2..self.b[i + 1].pair))).filter(|c| c.1.len() > 1).collect()
    }

    /// `case when a then ... when b then ... end`: its value, if it has one, its conditions, and where it ends.
    fn case(&self, i: usize) -> Option<(Range<usize>, Vec<Range<usize>>, usize)> {
        let depth = self.b[i].depth;
        let (mut inner, mut open, mut value, mut conditions) = (0, None, i + 1..i + 1, vec![]);
        for k in (i + 1..self.b.len()).filter(|k| self.b[*k].depth == depth) {
            match self.up(k) {
                "CASE" => inner += 1,
                "END" if inner == 0 => return Some((value, conditions, k + 1)),
                "END" => inner -= 1,
                "WHEN" if inner == 0 => {
                    if conditions.is_empty() {
                        value = i + 1..k;
                    }
                    open = Some(k + 1);
                }
                "THEN" if inner == 0 => conditions.extend(open.take().map(|o| o..k)),
                _ => (),
            }
        }
        None
    }

    /// Conditions that decide which value a row gets, or whether it is counted: of `case`, `if`, `multiIf`, `countIf`, `filter (where ...)`.
    /// The words in front of them, the value that they are about, and the conditions in their order.
    fn branches(&self, r: &Range<usize>) -> Vec<(usize, &'static str, Range<usize>, Vec<Range<usize>>)> {
        let mut out = vec![];
        for i in r.clone() {
            let call = self.is(i, Kind::Name) && self.is(i + 1, Kind::Open) && self.b[i + 1].pair != usize::MAX;
            let args = || self.list(i + 2..self.b[i + 1].pair);
            match self.up(i) {
                "CASE" => out.extend(self.case(i).map(|(value, all, _)| (i, "when ", value, all))),
                "IF" | "IFF" if call => out.extend(args().into_iter().next().map(|c| (i, "if ", 0..0, vec![c]))),
                "MULTIIF" if call => out.push((i, "if ", 0..0, args().chunks(2).filter(|c| c.len() == 2).map(|c| c[0].clone()).collect())),
                "FILTER" if self.is(i + 1, Kind::Open) && self.up(i + 2) == "WHERE" => out.push((i, "where ", 0..0, vec![i + 3..self.b[i + 1].pair])),
                w if call && w.len() > 3 && w.ends_with("IF") && aggregate(w) => out.extend(args().pop().map(|c| (i, "where ", 0..0, vec![c]))),
                _ => (),
            }
        }
        out.retain(|b| !b.3.is_empty() && b.3.iter().all(|c| !c.is_empty()));
        out
    }

    /// `least(40, x)`, `greatest(x, 125)`: is it the smaller one, the number, and the other ones.
    fn limits(&self, r: &Range<usize>) -> Vec<(Range<usize>, bool, Range<usize>, Vec<Range<usize>>)> {
        let mut out = vec![];
        for i in r.clone().filter(|i| matches!(self.up(*i), "LEAST" | "GREATEST") && self.is(i + 1, Kind::Open) && self.b[i + 1].pair != usize::MAX) {
            let args = self.list(i + 2..self.b[i + 1].pair);
            let number = |a: &Range<usize>| a.len() == 1 && self.is(a.start, Kind::Number);
            let (n, rest): (Vec<_>, Vec<_>) = args.into_iter().partition(number);
            if let [n] = &n[..]
                && !rest.is_empty()
                && self.cut(n).parse::<f64>().is_ok_and(|n| n > 1.0)
            {
                out.push((i..self.b[i + 1].pair + 1, self.up(i) == "LEAST", n.clone(), rest));
            }
        }
        out
    }

    /// The columns that a definition of the text gives, or a table that somebody has described.
    fn gives(&self, table: &str, described: &dyn Fn(&str) -> Vec<String>, deep: usize) -> Vec<String> {
        let Some(s) = self.steps.iter().find(|s| !s.name.is_empty() && s.name.eq_ignore_ascii_case(table)).filter(|_| deep < 20) else { return described(table) };
        let tables = std::iter::once(s.from.start..s.joins.first().map_or(s.from.end, |j| j.at)).chain(s.joins.iter().map(|j| j.table.clone())).filter(|t| !t.is_empty());
        let tables: Vec<(String, String)> = tables.map(|t| (self.alias(&t), if self.is(t.start, Kind::Name) { self.text[self.b[t.start].at.clone()].replace('`', "") } else { self.alias(&t) })).collect();
        let mut out = vec![];
        for mut r in self.list(s.items.clone()) {
            while matches!(self.up(r.start), "DISTINCT" | "ALL") && r.len() > 1 {
                r.start += 1;
            }
            let star = r.start + if self.up(r.start + 1) == "." { 2 } else { 0 };
            if self.up(star) == "*" && star < r.end {
                let of = (star > r.start).then(|| self.text[self.b[r.start].at.clone()].to_string());
                for (_, t) in tables.iter().filter(|(a, _)| of.as_ref().is_none_or(|o| o.eq_ignore_ascii_case(a))) {
                    out.extend(self.gives(t, described, deep + 1));
                }
            } else if let Some(name) = self.item(&r).1 {
                out.push(name);
            } else if r.len() == 1 && self.is(r.start, Kind::Name) {
                out.push(last_part(&self.text[self.b[r.start].at.clone()]).replace('`', ""));
            }
        }
        out
    }

    /// Things that were there on the way, in a definition of the text or in a table that it reads, and that do not come out at the end:
    /// a row for each place where more of them are than at any later one. `at__`, `n__` things, `m__` gone, `one__` of those.
    /// `tables`: their names, what to read of them (nothing, if a row of them is another thing), and their columns.
    pub fn gone(&self, key: &[String], tables: &[(String, String, Vec<String>)]) -> Option<String> {
        let last = self.steps.iter().rev().find(|s| s.name.is_empty() && self.b.get(s.items.start).is_some_and(|b| b.depth == 0))?;
        let described = |t: &str| tables.iter().find(|d| d.0.replace('"', "").eq_ignore_ascii_case(&t.replace('"', ""))).map(|d| d.2.clone()).unwrap_or_default();
        let has = |columns: Vec<String>| key.iter().all(|k| columns.iter().any(|c| c.eq_ignore_ascii_case(k)));
        let defined = last.with.iter().filter_map(|w| {
            let head = if self.is(w.start + 1, Kind::Open) { return None } else { w.start + 1 };
            (self.up(head) == "AS" && (self.is(head + 1, Kind::Open) || matches!(self.up(head + 1), "MATERIALIZED" | "NOT"))).then(|| self.text[self.b[w.start].at.clone()].to_string())
        });
        let mut places: Vec<(String, String)> = tables.iter().filter(|t| !t.1.is_empty() && has(t.2.clone())).map(|t| (t.0.clone(), t.1.clone())).collect();
        places.extend(defined.filter(|d| has(self.gives(&d.replace('`', ""), &described, 0))).map(|d| (d.clone(), d)));
        if places.is_empty() || key.is_empty() {
            return None;
        }
        let text = |k: &String| self.d.as_text(&crate::sql::q(k));
        let thing = if key.len() == 1 { text(&key[0]) } else { format!("concat({})", key.iter().map(text).collect::<Vec<_>>().join(", ', ', ")) };
        let there = key.iter().map(|k| format!("{} IS NOT NULL", crate::sql::q(k))).collect::<Vec<_>>().join(" AND ");
        let one = |no: usize, name: &str, from: &str, end: u8| format!("SELECT DISTINCT {no} AS no__, '{}' AS at__, {thing} AS w__, {end} AS end__ FROM {from} WHERE {there}", name.replace(['`', '"', '\''], ""));
        let mut all: Vec<String> = places.iter().enumerate().map(|(i, (name, from))| one(i + 1, name, from, 0)).collect();
        all.push(one(0, "", &format!("({}\n) AS all__", self.text), 1));
        let settings = if last.settings.is_empty() { String::new() } else { format!(" SETTINGS {}", self.cut(&last.settings)) };
        Some(format!(
            "{}SELECT at__, n__, m__, one__ FROM (SELECT no__, at__, n__, m__, one__, max(m__) OVER (ORDER BY no__ DESC ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) AS later__ \
             FROM (SELECT no__, at__, count(*) AS n__, sum(CASE WHEN there__ = 0 THEN 1 ELSE 0 END) AS m__, min(CASE WHEN there__ = 0 THEN w__ END) AS one__ \
             FROM (SELECT no__, at__, w__, max(end__) OVER (PARTITION BY w__) AS there__ FROM ({}) AS u__) AS t__ WHERE no__ > 0 GROUP BY no__, at__) AS c__) AS d__ \
             WHERE m__ > 0 AND m__ < n__ AND m__ > coalesce(later__, 0) ORDER BY no__{settings}",
            self.with(last),
            all.join(" UNION ALL ")
        ))
    }

    /// The parts between commas.
    fn list(&self, r: Range<usize>) -> Vec<Range<usize>> {
        let mut out = vec![];
        let mut from = r.start;
        while from < r.end {
            let to = self.find(&(from..r.end), |k| self.up(k) == ",").unwrap_or(r.end);
            if from < to {
                out.push(from..to);
            }
            from = to + 1;
        }
        out
    }

    /// Does a comment of at least three words stand on this line, or on the one above?
    fn explained(&self, at: usize) -> bool {
        let start = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let line = self.text[start..].lines().next().unwrap_or_default();
        let above = self.text[..start].trim_end_matches('\n').lines().last().unwrap_or_default().trim_start();
        let says = |l: &str| l.split_once("--").is_some_and(|(_, c)| c.split_whitespace().count() >= 3);
        says(line) || above.starts_with("--") && says(above)
    }

    /// What every name of the text stands for: `p` of `raw.purchase as p`.
    pub fn aliases(&self) -> BTreeMap<String, BTreeSet<String>> {
        let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for s in &self.steps {
            let first = s.from.start..s.joins.first().map_or(s.from.end, |j| j.at);
            for t in std::iter::once(first).chain(s.joins.iter().map(|j| j.table.clone())).filter(|t| !t.is_empty()) {
                let name = match self.is(t.start, Kind::Name) {
                    // `unnest(...) as x`: columns of no table
                    true if self.is(t.start + 1, Kind::Open) || self.up(t.start) == "LATERAL" => "()".to_string(),
                    true => self.text[self.b[t.start].at.clone()].replace('`', ""),
                    false => String::new(),
                };
                out.entry(self.alias(&t).to_lowercase()).or_default().insert(name.clone());
                out.entry(name.to_lowercase()).or_default().insert(name);
            }
        }
        out
    }

    /// Every column that the text calls by the name of its table: `p.drug_type`.
    pub fn qualified(&self) -> BTreeSet<String> {
        self.columns_in(&(0..self.b.len())).into_iter().filter(|n| name_parts(n).len() > 1).collect()
    }

    /// The conditions, joins and orders, in the words of the text: for somebody who does not read all of it.
    pub fn told(&self) -> Vec<String> {
        let mut out = vec![];
        for s in &self.steps {
            let at = if s.name.is_empty() { String::new() } else { format!("{}: ", s.name) };
            out.extend(s.conditions.iter().map(|c| format!("{at}where {}", self.said(c))));
            out.extend(s.joins.iter().filter(|j| j.way == Way::Inner).map(|j| format!("{at}only rows with a partner in `{}`", j.alias)));
            out.extend(s.having.iter().map(|c| format!("{at}having {}", self.said(c))));
        }
        out
    }

    /// `a + 1 as b`, or `a + 1 b`: the value, and its name.
    fn item(&self, r: &Range<usize>) -> (Range<usize>, Option<String>) {
        let last = r.end - 1;
        if r.len() < 2 || !self.is(last, Kind::Name) || matches!(self.up(last), "END" | "NULL" | "TRUE" | "FALSE") {
            return (r.clone(), None);
        }
        let name = || Some(last_part(&self.text[self.b[last].at.clone()]).replace('`', ""));
        match self.up(last - 1) {
            "AS" => (r.start..last - 1, name()),
            "END" => (r.start..last, name()),
            w if matches!(self.b[last - 1].kind, Kind::Close | Kind::Number | Kind::Text) || self.is(last - 1, Kind::Name) && !BREAKS.contains(&w) && !NO_COLUMN.contains(&w) => (r.start..last, name()),
            _ => (r.clone(), None),
        }
    }

    /// `a + 1 as b`, and the ones that `b` is made of: a condition may call them by their names. In front of the values of a question.
    fn named(&self, s: &Step, places: &[Range<usize>], groups: bool) -> String {
        // no condition on a row can speak of a sum of many
        let of_many = |r: &Range<usize>| r.clone().any(|k| self.up(k) == "OVER" || aggregate(self.up(k)) && self.is(k + 1, Kind::Open));
        let items: Vec<(String, Range<usize>)> = self.list(s.items.clone()).into_iter().filter(|r| groups || !of_many(r)).filter_map(|r| self.item(&r).1.map(|name| (name, r))).collect();
        let speaks = |r: &Range<usize>, name: &str| self.columns_in(r).iter().any(|c| name_parts(c).len() == 1 && if self.d.about().exact_names { last_part(c) == name } else { last_part(c).eq_ignore_ascii_case(name) });
        let mut wanted = vec![false; items.len()];
        loop {
            let more: Vec<usize> = (0..items.len()).filter(|i| !wanted[*i] && (places.iter().any(|p| speaks(p, &items[*i].0)) || items.iter().enumerate().any(|(k, (_, r))| wanted[k] && k != *i && speaks(&self.item(r).0, &items[*i].0)))).collect();
            if more.is_empty() {
                break;
            }
            more.iter().for_each(|i| wanted[*i] = true);
        }
        items.iter().zip(wanted).filter(|(_, w)| *w).map(|((_, r), _)| format!("{}, ", self.cut(r))).collect()
    }

    /// What is defined in front of a step. A name that is defined twice means the nearer one.
    fn with(&self, s: &Step) -> String {
        // `cultures as (select ...)`, `cultures (a, b) as (select ...)`, and on ClickHouse also `max(day) as last_day`
        let name = |w: &Range<usize>| {
            let head = if self.is(w.start + 1, Kind::Open) { self.b[w.start + 1].pair.saturating_add(1) } else { w.start + 1 };
            let table = self.up(head) == "AS" && (self.is(head + 1, Kind::Open) || matches!(self.up(head + 1), "MATERIALIZED" | "NOT"));
            self.cut(&if table { w.start..w.start + 1 } else { w.end - 1..w.end })
        };
        let all: Vec<&str> = s.with.iter().enumerate().filter(|(i, w)| !s.with[i + 1..].iter().any(|v| name(v) == name(w))).map(|(_, w)| self.cut(w)).collect();
        if all.is_empty() { String::new() } else { format!("WITH {}{} ", if s.recursive { "RECURSIVE " } else { "" }, all.join(", ")) }
    }

    /// Questions about the rows: each gives rows with the numbers of `Look`, and needs nothing but the tables that the text reads.
    /// `bounds`: conditions that the run itself has put into the text. `written`: the text as its author wrote it.
    pub fn looks(&self, bounds: &[&str], written: &str) -> Vec<Look> {
        let mut out = vec![];
        let whole = self.steps.iter().rev().map(|s| &s.settings).find(|r| !r.is_empty() && self.b[r.start].depth == 0);
        for s in self.steps.iter().filter(|s| s.alone) {
            let with = self.with(s);
            let settings = if s.settings.is_empty() { whole } else { Some(&s.settings) }.map(|r| format!(" SETTINGS {}", self.cut(r))).unwrap_or_default();
            let from = self.cut(&s.from);
            let filter = if s.filter.is_empty() { String::new() } else { format!(" WHERE {}", self.cut(&s.filter)) };
            let at = if s.name.is_empty() { String::new() } else { format!(", `{}`", s.name) };
            let mut look = |sql: String, safe: bool, words: Words| out.push(Look { sql: format!("{with}{sql}{settings}"), safe, at: at.clone(), words });
            let count = |c: &str| format!("sum(CASE WHEN {c} THEN 1 ELSE 0 END)");
            let asks = |r: &Range<usize>| r.clone().any(|k| self.up(k) == "SELECT" && self.up(k.wrapping_sub(2)) != "IN");
            // `x is not null` says itself what it leaves out, and a condition that this run has put there is none of the author's
            let guards = |r: &Range<usize>| r.len() > 3 && self.up(r.end - 1) == "NULL" && self.up(r.end - 2) == "NOT" && self.up(r.end - 3) == "IS";
            let own_words = |r: &Range<usize>| !bounds.iter().any(|b| b.contains(self.cut(r)));
            let conditions: Vec<&Range<usize>> = s.conditions.iter().filter(|c| !asks(c) && own_words(c)).collect();
            if !conditions.is_empty() {
                let plain = !conditions.iter().any(|c| (*c).clone().any(|k| self.up(k) == "SELECT"));
                let each = (0..conditions.len()).map(|i| format!("{} AS m{i}__, {} AS k{i}__", count(&format!("c{i}__ THEN 0 WHEN true")), count(&format!("c{i}__ IS NULL")))).collect::<Vec<_>>().join(", ");
                let values = conditions.iter().enumerate().map(|(i, c)| format!("({}\n) AS c{i}__", self.cut(c))).collect::<Vec<_>>().join(", ");
                let named = self.named(s, &conditions.iter().map(|c| (*c).clone()).collect::<Vec<_>>(), false);
                look(format!("SELECT count(*) AS n__, {each} FROM (SELECT {named}{values} FROM {from}) AS c__"), plain, Words::Filters(conditions.iter().map(|c| (self.said(c), guards(c))).collect()));
            }
            for j in s.joins.iter().filter(|j| j.way != Way::Other) {
                let on = self.cut(&j.on);
                let table = format!("(SELECT *, 1 AS there__ FROM {}) AS {}", self.table(j), crate::sql::q(&j.alias));
                let before = self.cut(&(s.from.start..j.at));
                // how many rows of what was there before find nobody, and how many rows are there afterwards
                let equal = !j.on.clone().any(|k| ORDERED.contains(&self.up(k)) || matches!(self.up(k), "OR" | "BETWEEN" | "SELECT" | "NOT"));
                let sums = self.sums_of(s, j);
                let named = self.named(s, &s.joins.iter().filter(|k| k.at <= j.at).map(|k| k.on.clone()).collect::<Vec<_>>(), false);
                look(
                    format!("SELECT (SELECT count(*) FROM (SELECT {named}1 AS one__ FROM {before}) AS b__) AS n__, count(CASE WHEN there__ = 0 THEN 1 END) AS m__, count(CASE WHEN there__ = 1 THEN 1 END) AS k__ FROM (SELECT {named}coalesce(there__, 0) AS there__ FROM {before} LEFT JOIN {table} {on}) AS j__"),
                    equal,
                    Words::Join { alias: j.alias.clone(), left: j.way == Way::Left, sums },
                );
            }
            let inside = |r: &Range<usize>| s.items.contains(&r.start) || s.filter.contains(&r.start);
            let plain = |r: &Range<usize>| !r.clone().any(|k| matches!(self.up(k), "OVER" | "SELECT") || aggregate(self.up(k)) && self.is(k + 1, Kind::Open));
            // the same SELECT, not one that stands inside of it
            let depth = self.b.get(s.items.start).map_or(0, |b| b.depth);
            let own = |i: usize| !self.steps.iter().any(|o| o.items != s.items && o.items.start > s.items.start && (o.items.contains(&i) || o.filter.contains(&i)) && self.b[o.items.start].depth > depth);
            for (all, args) in self.replaced().into_iter().filter(|(all, _)| inside(all) && own(all.start)) {
                if args[..2].iter().all(|a| plain(a) && !self.columns_in(a).is_empty()) {
                    let (a, b) = (self.cut(&args[0]), self.cut(&args[1]));
                    let named = self.named(s, &[args[0].clone(), args[1].clone(), s.filter.clone()], false);
                    // turned around they only differ where both are there, and both are of the same type
                    look(format!("SELECT count(*) AS n__, {} AS m__, 0 AS k__ FROM (SELECT {named}coalesce({a}, {b}) AS a__, coalesce({b}, {a}) AS b__ FROM {from}{filter}) AS f__", count("a__ <> b__")), true, Words::Fallback { all: self.said(&all), first: self.said(&args[0]) });
                }
            }
            // conditions that decide which value a row gets: one that no row meets was meant otherwise
            let branches: Vec<_> = self.branches(&s.items).into_iter().filter(|(i, _, value, all)| own(*i) && plain(value) && all.iter().all(plain)).take(24).collect();
            if !branches.is_empty() {
                let speaks: Vec<Range<usize>> = branches.iter().flat_map(|b| b.3.iter().chain(std::iter::once(&b.2))).filter(|r| !r.is_empty()).chain(std::iter::once(&s.filter)).cloned().collect();
                let named = self.named(s, &speaks, false);
                let (mut columns, mut each, mut said) = (vec![], vec![], vec![]);
                for (i, (_, word, value, all)) in branches.iter().enumerate() {
                    let whens = all.iter().enumerate().map(|(k, c)| format!("WHEN {}\n THEN {}", self.cut(c), k + 1)).collect::<Vec<_>>().join(" ");
                    columns.push(format!("CASE {} {whens} ELSE 0 END AS b{i}__", self.cut(value)));
                    for (k, c) in all.iter().enumerate().filter(|(_, c)| written.contains(self.cut(c))) {
                        let words = if value.is_empty() { format!("{word}{}", self.said(c)) } else { format!("case {} when {}", self.said(value), self.said(c)) };
                        if !said.iter().any(|(w, _)| *w == words) {
                            each.push(format!("{} AS m{}__", count(&format!("b{i}__ = {}", k + 1)), said.len()));
                            said.push((words, all.len() == 1));
                        }
                    }
                }
                if !said.is_empty() {
                    look(format!("SELECT count(*) AS n__, {} FROM (SELECT {named}{} FROM {from}{filter}) AS d__", each.join(", "), columns.join(", ")), true, Words::Branches(said));
                }
            }
            for (all, least, n, rest) in self.limits(&s.items).into_iter().filter(|(all, _, _, rest)| own(all.start) && rest.iter().all(plain)) {
                let (one, call) = if least { ("max", "least") } else { ("min", "greatest") };
                let value = if rest.len() == 1 { format!("({})", self.cut(&rest[0])) } else { format!("{call}({})", rest.iter().map(|r| self.cut(r)).collect::<Vec<_>>().join(", ")) };
                let named = self.named(s, &rest.iter().chain(std::iter::once(&s.filter)).cloned().collect::<Vec<_>>(), false);
                // when nothing comes near it, it may be a limit for another unit
                let near = if least { format!("v__ * 3 >= {}", self.cut(&n)) } else { format!("v__ <= 3 * {}", self.cut(&n)) };
                look(format!("SELECT count(v__) AS n__, max(CASE WHEN {near} THEN 1 ELSE 0 END) AS m__, {one}(v__) AS end__ FROM (SELECT {named}{value} AS v__ FROM {from}{filter}) AS l__ HAVING count(v__) > 0"), true, Words::Limit { all: self.said(&all), least });
            }
            if s.group.is_empty() {
                let overs = s.items.clone().filter(|i| self.up(*i) == "OVER" && self.is(i + 1, Kind::Open) && self.b[i + 1].pair != usize::MAX && own(*i));
                for i in overs {
                    let of = self.before(i);
                    if !matches!(self.up(of.start), "ROW_NUMBER" | "FIRST_VALUE" | "LAST_VALUE" | "LAG" | "LEAD" | "LAGINFRAME" | "LEADINFRAME") {
                        continue;
                    }
                    let w = i + 2..self.b[i + 1].pair;
                    let Some(order) = self.find(&w, |k| self.up(k) == "ORDER") else { continue };
                    let split = if self.up(w.start) == "PARTITION" { self.list(w.start + 2..order) } else { vec![] };
                    let end = self.find(&(order..w.end), |k| matches!(self.up(k), "ROWS" | "RANGE" | "GROUPS")).unwrap_or(w.end);
                    let by = self.list(order + 2..end).into_iter().map(|r| {
                        let stop = self.find(&r, |k| matches!(self.up(k), "ASC" | "DESC" | "NULLS" | "COLLATE")).unwrap_or(r.end);
                        r.start..stop
                    });
                    let places: Vec<Range<usize>> = split.iter().cloned().chain(by).filter(|r| !r.is_empty()).collect();
                    let place: Vec<&str> = places.iter().map(|r| self.cut(r)).collect();
                    // two rows at one place are only a question where they say something different
                    let shown: Vec<Range<usize>> = self.list(s.items.clone()).iter().filter(|r| plain(r)).map(|r| self.item(r).0).collect();
                    let said: Vec<&str> = shown.iter().map(|r| self.cut(r)).collect();
                    if said.is_empty() || said.iter().any(|x| x.ends_with('*')) || place.iter().any(|p| p.parse::<u32>().is_ok()) {
                        continue;
                    }
                    let named = self.named(s, &places.iter().chain(&shown).chain(std::iter::once(&s.filter)).cloned().collect::<Vec<_>>(), false);
                    let at = |f: &dyn Fn(usize) -> String| (0..place.len()).map(f).collect::<Vec<_>>().join(", ");
                    look(
                        format!(
                            "SELECT coalesce(sum(at_one__), 0) AS n__, coalesce(sum(CASE WHEN sorts__ > 1 THEN at_one__ ELSE 0 END), 0) AS m__, 0 AS k__ FROM (SELECT count(*) AS at_one__, count(DISTINCT row__) AS sorts__ FROM (SELECT {named}{}, {} AS row__ FROM {from}{filter}) AS p__ GROUP BY {}) AS o__",
                            at(&|i| format!("{} AS p{i}__", place[i])),
                            self.d.row(&said.join(", ")),
                            at(&|i| format!("p{i}__"))
                        ),
                        true,
                        Words::Order(self.said(&(of.start..self.b[i + 1].pair + 1))),
                    );
                }
            } else {
                for c in s.having.iter().filter(|c| !asks(c)) {
                    let cond = self.cut(c);
                    let named = self.named(s, &[c.clone(), s.filter.clone(), s.group.clone()], true);
                    look(format!("SELECT count(*) AS n__, {} AS m__, 0 AS k__ FROM (SELECT {named}({cond}\n) AS in__ FROM {from}{filter} GROUP BY {}) AS h__", count("in__ THEN 0 WHEN true"), self.cut(&s.group)), false, Words::Having(self.said(c)));
                }
            }
        }
        out
    }

    /// `sum(o.total)`, where the rows of `o` were there before this join.
    fn sums_of(&self, s: &Step, j: &Join) -> Vec<String> {
        let mut before = vec![self.alias(&(s.from.start..s.joins.first().map_or(s.from.end, |j| j.at)))];
        before.extend(s.joins.iter().take_while(|k| k.at < j.at).map(|k| k.alias.clone()));
        let calls = s.items.clone().filter(|i| matches!(self.up(*i), "SUM" | "AVG" | "SUMIF" | "AVGIF") && self.is(i + 1, Kind::Open) && self.b[i + 1].pair != usize::MAX);
        calls
            .filter(|i| {
                let columns = self.columns_in(&(i + 2..self.b[i + 1].pair));
                !columns.is_empty() && columns.iter().all(|c| name_parts(c).first().is_some_and(|t| name_parts(c).len() > 1 && before.iter().any(|b| b.eq_ignore_ascii_case(t))))
            })
            .map(|i| self.said(&(i..self.b[i + 1].pair + 1)))
            .collect()
    }
}

/// So many questions about one text: each of them reads what the text reads.
pub const MANY: usize = 100;

pub enum Words {
    /// `m0__`, `k0__` of the first condition ...; does it only say that something has to be there?
    Filters(Vec<(String, bool)>),
    Join { alias: String, left: bool, sums: Vec<String> },
    Fallback { all: String, first: String },
    Order(String),
    Having(String),
    /// `m0__` rows of the first condition ...; does it stand alone?
    Branches(Vec<(String, bool)>),
    /// `m__`: does anything come near the limit? `end__`: the last one
    Limit { all: String, least: bool },
}

/// `n__` rows, `m__` of them ..., `k__` of those ...
pub struct Look {
    pub sql: String,
    /// made of nothing that an engine could refuse in this place
    pub safe: bool,
    /// `, `cultures``
    pub at: String,
    pub words: Words,
}
