//! Plants small mistakes into a model, one at a time, and asks which of them would go unnoticed.
use crate::engine::{Engine, Res};
use crate::fields::{element, nested};
use crate::lab::{Lab, Mode, Options, W};
use crate::project::{Column, Project};
use crate::sql::{Kind, Sql, quote};
use crate::story::{Grid, sorted};
use crate::values::literal;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub struct Mutant {
    pub line: usize,
    pub old: String,
    pub new: String,
    sql: String,
}

pub struct Example {
    pub tables: Vec<Grid>,
    pub result: Grid,
    pub shows: Vec<usize>, // the mistakes that change the result here
    pub luck: bool,        // another order of the rows gives another result
}

#[derive(Default)]
pub struct Survey {
    pub mutants: Vec<Mutant>,
    pub noticed: Vec<usize>, // a test fails in every state in which the result changes, or a unit test does
    pub partly: Vec<usize>,  // or in half of them, or in more
    pub silent: Vec<usize>,  // in most of them no test says anything
    pub same: usize,         // so many change nothing in any state
    pub distant: usize,      // and so many only for contents that the models before never gave
    pub databases: usize,    // of the sources, in all of which that is so
    pub examples: Vec<Example>, // a few states that show all silent mistakes
    pub unasked: Vec<(String, String)>, // tests that could not be asked, and why
    pub unsure: Option<String>, // why the examples could not be traced to the sources
}

/// Where a mistake changes the result: in so many states, and in these of them no test says anything.
struct Trace {
    changed: usize,
    quiet: Vec<u32>,
}

impl Trace {
    fn share(&self) -> f64 {
        self.quiet.len() as f64 / self.changed.max(1) as f64
    }
}

/// A unit test in the engine: the tables with its rows, and what it expects.
struct Rehearsal {
    tables: Vec<(usize, String)>,
    expect: String,
    columns: Vec<String>,
}

