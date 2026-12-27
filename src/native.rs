//! The engine's own words inside a program: `click.quantile(0.9)(amount)`, `click"""..."""`, `from sql """..."""`.
//! Nobody here reads what they mean. What is looked at is only what a refresh has to know: do they take many rows, do they
//! look at other rows than their own, can they say something else tomorrow.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use crate::db::{ALL, About, backslash, named};

type Lists = BTreeMap<(&'static str, &'static str), BTreeSet<&'static str>>;

/// What the engines say about their own functions.
fn lists() -> &'static Lists {
    static LISTS: OnceLock<Lists> = OnceLock::new();
    LISTS.get_or_init(|| {
        let of = |a: &'static About| a.functions.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(':')).map(|(what, names)| ((a.word, what), names.split_whitespace().collect()));
        ALL.iter().flat_map(|d| of(d.about())).collect()
    })
}

/// Is it a function that takes `many` rows, a `window`, one that is `moody`, one that looks at the `rows` around it?
fn says(engine: &str, what: &str, name: &str) -> bool {
    let all: &BTreeMap<(&str, &str), BTreeSet<&str>> = lists();
    // a name that is not case sensitive is in the list in small letters
    all.get(&(engine, what)).is_some_and(|l| l.contains(name) || l.contains(name.to_lowercase().as_str()))
}

/// `uniqExactIfMerge` is `uniqExact`: ClickHouse puts words behind the names of its aggregates.
fn stem<'n>(engine: &str, name: &'n str) -> &'n str {
    let endings = named(engine).map_or(&[][..], |d| d.about().endings);
    let mut n = name;
    while !says(engine, "many", n) {
        match endings.iter().find_map(|b| n.strip_suffix(b)).filter(|m| !m.is_empty()) {
            Some(m) => n = m,
            None => return name,
        }
    }
    n
}

/// Without parameters: `quantile(0.9)` is `quantile`.
fn bare(name: &str) -> &str {
    name.split('(').next().unwrap_or(name)
}

/// `click.sumMapFiltered(click.array(1, 2))`: between the parentheses the engine reads, and it knows its functions without `click.`
pub fn with_parameters(name: &str, own: &str) -> String {
    let word = name.split('.').next().unwrap_or_default();
    let engine = format!("{word}.");
    let mut out = own.to_string();
    for n in names(own, backslash(word)).iter().rev().filter(|n| !n.quoted && n.name.starts_with(&engine)) {
        out.replace_range(n.from..n.from + engine.len(), "");
    }
    name.to_string() + &out
}

pub fn many(engine: &str, name: &str) -> bool {
    says(engine, "many", stem(engine, bare(name)))
}

/// Does it add up what it is given, like `sum`?
pub fn sums(engine: &str, name: &str) -> bool {
    let n = stem(engine, bare(name)).to_lowercase();
    many(engine, name) && (n.starts_with("sum") || n == "fsum" || n == "kahan_sum")
}

/// It can say something else tomorrow without any new row.
pub fn moody(engine: &str, name: &str) -> bool {
    says(engine, "moody", bare(name))
}

/// It reads an object by its name: `dictGet('house.rates', ...)`.
pub fn of_object(name: &str) -> bool {
    let n = name.to_lowercase();
    ["dictget", "dicthas", "dictisin", "joinget"].iter().any(|w| n.starts_with(w))
}

/// The same of a whole text: the first word in it that can. `known`: objects of which somebody said what changes them.
pub fn moody_in(engine: &str, text: &str, known: &[String]) -> Option<String> {
    // `sql`: whichever it will be
    let engines: Vec<&str> = if engine == "sql" { ALL.iter().map(|d| d.about().word).collect() } else { vec![engine] };
    let word = |n: &Name| matches!(n.name.to_lowercase().as_str(), "current_date" | "current_timestamp" | "current_time" | "localtime" | "localtimestamp");
    let asks_known = |n: &Name| {
        let first = text[n.to..].trim_start().trim_start_matches('(').trim_start();
        of_object(&n.name) && known.iter().any(|k| first.starts_with(&format!("'{k}'")) || first.starts_with(&format!("{k},")))
    };
    names(text, backslash(engine)).into_iter().filter(|n| !n.quoted).find(|n| word(n) || text[n.to..].trim_start().starts_with('(') && engines.iter().any(|e| moody(e, &n.name)) && !asks_known(n)).map(|n| n.name)
}

