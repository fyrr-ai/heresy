//! Values that hardly any row has, and on which the SQL may do something that it does on no ordinary one: a leap day, half a cent, a text
//! that fits a pattern. Everything that the SQL hints at is a candidate. DuckDB says what the expressions make of it, and only what shows
//! something new is kept.
use crate::engine::Engine;
use crate::fields::{extracts, members, nested, plain, sample};
use crate::origin::Col;
use crate::regex::fitting;
use crate::sql::text;
use crate::tree::Tree;
use crate::values::{Class, When, alike, ask, class, further, moment, pool, time_text};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

/// Functions with a pattern in which some characters stand for others. The last one is `glob`.
const LIKE: [&str; 9] = ["~~", "!~~", "~~*", "!~~*", "like_escape", "not_like_escape", "ilike_escape", "not_ilike_escape", "~~~"];

/// Days on which calendars are odd, all of them in the past: the leap day and the 366th day, a week that belongs to another year, two days of
/// one week in two years, the ends of months, every day of a week, every month, the nights in which clocks change, and the day zero.
const DAYS: [&str; 35] = [
    "2024-02-29",
    "2024-12-31",
    "2021-01-03",
    "2025-12-29",
    "2026-01-01",
    "2025-01-01",
    "2025-12-31",
    "2026-01-31",
    "2026-02-23",
    "2026-02-24",
    "2026-02-25",
    "2026-02-26",
    "2026-02-27",
    "2026-02-28",
    "2026-01-15",
    "2025-01-31",
    "2025-02-28",
    "2025-03-09",
    "2025-03-30",
    "2025-04-01",
    "2025-05-01",
    "2025-06-01",
    "2025-07-01",
    "2025-08-01",
    "2025-09-01",
    "2025-10-01",
    "2025-10-26",
    "2025-11-01",
    "2025-11-02",
    "2025-12-01",
    "2025-03-01",
    "2025-03-02",
    "2020-02-29",
    "2000-01-01",
    "1970-01-01",
];

/// The same for moments: around midnight, two in one minute, in one second and in one thousandth of it, where one hour is there twice or not at
/// all, and in summer.
const MOMENTS: [&str; 15] = [
    "2026-03-01 00:00:00",
    "2026-02-28 23:59:59.999",
    "2026-02-28 23:59:59.999999",
    "2026-03-01 10:20:30.456",
    "2026-03-01 10:20:30.456789",
    "2026-03-01 10:20:30.789",
    "2026-03-01 10:20:45",
    "2025-07-01 03:30:00",
    "2025-07-01 23:30:00",
    "2025-03-09 07:30:00",
    "2025-03-30 01:30:00",
    "2025-10-26 00:30:00",
    "2025-10-26 01:30:00",
    "2025-11-02 05:30:00",
    "2025-11-02 06:30:00",
];

const TEXTS: [&str; 14] = [
    "A",
    " a",
    "a b",
    "a1",
    "á",
    "a text of many words",
    "a",
    "",
    "1",
    "2.5",
    "-1",
    "1.23456789",
    "2026-03-01",
    "2026-03-01 10:20:30.456",
];

/// So many values may be added to a column because of what two expressions do together.
const ROOM: usize = 8;
/// Nor so many expressions of one column.
const WAYS: usize = 40;

/// What the expressions about a column mention: texts, each with the function that gets it, and numbers.
#[derive(Default)]
pub struct Hints {
    pub texts: Vec<(String, String)>,
    pub numbers: Vec<f64>,
    tried: bool, // whether a text is a number, with `try_cast`, which takes `inf` and `nan` for numbers as well
}