/// All small edits of a query that a tired author could make.
pub fn mutants(text: &str, limit: usize) -> Vec<Mutant> {
    let sql = Sql::new(text);
    let mut edits: Vec<(usize, usize, String)> = vec![];
    let n = sql.tokens.len();
    let at = |i: usize| (sql.tokens[i].a, sql.tokens[i].b);
    let mut words = |i: usize, j: usize, new: &str| edits.push((sql.tokens[i].a, sql.tokens[j].b, new.to_string()));
    const SWAPS: [(&str, &[&str]); 22] = [
        ("<", &["<="]),
        ("<=", &["<"]),
        (">", &[">="]),
        (">=", &[">"]),
        ("=", &["<>"]),
        ("<>", &["="]),
        ("!=", &["="]),
        ("*", &["/"]),
        ("/", &["*"]),
        ("+", &["-"]),
        ("-", &["+"]),
        ("or", &["and"]),
        ("sum", &["max", "avg"]),
        ("avg", &["sum"]),
        ("min", &["max"]),
        ("max", &["min"]),
        ("desc", &["asc"]),
        ("asc", &["desc"]),
        ("arg_max", &["arg_min"]),
        ("arg_min", &["arg_max"]),
        ("row_number", &["rank"]),
        ("lag", &["lead"]),
    ];
    for i in 0..n {
        let low = sql.low(i);
        let kind = sql.kind(i).unwrap();
        if kind == Kind::Quoted {
            continue;
        }
        if let Some((_, news)) = SWAPS.iter().find(|(old, _)| *old == low) {
            // `select *`, `count(*)`, `t.*` and `-1` are not arithmetic, `max` without a bracket is a column
            let sign = !["*", "/", "+", "-"].contains(&low.as_str())
                || (i > 0
                    && matches!(sql.kind(i - 1), Some(Kind::Word | Kind::Number | Kind::Close | Kind::Quoted))
                    && !sql.is(i - 1, "select")
                    && !sql.is(i + 1, ")")
                    && !sql.is(i + 1, "from")
                    && !sql.is(i + 1, ","));
            let call = !low.starts_with(|c: char| c.is_alphabetic())
                || ["or", "desc", "asc"].contains(&low.as_str())
                || sql.is(i + 1, "(");
            if sign && call {
                news.iter().for_each(|new| words(i, i, new));
            }
        }
        let between = (1..=12).any(|k| i >= k && sql.is(i - k, "between") && !(i - k..i).any(|j| sql.is(j, "and")));
        match low.as_str() {
            "and" if !between => words(i, i, "or"),
            "left" if sql.is(i + 1, "join") => words(i, i, "inner"),
            "left" if sql.is(i + 1, "outer") => words(i, i + 1, "inner"),
            "inner" => words(i, i, "left"),
            "join"
                if !["left", "right", "full", "inner", "outer", "cross", "asof", "semi", "anti", "natural", "positional"]
                    .iter()
                    .any(|w| i > 0 && sql.is(i - 1, w)) =>
            {
                words(i, i, "left join")
            }
            "distinct" if !sql.is(i + 1, "on") && !sql.is(i.wrapping_sub(1), "is") => words(i, i, ""),
            "union" if sql.is(i + 1, "all") => words(i, i + 1, "union"),
            "union" => words(i, i, "union all"),
            "not" if sql.is(i + 1, "in") || sql.is(i + 1, "exists") || sql.is(i + 1, "null") => words(i, i, ""),
            "is" if sql.is(i + 1, "null") => words(i, i + 1, "is not null"),
            "filter" if sql.is(i + 1, "(") => words(i, sql.close(i + 1), ""),
            "coalesce" if sql.is(i + 1, "(") => {
                let end = sql.close(i + 1);
                let depth = sql.tokens[i + 1].depth + 1;
                if let Some(comma) = (i + 2..end).find(|j| sql.is(*j, ",") && sql.tokens[*j].depth == depth) {
                    let first = text[sql.tokens[i + 2].a..sql.tokens[comma - 1].b].to_string();
                    words(i, end, &first);
                }
            }
            // one condition less, one column less
            "where" | "on" | "having" | "qualify" | "by" => {
                let depth = sql.tokens[i].depth;
                let split = if low == "by" { "," } else { "and" };
                const STOP: [&str; 22] = [
                    "group",
                    "order",
                    "limit",
                    "union",
                    "except",
                    "intersect",
                    "qualify",
                    "having",
                    "window",
                    "join",
                    "left",
                    "right",
                    "inner",
                    "full",
                    "cross",
                    "where",
                    "asof",
                    "rows",
                    "range",
                    "semi",
                    "anti",
                    "offset",
                ];
                let stop = |j: &usize| {
                    sql.tokens[*j].depth < depth
                        || (sql.tokens[*j].depth == depth
                            && (sql.kind(*j) == Some(Kind::Close) || STOP.contains(&sql.low(*j).as_str())))
                };
                let end = (i + 1..n).find(stop).unwrap_or(n);
                let cuts: Vec<usize> = (i + 1..end).filter(|j| sql.tokens[*j].depth == depth && sql.is(*j, split)).collect();
                let clean = !(i + 1..end).any(|j| sql.tokens[j].depth == depth && (sql.is(j, "between") || sql.is(j, "or")));
                if cuts.is_empty() && low != "by" && low != "on" && end > i + 1 {
                    words(i + 1, end - 1, "true");
                } else if clean {
                    for (k, cut) in cuts.iter().enumerate() {
                        let next = cuts.get(k + 1).copied().unwrap_or(end);
                        if k == 0 {
                            words(i + 1, *cut, "");
                        }
                        words(*cut, next - 1, "");
                    }
                }
            }
            _ if kind == Kind::Number && !sql.is(i.wrapping_sub(1), "limit") => {
                if let Ok(value) = low.parse::<i64>() {
                    // the 1 in `group by 1` is a place, and in `decimal(18, 2)` it is a type
                    let place = (0..i)
                        .rev()
                        .take(6)
                        .take_while(|j| matches!(sql.kind(*j), Some(Kind::Number)) || sql.is(*j, ",") || sql.is(*j, "by"))
                        .any(|j| sql.is(j, "by"));
                    let kind = (1..=4).any(|k| i >= k && ["decimal", "numeric", "varchar"].iter().any(|w| sql.is(i - k, w)));
                    if !place && !kind {
                        words(i, i, &(value + 1).to_string());
                    }
                }
            }
            _ if kind == Kind::Text && at(i).1 - at(i).0 > 2 && !sql.is(i.wrapping_sub(1), "interval") => {
                let compared = ["=", "<>", "!=", "(", ",", "like", "then", "else"].iter().any(|w| i > 0 && sql.is(i - 1, w));
                if compared && sql.raw(i).as_bytes()[1].is_ascii_alphabetic() {
                    words(i, i, &format!("{}x'", &sql.raw(i)[..sql.raw(i).len() - 1]));
                }
            }
            _ => {}
        }
    }
    let mut seen = HashSet::new();
    let edits: Vec<_> = edits.into_iter().filter(|e| seen.insert(e.clone())).collect();
    let step = edits.len().div_ceil(limit.max(1)).max(1);
    let build = |(a, b, new): &(usize, usize, String)| {
        // a sign says little without what stands beside it
        let (from, to) = if new.is_empty() { (*a, *b) } else { around(&sql, *a, *b) };
        Mutant {
            line: text[..*a].matches('\n').count() + 1,
            old: plain(&text[from..to]),
            new: plain(&format!("{}{new}{}", &text[from..*a], &text[*b..to])),
            sql: sql.replace(vec![(*a, *b, new.clone())]),
        }
    };
    edits.iter().step_by(step).map(build).collect()
}