/// It gives every row a value and looks at others to do it: `lagInFrame`.
pub fn window(engine: &str, name: &str) -> bool {
    says(engine, "window", bare(name))
}

/// Why this cannot be the value of one row.
pub fn not_of_one_row(engine: &str, name: &str) -> Option<&'static str> {
    let n = bare(name);
    if says(engine, "window", n) && !many(engine, n) {
        return Some("looks at the rows around it");
    }
    says(engine, "rows", n).then_some(if n.to_lowercase().starts_with("array") || n.to_lowercase() == "unnest" { "makes several rows of one" } else { "depends on which rows happen to be read together" })
}

/// The end of a quoted text or a comment that begins here.
pub fn skip(b: &[u8], i: usize, backslash: bool) -> Option<usize> {
    let find = |from: usize, what: &[u8]| b[from.min(b.len())..].windows(what.len()).position(|w| w == what).map_or(b.len(), |n| from + n + what.len());
    match b[i] {
        b'\'' => {
            let mut j = i + 1;
            while j < b.len() {
                match b[j] {
                    b'\\' if backslash => j += 2,
                    b'\'' if b.get(j + 1) == Some(&b'\'') => j += 2,
                    b'\'' => return Some(j + 1),
                    _ => j += 1,
                }
            }
            Some(b.len())
        }
        b'-' if b.get(i + 1) == Some(&b'-') => Some(find(i, b"\n")),
        b'/' if b.get(i + 1) == Some(&b'*') => Some(find(i + 2, b"*/")),
        b'$' => {
            let tag = b[i + 1..].iter().position(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))?;
            (b.get(i + 1 + tag) == Some(&b'$')).then(|| find(i + tag + 2, &b[i..i + tag + 2]))
        }
        _ => None,
    }
}

/// A name in a text of SQL, outside of quotes and comments, with its place; a star too.
#[derive(Debug)]
pub struct Name {
    pub from: usize,
    pub to: usize,
    /// `raw`.`orders` is raw.orders
    pub name: String,
    /// it stood in quotes: no word of SQL
    pub quoted: bool,
}

/// Letters, digits and `_`.
pub fn is_plain(name: &str) -> bool {
    name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit())
}

/// One spelling for one name: `raw."Order Lines"`.
pub fn whole_name(parts: &[String]) -> String {
    parts.iter().map(|p| if is_plain(p) { p.clone() } else { format!("\"{p}\"") }).collect::<Vec<_>>().join(".")
}

/// Its parts, without quotes.
pub fn name_parts(name: &str) -> Vec<String> {
    let (mut out, mut inside) = (vec![String::new()], false);
    for c in name.chars() {
        match c {
            '"' => inside = !inside,
            '.' if !inside => out.push(String::new()),
            _ => out.last_mut().expect("one").push(c),
        }
    }
    out
}

/// `orders` of raw.orders.
pub fn last_part(name: &str) -> String {
    name_parts(name).pop().unwrap_or_default()
}

/// As an engine tells it: raw.Order Lines
pub fn without_quotes(name: &str) -> String {
    name.replace('"', "")
}

/// A name that can be a part of another one: `mart.sales` is mart_sales.
pub fn flat_name(name: &str) -> String {
    let flat: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if name.contains('"') { format!("{flat}_{}", &crate::show::fingerprint(name)[..6]) } else { flat }
}

pub fn names(text: &str, backslash: bool) -> Vec<Name> {
    let b = text.as_bytes();
    let part = |i: usize| -> Option<(usize, String)> {
        let c = *b.get(i)?;
        if c.is_ascii_alphabetic() || c == b'_' {
            let n = b[i..].iter().position(|c| !(c.is_ascii_alphanumeric() || *c == b'_')).unwrap_or(b.len() - i);
            return Some((i + n, text[i..i + n].to_string()));
        }
        if c == b'"' || c == b'`' {
            let n = b[i + 1..].iter().position(|k| *k == c)?;
            return Some((i + n + 2, text[i + 1..i + 1 + n].to_string()));
        }
        None
    };
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if let Some(j) = skip(b, i, backslash) {
            i = j;
        } else if let Some((mut j, first)) = part(i) {
            let mut name = vec![first];
            while b.get(j) == Some(&b'.')
                && let Some((k, more)) = part(j + 1)
            {
                name.push(more);
                j = k;
            }
            out.push(Name { from: i, to: j, name: whole_name(&name), quoted: matches!(b[i], b'"' | b'`') });
            i = j;
        } else if b[i].is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.') {
                i += 1;
            }
        } else {
            if b[i] == b'*' {
                out.push(Name { from: i, to: i + 1, name: "*".into(), quoted: false });
            }
            i += 1;
        }
    }
    out
}