impl Hints {
    pub fn read(&mut self, e: &Tree, function: &str) {
        let constant = |e: &Tree| e["literal"]["text"].as_str().filter(|_| e["class"] == "CONSTANT").map(str::to_string);
        if let Some(said) = constant(e) {
            match e["literal"]["kind"].as_str() {
                Some("STRING") => self.texts.push((function.to_string(), said)),
                _ => self.numbers.extend(said.parse::<f64>().ok().filter(|n| n.abs() < 1e12)),
            }
            return;
        }
        let number =
            e["type_expr"]["type_name"].as_str().is_some_and(|t| ["DOUBLE", "FLOAT"].contains(&t.to_ascii_uppercase().as_str()));
        self.tried |= number && e["try_cast"] == true;
        let name = e["function_name"].as_str();
        let function = name.unwrap_or(function);
        let given = |i: usize| &e["arguments"][i]["expression"];
        match name {
            // the name of a field is no value
            _ if e["class"] == "LAMBDA" && e["expr"]["class"] == "CONSTANT" => self.read(&e["lhs"], function),
            Some(n) if extracts(n) || measures(n) => self.read(given(0), function),
            Some(n) if LIKE.contains(&n) && constant(given(1)).is_some() => {
                self.read(given(0), function);
                let escape = constant(given(2)).and_then(|t| t.chars().next());
                let fits = like(&constant(given(1)).unwrap_or_default(), function == LIKE[8], escape);
                self.texts.extend(fits.map(|t| (LIKE[0].to_string(), t)));
            }
            _ => e.parts().for_each(|(_, part)| self.read(part, function)),
        }
    }

    pub fn tidy(&mut self) {
        self.texts.sort();
        self.texts.dedup();
        self.numbers.sort_by(f64::total_cmp);
        self.numbers.dedup();
    }

    /// The formats in which the SQL reads or writes days, and a day in each of them.
    pub fn dates(&self, engine: &mut Engine) -> Vec<(String, String)> {
        let ways: Vec<&String> = (self.texts.iter())
            .filter(|(f, t)| t.contains('%') && ["strptime", "try_strptime", "strftime"].contains(&f.as_str()))
            .map(|f| &f.1)
            .collect();
        let day = |way: &&String| format!("strftime(timestamp '2026-03-01 10:00:00', {})", text(way));
        let days = ask(engine, &ways.iter().map(day).collect::<Vec<_>>());
        ways.into_iter().cloned().zip(days).filter_map(|(way, day)| Some((way, day?))).collect()
    }

    /// Texts in which the SQL finds what it looks for: a separator, a part, or what is left without a text that it adds.
    pub fn pieces(&self) -> Vec<String> {
        let mut all = vec![];
        let found: Vec<&(String, String)> = self.texts.iter().filter(|(_, t)| !t.is_empty()).take(150).collect();
        for (function, text) in &found {
            match function.as_str() {
                "strptime" | "try_strptime" | "strftime" | "date_trunc" | "date_part" | "date_diff" => {}
                f if f.contains("regex") => {
                    all.extend(fitting(text).into_iter().flat_map(|t| [format!("a{t}"), format!("{t}a"), t]))
                }
                // few parts, or many of them, which may have to be numbers
                _ if text.chars().all(|c| !c.is_alphanumeric()) => all.extend(
                    [
                        &["a", "b", "c"][..],
                        &["a", "b", "b"],
                        &["a", "b", "c", "d", "e", "f", "g"],
                        &["1", "2", "3", "4", "5", "6", "7"],
                        &["2", "3", "4", "5", "6", "7", "8"],
                    ]
                    .map(|parts| parts.join(text)),
                ),
                _ => {
                    let cut = found.iter().flat_map(|(_, t)| [text.strip_prefix(t.as_str()), text.strip_suffix(t.as_str())]);
                    let cut = cut.flatten().filter(|c| !c.is_empty()).map(str::to_string);
                    for one in cut.chain([text.clone()]) {
                        all.extend([one.to_lowercase(), one.to_uppercase(), one]);
                    }
                    let beside = ["a", "1", "2026-03-01"];
                    all.extend(beside.iter().flat_map(|beside| [format!("{text}{beside}"), format!("{beside}{text}")]));
                }
            }
        }
        all.extend(["[a, b]", "[1, 2]", "[\"a\", \"b\"]", "{}"].map(str::to_string));
        all
    }