/// A piece of the text together with what it is about: `sum(amount)` for a function, `a.id = b.id` for a sign, `left join b` for a join.
fn around(sql: &Sql, a: usize, b: usize) -> (usize, usize) {
    const FAR: usize = 60;
    let Some(i) = sql.tokens.iter().position(|t| t.a == a) else { return (a, b) };
    let last = sql.tokens.iter().rposition(|t| t.b == b).unwrap_or(i);
    let side = |i: usize| matches!(sql.kind(i), Some(Kind::Word | Kind::Quoted | Kind::Number | Kind::Text));
    // a name with its dots, and the brackets of a call
    let ahead = |mut i: usize| {
        while sql.is(i + 1, ".") && sql.name(i + 2) {
            i += 2;
        }
        if side(i) && sql.is(i + 1, "(") { sql.close(i + 1) } else { i }
    };
    let back = |mut i: usize| {
        while sql.is(i, ")") {
            i = (0..i)
                .rev()
                .find(|j| sql.tokens[*j].kind == Kind::Open && sql.tokens[*j].depth == sql.tokens[i].depth)
                .unwrap_or(i);
            i -= usize::from(i > 0 && sql.name(i - 1));
            i -= usize::from(i > 0 && sql.is(i, "over"));
        }
        while i > 1 && sql.is(i - 1, ".") {
            i -= 2;
        }
        i
    };
    let near = |from: usize, or: usize| if a - sql.tokens[from].a > FAR { or } else { from };
    let (mut from, mut to) = (i, last);
    if sql.kind(i) == Some(Kind::Sign) || sql.is(i, "desc") || sql.is(i, "asc") {
        from = near(i.checked_sub(1).map_or(i, back), i);
    } else if i > 0 && sql.kind(i - 1) == Some(Kind::Sign) && !sql.is(i - 1, ",") && !sql.is(i - 1, ".") {
        from = near(i.checked_sub(2).map_or(i, back), i - 1);
    }
    if let Some(before) = [last, last + 1].into_iter().find(|j| sql.is(*j, "join") || *j == i && sql.kind(i) == Some(Kind::Sign))
    {
        to = ahead((before + 1).min(sql.tokens.len() - 1));
    } else if sql.is(last + 1, "(") {
        to = ahead(last);
    }
    let to = sql.tokens[to].b;
    (sql.tokens[from].a, if to - b > FAR { b } else { to })
}