/// Numbers and quoted texts, as they are written.
pub fn constants(text: &str, backslash: bool) -> BTreeSet<String> {
    let b = text.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < b.len() {
        let j = skip(b, i, backslash);
        if let Some(j) = j {
            if b[i] == b'\'' && j - i < 60 {
                out.insert(text[i..j].to_string());
            }
            i = j;
        } else if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
        } else if b[i].is_ascii_digit() {
            let from = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
                i += 1;
            }
            out.insert(text[from..i].to_string());
        } else {
            i += 1;
        }
    }
    out
}

/// The functions that a text calls.
pub fn calls(text: &str, backslash: bool) -> Vec<String> {
    names(text, backslash).into_iter().filter(|n| text[n.to..].trim_start().starts_with('(')).map(|n| n.name).collect()
}

/// A place in a text of SQL where rows are read.
#[derive(Debug)]
pub struct Read {
    pub from: usize,
    /// behind its alias and FINAL
    pub to: usize,
    pub name: String,
    /// its last word, if the text gives it no other name; empty behind `IN`
    pub alias: String,
    pub last: bool,
    /// SAMPLE, PREWHERE, an argument of a function: other rows cannot stand in its place
    pub fixed: bool,
}

/// Words that cannot be the name that a table gets in a query.
const NO_ALIAS: [&str; 44] = [
    "WHERE", "PREWHERE", "GROUP", "ORDER", "HAVING", "LIMIT", "QUALIFY", "WINDOW", "SETTINGS", "UNION", "EXCEPT", "INTERSECT", "FORMAT", "SELECT", "OFFSET", "FETCH", "JOIN", "INNER", "LEFT", "RIGHT", "FULL", "CROSS", "ASOF", "ANY",
    "ALL", "SEMI", "ANTI", "GLOBAL", "ARRAY", "ON", "USING", "PASTE", "NATURAL", "POSITIONAL", "LATERAL", "SAMPLE", "TABLESAMPLE", "FINAL", "STREAM", "WITH", "FROM", "AS", "AND", "OR",
];
/// Words before a parenthesis that do not call anything.
const NO_CALL: [&str; 30] = [
    "FROM", "JOIN", "IN", "AS", "SELECT", "WHERE", "AND", "OR", "NOT", "ON", "USING", "BY", "ALL", "DISTINCT", "UNION", "EXCEPT", "INTERSECT", "HAVING", "EXISTS", "WHEN", "THEN", "ELSE", "CASE", "OVER", "LATERAL", "VALUES", "MATERIALIZED", "PREWHERE", "QUALIFY", "ANY",
];
/// They make rows out of nothing: always the same ones.
const CONSTANT: [&str; 12] = ["numbers", "numbers_mt", "zeros", "zeros_mt", "values", "null", "range", "generate_series", "generateseries", "unnest", "system.one", "system.numbers"];

enum Sign {
    /// and whether it stood in quotes
    Word(String, bool),
    Open,
    Close,
    Comma,
    Other,
}

fn signs(text: &str, backslash: bool) -> Vec<(usize, usize, Sign)> {
    let mut all: Vec<(usize, usize, Sign)> = names(text, backslash).into_iter().map(|n| (n.from, n.to, if n.name == "*" { Sign::Other } else { Sign::Word(n.name, n.quoted) })).collect();
    let b = text.as_bytes();
    let (mut i, mut next) = (0, 0);
    let mut out = vec![];
    while i < b.len() {
        if next < all.len() && all[next].0 == i {
            i = all[next].1;
            out.push((all[next].0, all[next].1, std::mem::replace(&mut all[next].2, Sign::Other)));
            next += 1;
        } else if let Some(j) = skip(b, i, backslash) {
            // a quoted text is something; a comment is nothing
            if b[i] == b'\'' || b[i] == b'$' {
                out.push((i, j, Sign::Other));
            }
            i = j;
        } else {
            match b[i] {
                b'(' => out.push((i, i + 1, Sign::Open)),
                b')' => out.push((i, i + 1, Sign::Close)),
                b',' => out.push((i, i + 1, Sign::Comma)),
                c if c.is_ascii_whitespace() => (),
                _ => out.push((i, i + 1, Sign::Other)),
            }
            i += 1;
        }
    }
    out
}