    /// What a column may have to contain so that an expression becomes this value: a trial shows which one is right.
    pub fn back(&self, value: &str, class: Class, when: &When) -> Vec<String> {
        let mut all = vec![value.to_string()];
        match class {
            Class::Date | Class::Time => {
                if let Some(at) = moment(value).filter(|_| value.len() >= 10) {
                    all.extend(when.spans.iter().flat_map(|s| [at as i64 - s, at as i64 + s]).map(time_text));
                } else if let Ok(n) = value.parse::<i64>() {
                    all.extend([1, 7, 31, 365].map(|each| when.day(n.saturating_mul(each).clamp(-100_000, 700_000))));
                    all.push(format!("{n:04}-01-01"));
                    all.push(format!("2026-{n:02}-01"));
                    all.push(format!("2026-03-{n:02}"));
                }
                all.push(format!("{value}-01"));
                all.push(format!("2026-{value}"));
                all.extend(DAYS.map(str::to_string));
            }
            Class::Text => {
                for (_, text) in self.texts.iter().filter(|(_, t)| !t.is_empty()) {
                    let cut = [value.strip_prefix(text.as_str()), value.strip_suffix(text.as_str())];
                    all.extend(cut.into_iter().flatten().map(str::to_string));
                    all.extend([
                        format!("a{text}{value}"),
                        format!("{value}{text}a"),
                        format!("{value}{text}"),
                        format!("{text}{value}"),
                    ]);
                }
            }
            Class::Int | Class::Float => {
                if let Ok(v) = value.parse::<f64>() {
                    let other = |n: &f64| [v + n, v - n, n - v, v * n, v / n, n / v];
                    let more = self.numbers.iter().take(8).flat_map(other).filter(|v| v.is_finite());
                    all.extend([-v, v * 100.0, v / 100.0, v * 1000.0, v / 1000.0].into_iter().chain(more).map(|v| v.to_string()));
                }
            }
            _ => {}
        }
        all
    }