/// The text in one line, and tables without their database.
pub fn plain(text: &str) -> String {
    let sql = Sql::new(text);
    let long = sql
        .tables()
        .into_iter()
        .filter(|(from, to)| to - from == 5 && (*from..*to).step_by(2).all(|i| sql.kind(i) == Some(Kind::Quoted)));
    short(
        &sql.replace(
            long.map(|(from, to)| {
                (sql.tokens[from].a, sql.tokens[to - 1].b, format!("{}.{}", sql.low(from + 2), sql.low(from + 4)))
            })
            .collect(),
        ),
    )
}

/// The pieces of a change, each of them put back alone. What is changed within a line is one piece.
fn pieces(old: &str, new: &str) -> Vec<Mutant> {
    let (a, b) = (Sql::new(old), Sql::new(new));
    let (n, m) = (a.tokens.len(), b.tokens.len());
    if n * m > 25_000_000 {
        return vec![];
    }
    // how many tokens the rest of both has in common
    let mut rest = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            rest[at(i, j)] =
                if a.raw(i) == b.raw(j) { rest[at(i + 1, j + 1)] + 1 } else { rest[at(i + 1, j)].max(rest[at(i, j + 1)]) };
        }
    }
    let line = |j: usize| b.tokens.get(j).map_or(usize::MAX, |t| new[..t.a].matches('\n').count() + 1);
    let mut found: Vec<[usize; 4]> = vec![]; // tokens from, to in the old text and from, to in the new one
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && a.raw(i) == b.raw(j) {
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let from = (i, j);
        while i < n && (j == m || a.raw(i) != b.raw(j)) && (j == m || rest[at(i + 1, j)] >= rest[at(i, j + 1)]) {
            i += 1;
        }
        while j < m && (i == n || a.raw(i) != b.raw(j)) && (i == n || rest[at(i, j + 1)] > rest[at(i + 1, j)]) {
            j += 1;
        }
        match found.last_mut().filter(|last| last[3] > 0 && line(last[3] - 1) == line(from.1)) {
            Some(last) => (last[1], last[3]) = (i, j),
            None => found.push([from.0, i, from.1, j]),
        }
    }
    let text = |sql: &Sql, from: usize, to: usize| if from < to { (sql.tokens[from].a, sql.tokens[to - 1].b) } else { (0, 0) };
    let build = |[a1, a2, b1, b2]: [usize; 4]| {
        let ((x, y), (u, v)) = (text(&a, a1, a2), text(&b, b1, b2));
        // nothing stands there now, so the old piece goes behind the token before
        let (u, v) = if b1 < b2 { (u, v) } else { [b.tokens.get(b1.wrapping_sub(1)).map_or(0, |t| t.b); 2].into() };
        Mutant {
            line: line(b1.min(m.max(1) - 1)),
            old: short(&new[u..v]),
            new: short(&old[x..y]),
            sql: format!("{} {} {}", &new[..u], &old[x..y], &new[v..]),
        }
    };
    found.into_iter().map(build).collect()
}