/// Every place where rows are read, names that the text gives itself (`with x as (...)`) left out. Where the text is not
/// understood it says rather too much: then a table counts as one that nobody knows.
pub fn tables(text: &str, backslash: bool) -> Vec<Read> {
    let t = signs(text, backslash);
    let word = |i: usize| match t.get(i) {
        Some((_, _, Sign::Word(w, _))) => Some(w.as_str()),
        _ => None,
    };
    // a name in quotes is no word of SQL, whatever it says
    let upper = |i: usize| match t.get(i) {
        Some((_, _, Sign::Word(_, true))) => "\"".to_string(),
        _ => word(i).map(str::to_uppercase).unwrap_or_default(),
    };
    let open = |i: usize| matches!(t.get(i), Some((_, _, Sign::Open)));
    // `x as (`, `x as materialized (`
    let own: BTreeSet<String> = (0..t.len()).filter(|i| upper(i + 1) == "AS" && (open(i + 2) || (upper(i + 2) == "NOT" || upper(i + 2) == "MATERIALIZED"))).filter_map(|i| word(i).map(str::to_lowercase)).collect();
    // `with (1, 2) as some`
    let named: BTreeSet<String> = (1..t.len()).filter(|i| upper(i - 1) == "AS").filter_map(|i| word(i).map(str::to_lowercase)).collect();
    struct Frame {
        call: bool,
        query: bool,
        /// between FROM and the next clause
        from: bool,
        /// a table comes next
        table: bool,
    }
    let mut frames = vec![Frame { call: false, query: true, from: false, table: false }];
    let mut out: Vec<Read> = vec![];
    let mut i = 0;
    while i < t.len() {
        let f = frames.last_mut().expect("one");
        match &t[i].2 {
            Sign::Open => {
                let call = i > 0 && word(i - 1).is_some_and(|w| !NO_CALL.contains(&w.to_uppercase().as_str()));
                // `from (a join b on ...)`
                let more = std::mem::replace(&mut f.table, false) && !matches!(upper(i + 1).as_str(), "SELECT" | "WITH" | "FROM" | "VALUES") && !open(i + 1);
                frames.push(Frame { call, query: !call, from: more, table: more });
            }
            Sign::Close => {
                if frames.len() > 1 {
                    frames.pop();
                }
            }
            Sign::Comma => f.table = f.from && !f.call,
            Sign::Other => f.table = false,
            Sign::Word(w, _) => {
                let up = upper(i);
                let known = |w: &str| own.contains(&w.to_lowercase());
                match up.as_str() {
                    "SELECT" => (f.query, f.from, f.table) = (true, false, false),
                    "FROM" if f.query => (f.from, f.table) = (true, true),
                    "JOIN" if i > 0 && upper(i - 1) == "ARRAY" => (f.from, f.table) = (false, false),
                    "JOIN" => (f.from, f.table) = (true, true),
                    "USING" => (f.from, f.table) = (false, false),
                    "WHERE" | "PREWHERE" | "GROUP" | "ORDER" | "HAVING" | "LIMIT" | "QUALIFY" | "WINDOW" | "SETTINGS" | "UNION" | "EXCEPT" | "INTERSECT" | "FORMAT" | "OFFSET" | "FETCH" => (f.from, f.table) = (false, false),
                    "IN" if word(i + 1).is_some() && !open(i + 2) => {
                        let name = word(i + 1).expect("just seen");
                        if !known(name) && !named.contains(&name.to_lowercase()) && upper(i + 1) != "SELECT" {
                            out.push(Read { from: t[i + 1].0, to: t[i + 1].1, name: name.into(), alias: String::new(), last: false, fixed: false });
                        }
                        i += 1;
                    }
                    "LATERAL" | "ONLY" => (),
                    _ if f.table => {
                        f.table = false;
                        if open(i + 1) {
                            out.push(Read { from: t[i].0, to: t[i].1, name: w.clone(), alias: String::new(), last: false, fixed: true });
                        } else if !known(w) {
                            let mut r = Read { from: t[i].0, to: t[i].1, name: w.clone(), alias: last_part(w), last: false, fixed: f.call };
                            let mut j = i + 1;
                            let mut had = false;
                            loop {
                                let next = upper(j);
                                if next == "FINAL" {
                                    r.last = true;
                                } else if next == "AS" && !had && word(j + 1).is_some() {
                                    (r.alias, had) = (last_part(word(j + 1).expect("just seen")), true);
                                    j += 1;
                                } else if !had && !next.is_empty() && !NO_ALIAS.contains(&next.as_str()) && !next.contains('.') {
                                    (r.alias, had) = (last_part(word(j).expect("just seen")), true);
                                } else {
                                    r.fixed |= matches!(next.as_str(), "SAMPLE" | "PREWHERE" | "TABLESAMPLE");
                                    break;
                                }
                                r.to = t[j].1;
                                j += 1;
                            }
                            out.push(r);
                            i = j - 1;
                        }
                    }
                    _ => (),
                }
            }
        }
        i += 1;
    }
    out.retain(|r| !CONSTANT.contains(&r.name.to_lowercase().as_str()));
    out
}