    /// Everything that is worth a try in a column, the most ordinary things first.
    pub fn candidates(&self, engine: &mut Engine, kind: &str) -> Vec<String> {
        let own = class(kind);
        let some: Vec<f64> = self.numbers.iter().copied().take(8).collect();
        let whole = |range: Range<i64>| {
            some.iter().filter(|n| n.fract() == 0.0).map(|n| *n as i64).filter(|n| range.contains(n)).collect::<Vec<i64>>()
        };
        // the numbers that the SQL mentions, and what it takes to get from one to another
        let near = || -> Vec<String> {
            let one = some.iter().flat_map(|n| [*n, n + 1.0, n - 1.0, -n, n * 2.0]);
            let two = some.iter().flat_map(|a| some.iter().flat_map(move |b| [a + b, a - b, a * b, a / b]));
            let bits = whole(1..21).into_iter().map(|n| 2f64.powi(n as i32));
            let all = one.chain(two).chain(bits).filter(|n| n.is_finite() && (own == Class::Float || n.fract() == 0.0));
            all.map(|n| n.to_string()).collect()
        };
        let texts = |all: &[&str]| all.iter().map(|t| t.to_string()).collect::<Vec<String>>();
        // so many characters or elements
        let sizes: Vec<usize> = whole(1..41).into_iter().flat_map(|n| [n, n + 1, n - 1]).map(|n| n as usize).collect();
        match own {
            Class::Int => [texts(&["-1", "1234567"]), near()].concat(),
            Class::Float => {
                // half of the last digit that is left after rounding, by itself and next to each number
                let halves = whole(0..9).into_iter().map(|n| 0.5 * 0.1f64.powi(n as i32));
                let halves = halves
                    .flat_map(|h| [h, 1.0 + h, -1.0 - h].into_iter().chain(some.iter().flat_map(move |n| [n + h, n + 0.125])));
                let halves = halves.map(|h| ((h * 1e10).round() / 1e10).to_string()).collect();
                [texts(&["-1", "0.5", "1.5", "-0.5", "-1.5"]), halves, near(), texts(&["0.125", "1.23456789", "1234567.89"])]
                    .concat()
            }
            Class::Date | Class::Time => {
                let or = |list: Vec<i64>, usual: i64| [list, vec![usual]].concat();
                let (years, months, days) = (or(whole(1900..2100), 2026), or(whole(1..13), 2), or(whole(1..32), 1));
                let mut all = vec![];
                for (y, m) in years.iter().flat_map(|y| months.iter().map(move |m| (y, m))) {
                    all.extend(days.iter().map(|d| format!("{y}-{m:02}-{d:02}")));
                }
                all.truncate(60);
                all.extend(DAYS.map(str::to_string));
                // as many years, months or days ago as the SQL mentions, as when it asks for somebody's age
                let ago = whole(1..200).into_iter().flat_map(|n| [n, n + 1, n - 1]);
                all.extend(ago.flat_map(|n| {
                    let month = 2026 * 12 + 2 - n;
                    [format!("{}-03-01", 2026 - n), format!("{}-{:02}-01", month / 12, month % 12 + 1), When::default().day(n)]
                }));
                if own == Class::Time {
                    all.iter_mut().for_each(|day| day.push_str(" 10:00:00"));
                    all.splice(0..0, texts(&MOMENTS));
                    // it is midnight somewhere, at another hour in summer than in winter
                    if self.texts.iter().any(|(function, _)| function == "timezone") {
                        all.extend(
                            ["2025-07-01", "2025-01-15"].iter().flat_map(|d| (0..24).map(move |h| format!("{d} {h:02}:30:00"))),
                        );
                    }
                    all.extend(
                        whole(0..24)
                            .iter()
                            .flat_map(|h| [format!("2026-03-01 {h:02}:00:00"), format!("2026-03-01 {h:02}:59:59")]),
                    );
                }
                all
            }
            Class::List => {
                let of = &kind[..kind.rfind('[').unwrap_or(0)];
                let words = self.texts.iter().map(|(_, t)| t.clone()).filter(|t| !t.contains([',', '[', ']', '\'', '"']));
                let numbers = some.iter().flat_map(|n| [n + 1.0, *n, n - 1.0]).map(|n| n.to_string());
                if nested(of) {
                    // what the SQL mentions, in each part of an element where it can be
                    let (mut all, mut each) = (vec![], vec![]);
                    for (name, kind) in members(of) {
                        let values: Vec<String> = match class(&kind) {
                            Class::Int | Class::Float => numbers.clone().take(8).collect(),
                            Class::Text => words.clone().take(8).collect(),
                            _ => vec![],
                        };
                        for value in values {
                            let mut one = sample(of, 0);
                            one[&name] = plain(Some(&value));
                            let sizes = [1, 2].into_iter().chain(sizes.iter().copied().filter(|n| *n < 12));
                            all.extend(sizes.map(|n| Value::Array(vec![one.clone(); n]).to_string()));
                            each.push(one);
                        }
                    }
                    all.push(Value::Array(each).to_string());
                    return all;
                }
                let first = if class(of) == Class::Text { words.clone().collect::<Vec<_>>() } else { numbers.collect() };
                let list = |one: &String, n: usize| {
                    let all: Vec<String> = (0..n).filter_map(|i| further(one, of, i)).collect();
                    format!("[{}]", all.join(", "))
                };
                let first: Vec<String> =
                    first.into_iter().chain(pool(class(of), of, &[], &When::default()).into_iter().take(2)).take(8).collect();
                let sizes: Vec<usize> = [1, 2].into_iter().chain(sizes.into_iter().filter(|n| *n < 12)).collect();
                let mut all: Vec<String> = first.iter().flat_map(|one| sizes.iter().map(move |n| list(one, *n))).collect();
                // everything that the SQL mentions, and everything but one
                let said: Vec<String> =
                    if class(of) == Class::Text { words.collect() } else { some.iter().map(f64::to_string).collect() };
                let but = |skip: usize| said.iter().enumerate().filter(move |(i, _)| *i != skip).map(|(_, s)| s.as_str());
                all.extend((0..=said.len()).map(|skip| format!("[{}]", but(skip).collect::<Vec<_>>().join(", "))));
                all.extend(first.iter().map(|one| format!("[{one}, {one}]")));
                all.push("[null]".into());
                all.sort_by_key(String::len);
                all
            }
            // the keys of a map
            _ if kind.to_ascii_uppercase().starts_with("MAP(") => {
                self.texts.iter().map(|(_, key)| serde_json::json!({key.as_str(): 1}).to_string()).collect()
            }
            Class::Text | Class::Other => {
                let words: Vec<&String> = self.texts.iter().map(|(_, t)| t).filter(|t| !t.is_empty()).take(6).collect();
                let two = words.iter().flat_map(|a| words.iter().filter(move |b| a != *b).map(move |b| format!("{a}{b}")));
                let long = |of: &str, n: usize| of.chars().cycle().take(n).collect::<String>();
                let long = sizes.iter().flat_map(|n| ["abcdefghijklmnopqrstuvwxyz", "1234567890"].map(|of| long(of, *n)));
                let list = |n: &usize| format!("[{}]", (0..*n).map(|i| format!("\"a{i}\"")).collect::<Vec<_>>().join(", "));
                let lists = sizes.iter().filter(|n| **n < 12).map(list);
                let dates = self.dates(engine).into_iter().map(|d| d.1);
                self.pieces()
                    .into_iter()
                    .chain(two)
                    .chain(dates)
                    .chain(texts(&TEXTS))
                    .chain(texts(if self.tried { &["inf", "nan"] } else { &[] }))
                    .chain(long)
                    .chain(near())
                    .chain(lists)
                    .collect()
            }
            Class::Bool => vec![],
        }
    }
}