/// Plants the mistakes, and asks the tests that read the model and nothing that is made from it. What they do not always notice is asked
/// again where the other models are there that a test reads, and where the contents of the models before it come from the sources.
pub fn survey(engine: &mut Engine, project: &Project, node: usize, options: &Options, limit: usize) -> Res<Survey> {
    let mut lab = Lab::open(&mut *engine, project, &[node], options, false)?;
    let below = project.below(node);
    let asks = |t: &usize| {
        let test = &project.tests[*t];
        test.error && test.reads.contains(&node) && !test.reads.iter().any(|r| below.contains(r))
    };
    let inside = |lab: &Lab, t: usize| project.tests[t].reads.iter().all(|r| lab.inside(*r));
    let (here, elsewhere): (Vec<usize>, Vec<usize>) = (0..project.tests.len()).filter(asks).partition(|t| inside(&lab, *t));
    let mut survey = Survey { mutants: mutants(&lab.text(node), limit), ..Survey::default() };
    let mut traces = lab.planted(&survey.mutants, &(0..survey.mutants.len()).collect::<Vec<_>>(), &here)?;
    survey.same = traces.values().filter(|t| t.changed == 0).count();
    traces.retain(|_, t| t.changed > 0);
    let units = lab.units(&mut survey.unasked);
    for (m, trace) in traces.iter_mut().filter(|(_, t)| !t.quiet.is_empty()) {
        if units.iter().any(|unit| lab.refuses(unit, &survey.mutants[*m])) {
            trace.quiet.clear();
        }
    }
    let missed: Vec<usize> = traces.iter().filter(|(_, t)| !t.quiet.is_empty()).map(|(m, _)| *m).collect();
    let made_up = lab.inputs.iter().any(|n| project.nodes[*n].sql.is_ok());
    let mut best: BTreeMap<usize, Trace> = BTreeMap::new(); // with the other models
    if !missed.is_empty() && (made_up || !elsewhere.is_empty()) {
        drop(lab);
        let mut groups: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
        for t in elsewhere {
            let others = project.tests[t].reads.iter().copied().filter(|r| *r != node);
            groups.entry(others.chain([node]).collect()).or_default().push(t);
        }
        let share = (options.budget / groups.len().max(1) as u32).max(options.second * 2);
        let share = Options { budget: share, ..options.clone() };
        for (roots, tests) in groups {
            let mut ask = |whole: bool| {
                let mut lab = Lab::open(&mut *engine, project, &roots, &share, whole)?;
                let tests: Vec<usize> = here.iter().chain(&tests).copied().filter(|t| inside(&lab, *t)).collect();
                lab.planted(&survey.mutants, &missed, &tests)
            };
            match ask(made_up).or_else(|why| if made_up { ask(false) } else { Err(why) }) {
                Ok(more) => more.into_iter().for_each(|(m, trace)| {
                    if trace.changed > 0 && best.get(&m).is_none_or(|old| trace.share() < old.share()) {
                        best.insert(m, trace);
                    }
                }),
                Err(why) => survey.unasked.extend(tests.iter().map(|t| (project.tests[*t].name.clone(), why.clone()))),
            }
        }
        lab = match Lab::open(&mut *engine, project, &[node], options, made_up) {
            Err(why) if made_up => {
                survey.unsure = Some(why);
                Lab::open(&mut *engine, project, &[node], options, false)?
            }
            lab => lab?,
        };
        survey.databases = lab.fine().count();
        let here: Vec<usize> = here.into_iter().filter(|t| inside(&lab, *t)).collect();
        for (m, trace) in lab.planted(&survey.mutants, &missed, &here)? {
            if trace.changed > 0 {
                traces.insert(m, trace);
            } else if made_up && survey.unsure.is_none() && !best.contains_key(&m) {
                survey.distant += 1;
                traces.remove(&m);
            }
        }
    }
    let mut shown = vec![];
    for (m, trace) in traces {
        let share = best.get(&m).map_or(trace.share(), |other| other.share().min(trace.share()));
        if share == 0.0 {
            survey.noticed.push(m);
        } else if share <= 0.5 {
            survey.partly.push(m);
        } else {
            survey.silent.push(m);
            shown.push((m, trace.quiet));
        }
    }
    survey.examples = lab.examples(shown)?;
    Ok(survey)
}