/// The indentation that all lines have, the first one aside if the text begins right behind its quotes.
pub fn indentation(text: &str) -> usize {
    text.split('\n').skip(1).filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start_matches(' ').len()).min().unwrap_or(0)
}

/// The same lines, moved to the left.
pub fn moved_left(text: &str, by: usize) -> String {
    let mut lines = text.split('\n');
    let first = lines.next().unwrap_or_default().to_string();
    lines.fold(first, |all, l| {
        let blank = l.len() - l.trim_start_matches(' ').len();
        format!("{all}\n{}", &l[blank.min(by)..])
    })
}

/// How a table lies on the disk: what follows `CREATE TABLE name`, then, behind a semicolon each, what follows `ALTER TABLE name`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Storage {
    /// `PARTITION BY`, its text
    pub clauses: Vec<(&'static str, String)>,
    pub after: Vec<String>,
}

const CLAUSES: [&str; 8] = ["ENGINE", "PARTITION BY", "PRIMARY KEY", "ORDER BY", "SAMPLE BY", "TTL", "SETTINGS", "COMMENT"];

pub fn storage(text: &str) -> std::result::Result<Storage, String> {
    let mut parts = split(text, b';').into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    let mut s = Storage::default();
    let Some(first) = parts.next() else { return Ok(s) };
    s.after = parts.collect();
    // the words that begin a clause stand outside of all parentheses
    let all = names(&first, true);
    let deep = |to: usize| depth(&first[..to]);
    let mut found: Vec<(usize, usize, &'static str)> = vec![];
    for (i, n) in all.iter().enumerate().filter(|(_, n)| deep(n.from) == 0) {
        for c in CLAUSES {
            let (one, two) = c.split_once(' ').map_or((c, None), |(a, b)| (a, Some(b)));
            let next = all.get(i + 1).map(|n| n.name.to_uppercase());
            if n.name.to_uppercase() == one && (two.is_none() || two.map(str::to_string) == next) {
                found.push((n.from, if two.is_some() { all[i + 1].to } else { n.to }, c));
            }
        }
    }
    if found.first().is_none_or(|f| !first[..f.0].trim().is_empty()) {
        return Err(format!("the text must begin with one of {}", CLAUSES.join(", ")));
    }
    for (i, (_, from, c)) in found.iter().enumerate() {
        let to = found.get(i + 1).map_or(first.len(), |n| n.0);
        s.clauses.push((c, first[*from..to].trim().trim_start_matches('=').trim().to_string()));
    }
    Ok(s)
}

impl Storage {
    pub fn clause(&self, name: &str) -> Option<&str> {
        self.clauses.iter().find(|c| c.0 == name).map(|c| c.1.as_str())
    }
}

/// So many parentheses are open at the end of this text.
fn depth(text: &str) -> i32 {
    let b = text.as_bytes();
    let (mut i, mut d) = (0, 0);
    while i < b.len() {
        if let Some(j) = skip(b, i, true) {
            i = j;
            continue;
        }
        d += i32::from(matches!(b[i], b'(' | b'[' | b'{')) - i32::from(matches!(b[i], b')' | b']' | b'}'));
        i += 1;
    }
    d
}

/// The parts between this sign, wherever it is not inside of quotes or parentheses.
pub fn split(text: &str, sign: u8) -> Vec<&str> {
    let b = text.as_bytes();
    let (mut i, mut from, mut d, mut out) = (0, 0, 0, vec![]);
    while i < b.len() {
        if let Some(j) = skip(b, i, true) {
            i = j;
            continue;
        }
        d += i32::from(matches!(b[i], b'(' | b'[' | b'{')) - i32::from(matches!(b[i], b')' | b']' | b'}'));
        if b[i] == sign && d == 0 {
            out.push(&text[from..i]);
            from = i + 1;
        }
        i += 1;
    }
    out.push(&text[from..]);
    out
}