/// Does the function say something about a field, and get the way to it as well?
pub fn measures(function: &str) -> bool {
    ["json_array_length", "json_type", "json_exists", "json_contains", "json_structure"].contains(&function)
}

/// Texts that fit: with nothing and with a letter in the place of `%`, and with a letter for each `_`.
fn like(pattern: &str, glob: bool, escape: Option<char>) -> [String; 2] {
    let (any, one) = if glob { ('*', '?') } else { ('%', '_') };
    ["", "b"].map(|some| {
        let (mut text, mut rest) = (String::new(), pattern.chars());
        while let Some(c) = rest.next() {
            match c {
                _ if Some(c) == escape => text.extend(rest.next()),
                _ if c == any => text += some,
                _ if c == one => text.push('a'),
                _ => text.push(c),
            }
        }
        text
    })
}

/// What DuckDB makes of a value.
#[derive(Clone, PartialEq, Debug)]
pub enum Answer {
    Is(String, Class),
    Null,
    Stops,
}

impl Answer {
    pub fn is(&self) -> Option<&str> {
        if let Answer::Is(value, _) = self { Some(value) } else { None }
    }

    /// What kind of an answer it is, as far as the next condition could ask.
    fn sort(&self) -> &'static str {
        match self {
            Answer::Null => "null",
            Answer::Stops => "stops",
            Answer::Is(value, Class::Bool) => {
                if value == "true" {
                    "true"
                } else {
                    "false"
                }
            }
            Answer::Is(value, Class::Int | Class::Float) => match value.parse::<f64>() {
                Ok(0.0) => "zero",
                Ok(n) if n.is_finite() => {
                    if n < 0.0 {
                        "below zero"
                    } else {
                        "above zero"
                    }
                }
                _ => "endless",
            },
            Answer::Is(value, class) => {
                let parts: Vec<&str> = value.trim_matches(['[', ']']).split(", ").collect();
                if ["", "[]", "{}"].contains(&value.as_str()) {
                    "empty"
                } else if *class == Class::List && (1..parts.len()).any(|i| parts[..i].contains(&parts[i])) {
                    "repeated"
                } else {
                    "something"
                }
            }
        }
    }
}