fn short(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Lab<'_> {
    /// The pieces of a change that make no difference in any state: with one of them put back, the model gives the same rows. Two models
    /// that somebody only compares have no such pieces.
    pub fn idle(&mut self, before: usize) -> Res<Vec<Mutant>> {
        let model = self.table(self.model);
        let mut found = vec![];
        if self.project.nodes[before].own {
            return Ok(found);
        }
        // what the earlier version read under another name is no change here
        let now = |p: &usize| {
            self.project.nodes.iter().find(|n| Some(n.id.as_str()) == self.project.nodes[*p].id.strip_suffix(" before"))
        };
        let tables = self.project.nodes[before]
            .parents
            .iter()
            .filter_map(|p| Some((self.project.nodes[*p].tags.as_slice(), now(p)?.table.clone())));
        let old = Sql::new(&self.text(before)).redirect(&tables.collect::<Vec<_>>());
        let names =
            |lab: &mut Lab, table: &str| Ok::<_, String>(lab.columns(table)?.into_iter().map(|c| c.0).collect::<Vec<String>>());
        let ours = names(self, &model)?;
        for piece in pieces(&old, &self.text(self.model)) {
            let sql = self.lift(&piece.sql, Mode::Plain, "sin.worlds", 0, self.seen.len());
            let mut same = || {
                self.engine.ask(&format!("create or replace table sin.mutant as {sql}"))?;
                Ok::<_, String>(names(self, "sin.mutant")? == ours && self.different(&model, "sin.mutant")?.is_empty())
            };
            if same() == Ok(true) {
                found.push(piece);
            }
        }
        Ok(found)
    }

    /// Runs some of the mistakes on the states that are already there. What DuckDB does not take is no mistake that anybody could miss.
    fn planted(&mut self, all: &[Mutant], which: &[usize], tests: &[usize]) -> Res<BTreeMap<usize, Trace>> {
        let model = self.table(self.model);
        let mut usual: Vec<HashSet<u32>> = vec![];
        for t in tests {
            let asked = self.outcome(*t, &[])?;
            usual.push(asked.halts.into_iter().chain(asked.fails).collect());
        }
        let mut found = BTreeMap::new();
        let luck = self.unsteady(self.model)?;
        for m in which {
            let sql = self.lift(&all[*m].sql, Mode::Plain, "sin.worlds", 0, self.seen.len());
            let made = self.engine.ask(&format!("create or replace table sin.mutant as {sql}"));
            let Ok(mut quiet) = made.and_then(|_| self.different(&model, "sin.mutant")) else { continue };
            quiet.retain(|w| !luck.contains(w));
            let changed = quiet.len();
            for (t, usual) in tests.iter().zip(&usual) {
                if !quiet.is_empty() {
                    // dbt also says so when a test stops
                    let asked = self.outcome(*t, &[(self.model, "sin.mutant".into())]).unwrap_or_default();
                    let seen: HashSet<u32> = asked.halts.into_iter().chain(asked.fails).filter(|w| !usual.contains(w)).collect();
                    quiet.retain(|w| !seen.contains(w));
                }
            }
            found.insert(*m, Trace { changed, quiet });
        }
        Ok(found)
    }

    /// The unit tests of the model that pass as it is.
    fn units(&mut self, unasked: &mut Vec<(String, String)>) -> Vec<Rehearsal> {
        let own = (0..self.project.units.len()).filter(|u| self.project.units[*u].node == Some(self.model));
        let mut found = vec![];
        for u in own.collect::<Vec<_>>() {
            match self.rehearse(u) {
                Ok(unit) => found.push(unit),
                Err(why) => unasked.push((self.project.units[u].name.clone(), why)),
            }
        }
        found
    }

    /// Puts the rows of a unit test into the engine. A column that it does not mention is NULL, if it has room for that.
    fn rehearse(&mut self, u: usize) -> Res<Rehearsal> {
        let (unit, nodes) = (&self.project.units[u], &self.project.nodes);
        if let Some(why) = &unit.unfit {
            return Err(why.clone());
        }
        let mut tables = vec![];
        for p in &nodes[self.model].parents {
            let table = match unit.given.iter().find(|g| g.0 == *p) {
                Some((_, rows)) => {
                    let columns = nodes[*p].columns.as_ref().map_err(String::clone)?;
                    let table = format!("sin.given{u}_{p}");
                    self.engine.ask(&format!("create or replace table {table} as {}", written(rows, columns)?))?;
                    table
                }
                None if self.always.contains_key(p) => format!("sin.always{p}"),
                None => return Err(format!("it gives no rows to {}", nodes[*p].name)),
            };
            tables.push((*p, table));
        }
        let mut unit = Rehearsal { tables, expect: format!("sin.expect{u}"), columns: vec![] };
        self.perform(&self.text(self.model), &unit)?;
        let kinds = self.columns("sin.unit")?.into_iter();
        let own = |name: &str| nodes[self.model].columns.iter().flatten().find(|c| c.name.eq_ignore_ascii_case(name));
        let blank = |name: &str| own(name).and_then(|c| c.blank.clone());
        let mut kinds: Vec<Column> = kinds.map(|(name, kind)| Column { blank: blank(&name), name, kind }).collect();
        let rows = &self.project.units[u].expect;
        if let Value::Array(rows) = rows {
            let names: BTreeSet<String> =
                rows.iter().filter_map(Value::as_object).flat_map(|r| r.keys()).map(|k| k.to_ascii_lowercase()).collect();
            kinds.retain(|k| names.contains(&k.name));
        }
        self.engine.ask(&format!(
            "create or replace table {} as select 0 as {W}, _sin_q.* from ({}) _sin_q",
            unit.expect,
            written(rows, &kinds)?
        ))?;
        unit.columns = self.columns(&unit.expect)?.into_iter().map(|c| c.0).collect();
        if self.differing("sin.unit", &unit.expect, Some(&unit.columns))?.is_empty() {
            Ok(unit)
        } else {
            Err("it does not pass as it is".into())
        }
    }

    /// Runs SQL in the place of the model on the rows of a unit test.
    fn perform(&mut self, sql: &str, unit: &Rehearsal) -> Res<()> {
        let tables: Vec<(&[String], String)> =
            unit.tables.iter().map(|(p, table)| (self.project.nodes[*p].tags.as_slice(), table.clone())).collect();
        let sql = Sql::new(sql).redirect(&tables);
        self.engine.ask(&format!("create or replace table sin.unit as select 0 as {W}, _sin_q.* from ({sql}\n) _sin_q")).map(drop)
    }

    /// Does the unit test fail because of the mistake?
    fn refuses(&mut self, unit: &Rehearsal, mistake: &Mutant) -> bool {
        let done = self.perform(&mistake.sql, unit).and_then(|_| self.differing("sin.unit", &unit.expect, Some(&unit.columns)));
        !done.is_ok_and(|worlds| worlds.is_empty())
    }

    /// The fewest states that show all of these mistakes, near ones first.
    fn examples(&mut self, mut shown: Vec<(usize, Vec<u32>)>) -> Res<Vec<Example>> {
        let mut examples = vec![];
        let shaky = !self.unsteady(self.model)?.is_empty();
        let mut tries = 40;
        // many rows are only shown where a few of them say nothing
        for (_, worlds) in &mut shown {
            if !worlds.iter().all(|w| self.space.crowded(*w)) {
                worlds.retain(|w| !self.space.crowded(*w));
            }
        }
        while !shown.is_empty() {
            let mut votes = vec![0usize; self.seen.len()];
            shown.iter().for_each(|(_, bad)| bad.iter().for_each(|w| votes[*w as usize] += 1));
            // of those that show as many of them with as few rows, the one that looks most like an ordinary day
            let worth = |w: &usize| (std::cmp::Reverse(votes[*w]), self.space.states[*w].len());
            let first = (0..votes.len()).min_by_key(worth).unwrap();
            let equals = (first..votes.len()).filter(|w| worth(w) == worth(&first));
            let best = equals.min_by_key(|w| self.space.unusual(&self.space.states[*w])).unwrap() as u32;
            self.alone(best, Mode::Plain)?;
            let result = self.result(self.model, &self.single(self.model), best)?;
            // what comes out by luck is no good example if there is another one
            let luck =
                shaky && (self.result(self.model, &self.table(self.model), best)?.rows != result.rows || !self.settled(best)?);
            let mut here = shown.iter().filter(|(_, bad)| bad.contains(&best));
            if luck && tries > 0 && here.clone().all(|(_, bad)| bad.len() > 1) {
                tries -= 1;
                shown.iter_mut().for_each(|(_, bad)| bad.retain(|w| *w != best));
                continue;
            }
            let shows = here.by_ref().map(|(m, _)| *m).collect();
            examples.push(Example { tables: self.given(best)?, result, shows, luck });
            shown.retain(|(_, bad)| !bad.contains(&best));
        }
        Ok(examples)
    }

    /// What the model itself reads in one state.
    pub fn given(&mut self, world: u32) -> Res<Vec<Grid>> {
        let mut tables = self.grids(world);
        for (t, grid) in tables.iter_mut().enumerate() {
            for c in 0..grid.columns.len() {
                // what the model copies belongs to a unit test, but there is nothing to see in it
                if self.origin.passed.contains(&(t, c)) && !std::mem::replace(&mut grid.columns[c].1, true) {
                    grid.aside.insert(c);
                }
                // a struct, a map or a list as DuckDB writes it, because that is what it reads
                let kind = &self.space.tables[t].columns[c].kind;
                if (nested(kind) || element(kind).is_some()) && !grid.rows.is_empty() {
                    let cells: Vec<String> = grid.rows.iter().map(|r| format!("({})::varchar", literal(&r[c], kind))).collect();
                    let texts = self.engine.ask(&format!("select unnest([{}]) as text", cells.join(", ")))?;
                    for (row, text) in grid.rows.iter_mut().zip(texts) {
                        row[c] = text["text"].as_str().map(str::to_string);
                    }
                }
            }
            grid.rows = sorted(std::mem::take(&mut grid.rows));
        }
        let mut grids: Vec<(usize, Grid)> = self.inputs.clone().into_iter().zip(tables).collect();
        let parents = self.project.nodes[self.model].parents.clone();
        for v in self.views.clone().into_iter().filter(|v| parents.contains(v)) {
            grids.push((v, self.result(v, &self.single(v), world)?));
        }
        Ok(grids.into_iter().filter(|(n, _)| parents.contains(n)).map(|(_, grid)| grid).collect())
    }
}

/// Rows that somebody wrote down as SQL with these columns and types.
fn written(rows: &Value, columns: &[Column]) -> Res<String> {
    let rows = match rows {
        Value::String(sql) => return Ok(format!("select * from ({})", sql.trim().trim_end_matches(';'))),
        Value::Array(rows) => rows,
        _ => return Err("its rows are not known".into()),
    };
    let mut found = vec![];
    for row in rows {
        let row: BTreeMap<String, &Value> =
            row.as_object().into_iter().flatten().map(|(k, v)| (k.to_ascii_lowercase(), v)).collect();
        if let Some(name) = row.keys().find(|k| !columns.iter().any(|c| c.name.eq_ignore_ascii_case(k))) {
            return Err(format!("nobody knows a column {name}"));
        }
        let cell = |Column { name, kind, blank }: &Column| {
            let value = match row.get(&name.to_ascii_lowercase()) {
                None | Some(Value::Null) => None,
                Some(Value::String(text)) => Some(text.clone()),
                Some(other) => Some(other.to_string()),
            };
            let cell = match (value, blank) {
                (None, Some(blank)) => format!("({blank})::{kind}"),
                (value, _) => literal(&value, kind),
            };
            format!("{cell} as {}", quote(name))
        };
        found.push(format!(
            "select {}",
            if columns.is_empty() { "1 as one".into() } else { columns.iter().map(cell).collect::<Vec<_>>().join(", ") }
        ));
    }
    if found.is_empty() {
        let none = columns.iter().map(|c| format!("null::{} as {}", c.kind, quote(&c.name))).collect::<Vec<_>>();
        found.push(format!("select {} where false", if none.is_empty() { "1 as one".into() } else { none.join(", ") }));
    }
    Ok(found.join(" union all "))
}