/// An expression, and what becomes of it and of what it is made of in the rows of a trial. Each row has another value in one column.
pub struct Trial {
    pub from: Vec<Col>,
    pub whole: HashMap<usize, Answer>,
    pub inner: Option<HashMap<usize, Answer>>,
}

/// A new answer of one expression, or of two at once.
type Fact = (usize, usize, &'static str, &'static str);

/// Chooses the rows that show something which none of the usual ones shows: an answer of another kind, two of them at once that were never
/// seen together, two expressions that are not the same after all, and two values that one expression can tell apart and another cannot.
pub fn cover(
    trials: &[Trial],
    rows: &BTreeMap<Col, Range<usize>>,
    mut usual: HashSet<usize>,
    days: impl Fn(&Col) -> Vec<Option<f64>>,
) -> Vec<usize> {
    let mut found = vec![];
    for (c, range) in rows {
        let moments = days(c);
        let about: Vec<(usize, &Trial)> = trials.iter().enumerate().filter(|(_, t)| t.from.contains(c)).collect();
        let mut single: Vec<&Trial> =
            about.iter().filter(|(_, t)| t.from.len() == 1 && !t.whole.is_empty()).map(|t| t.1).collect();
        // each is held against each other one. Of very many, two are enough of those that tell the same rows apart.
        if single.len() > WAYS {
            let mut alike: HashMap<Vec<(&str, usize)>, usize> = HashMap::new();
            single.retain(|t| {
                let mut first: HashMap<&str, usize> = HashMap::new();
                let answers = range.clone().map(|r| match t.whole.get(&r) {
                    Some(a) => (a.sort(), *first.entry(a.is().unwrap_or_default()).or_insert(r)),
                    None => ("", r),
                });
                let n = alike.entry(answers.collect()).or_default();
                *n += 1;
                *n <= 2
            });
            single.truncate(WAYS);
        }
        let one = |r: usize| -> Vec<Fact> {
            let facts = about.iter().flat_map(|(i, t)| {
                let whole = t.whole.get(&r);
                let new = whole.and_then(Answer::is).zip(t.inner.as_ref().and_then(|inner| inner.get(&r)));
                let new = new.filter(|(is, was)| !was.is().is_some_and(|was| alike(was, is))).map(|_| (*i, *i, "new", ""));
                whole.map(|a| (*i, *i, a.sort(), "")).into_iter().chain(new)
            });
            facts.collect()
        };
        let two = |r: usize| -> Vec<Fact> {
            let sorts: Vec<&'static str> = single.iter().map(|t| t.whole.get(&r).map_or("", Answer::sort)).collect();
            if sorts.contains(&"stops") {
                return vec![];
            }
            (0..sorts.len()).flat_map(|j| (0..j).map(move |i| (i, j))).map(|(i, j)| (i, j, sorts[i], sorts[j])).collect()
        };
        let all: Vec<usize> =
            about.iter().flat_map(|(_, t)| &t.from).flat_map(|c| rows[c].clone()).filter(|r| usual.contains(r)).collect();
        let mut known: HashSet<Fact> = all.iter().flat_map(|r| one(*r)).collect();
        let mut take = |r: usize, usual: &mut HashSet<usize>| {
            usual.insert(r);
            found.push(r);
        };
        for r in range.clone().filter(|r| !all.contains(r)) {
            let facts = one(r);
            if facts.iter().any(|f| !known.contains(f)) {
                known.extend(facts);
                take(r, &mut usual);
            }
        }
        let own = |usual: &HashSet<usize>| range.clone().filter(|r| usual.contains(r)).collect::<Vec<usize>>();
        let rest = |usual: &HashSet<usize>| range.clone().filter(|r| !usual.contains(r)).collect::<Vec<usize>>();
        let mut room = ROOM;
        let mut known: HashSet<Fact> = own(&usual).into_iter().flat_map(two).collect();
        while room > 0 {
            let news = |r: usize| two(r).iter().filter(|f| !known.contains(f)).count();
            let Some((_, Reverse(r))) = rest(&usual).into_iter().map(|r| (news(r), Reverse(r))).filter(|n| n.0 > 0).max() else {
                break;
            };
            known.extend(two(r));
            take(r, &mut usual);
            room -= 1;
        }
        // the value itself is an expression as well: every row has one of its own
        let itself: HashMap<usize, Answer> = range.clone().map(|r| (r, Answer::Is(format!("value {r}"), Class::Text))).collect();
        let is = |answers: &HashMap<usize, Answer>, r: usize| answers.get(&r).and_then(Answer::is).map(str::to_string);
        let differs = |a: &str, b: &str| !alike(a, b);
        let plain = |t: &&&Trial| !t.whole.values().any(|a| ["true", "false"].contains(&a.sort()));
        for (i, f) in single.iter().enumerate().filter(|(_, t)| plain(t)) {
            for g in single[..i].iter().filter(plain) {
                let apart = |r: &usize| is(&f.whole, *r).zip(is(&g.whole, *r)).is_some_and(|(a, b)| differs(&a, &b));
                if room > 0
                    && !own(&usual).iter().any(apart)
                    && let Some(r) = rest(&usual).into_iter().find(apart)
                {
                    take(r, &mut usual);
                    room -= 1;
                }
            }
            for g in single.iter().map(|g| &g.whole).filter(|g| !std::ptr::eq(*g, &f.whole)).chain([&itself]) {
                // the first two rows that agree in the one and not in the other
                let split = |order: &[usize]| {
                    let mut seen: HashMap<String, (usize, String)> = HashMap::new();
                    order.iter().find_map(|r| {
                        let (a, b) = is(&f.whole, *r).zip(is(g, *r))?;
                        let (first, before) = seen.entry(a).or_insert_with(|| (*r, b.clone()));
                        differs(before, &b).then_some([*first, *r])
                    })
                };
                let (own, rest) = (own(&usual), rest(&usual));
                if room < 2 || split(&own).is_some() {
                    continue;
                }
                for r in split(&[own, rest].concat()).into_iter().flatten().filter(|r| !usual.contains(r)).collect::<Vec<_>>() {
                    take(r, &mut usual);
                    room -= 1;
                }
            }
            // two days that are the same to the SQL although they lie far apart, as those of one week do in two years
            let mut same: HashMap<String, Vec<(f64, usize)>> = HashMap::new();
            for r in range.clone() {
                if let Some((is, at)) = is(&f.whole, r).zip(moments.get(r - range.start).copied().flatten()) {
                    same.entry(is).or_default().push((at, r));
                }
            }
            let ends = |all: &Vec<(f64, usize)>| {
                let by = |a: &&(f64, usize), b: &&(f64, usize)| a.0.total_cmp(&b.0);
                all.iter().min_by(by).zip(all.iter().max_by(by)).map(|(a, b)| (b.0 - a.0, [a.1, b.1]))
            };
            let far = same.values().filter_map(ends).max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
            for r in far.into_iter().flat_map(|(_, two)| two).filter(|r| !usual.contains(r)).collect::<Vec<_>>() {
                if room > 0 {
                    take(r, &mut usual);
                    room -= 1;
                }
            }
        }
    }
    found
}
