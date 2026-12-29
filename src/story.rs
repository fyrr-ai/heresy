//! Examples: the rows of a small database, what happened to them in words, and only the columns that it is about.
use crate::check::About;
use crate::engine::Res;
use crate::lab::{Lab, W};
use crate::needs::Need;
use crate::origin::{Col, Note};
use crate::project::Promise;
use crate::space::Step;
use crate::sql::Sql;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// So many columns fit into a line.
const WIDE: usize = 6;
/// The rank of columns that an example has nothing to do with.
const REST: u8 = 3;
/// So many rows of a table are printed.
pub const ROWS: usize = 8;

type Row = Vec<Option<String>>;

/// The rows of a table; the flag says which columns matter.
pub struct Grid {
    pub name: String,
    pub columns: Vec<(String, bool)>,
    pub rows: Vec<Row>,
    pub aside: BTreeSet<usize>, // columns that matter, but the example is not about them, so they are not printed
}

/// How an ordinary day turns into one that breaks a promise.
pub struct Story {
    pub world: u32,
    pub steps: Vec<String>,
    pub end: Vec<Grid>,
    pub result: Grid,
    pub other: Option<Grid>, // the second of two results that should be the same
    pub luck: bool,          // or it is what another order of the rows gives, and nobody asked for that
    pub many: bool,          // it takes many rows
    pub parts: bool,         // for the second result, the last part of a `union all` came first
}

/// The columns that an example is about: those of the model, by name, and those of the tables that are made up.
pub struct Focus {
    ours: HashSet<String>,
    theirs: BTreeSet<Col>,
    keys: BTreeSet<Col>,    // what tells the rows of a table apart
    odd: BTreeMap<Col, u8>, // these decide something, and they are not as on most days: 1 if they say which rows are taken
}

pub fn shown(value: Option<&str>) -> &str {
    match value {
        None => "NULL",
        Some("") => "''",
        Some(value) => value.trim_end_matches(" 00:00:00"),
    }
}

/// In a list, a struct or a map as well.
fn endless(value: &Option<String>) -> bool {
    let parts = |v: &str| v.split(['[', ']', '{', '}', '=', ',', ' ']).any(|part| ["inf", "-inf", "nan"].contains(&part));
    value.as_deref().is_some_and(parts)
}

/// In the order in which people read them: 9 stands before 10.
pub fn sorted(mut rows: Vec<Row>) -> Vec<Row> {
    let number = |v: &Option<String>| v.as_deref().and_then(|v| v.parse::<f64>().ok());
    let one = |a: &Option<String>, b: &Option<String>| {
        let (x, y) = (number(a), number(b));
        x.is_none().cmp(&y.is_none()).then(x.unwrap_or(0.0).total_cmp(&y.unwrap_or(0.0))).then_with(|| a.cmp(b))
    };
    rows.sort_by(|a, b| a.iter().zip(b).map(|(a, b)| one(a, b)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal));
    rows
}

impl Grid {
    /// The rows that another table does not have; a row that is there twice has to be there twice.
    pub fn without(&self, other: &Grid) -> Vec<&Row> {
        let mut rest: Vec<&Row> = other.rows.iter().collect();
        self.rows.iter().filter(|row| rest.iter().position(|r| r == row).map(|i| rest.swap_remove(i)).is_none()).collect()
    }

    /// The columns in which two results differ; none if only the number of rows does.
    pub fn unlike(&self, other: &Grid) -> HashSet<String> {
        let place = |name: &str| other.columns.iter().position(|c| c.0.eq_ignore_ascii_case(name));
        let columns: Vec<(usize, usize)> = self.columns.iter().enumerate().filter_map(|(i, c)| Some((i, place(&c.0)?))).collect();
        let pairs = self.without(other).into_iter().zip(other.without(self));
        pairs
            .flat_map(|(a, b)| {
                columns
                    .iter()
                    .filter(|(i, k)| a[*i] != b[*k])
                    .map(|(i, _)| self.columns[*i].0.to_ascii_lowercase())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Puts some of the rows before the others.
    fn first(&mut self, those: &[bool]) {
        let (first, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.rows).into_iter().zip(those).partition(|(_, first)| **first);
        self.rows = first.into_iter().chain(rest).map(|(row, _)| row).collect();
    }

    /// Leaves only the columns with these names.
    pub fn keep(&mut self, names: &[String]) {
        let stay: Vec<bool> = self.columns.iter().map(|c| names.contains(&c.0.to_ascii_lowercase())).collect();
        let of = |i: usize| stay[i];
        self.columns = std::mem::take(&mut self.columns).into_iter().enumerate().filter(|c| of(c.0)).map(|c| c.1).collect();
        for row in &mut self.rows {
            *row = std::mem::take(row).into_iter().enumerate().filter(|c| of(c.0)).map(|c| c.1).collect();
        }
    }

    /// Puts aside what the example is least about, if there is too much for a line.
    pub fn narrow(&mut self, rank: impl Fn(usize, &str) -> u8) {
        let mut all: Vec<usize> = (0..self.columns.len()).filter(|c| self.columns[*c].1).collect();
        if all.len() > WIDE {
            let rank = |c: &usize| rank(*c, &self.columns[*c].0.to_ascii_lowercase());
            all.sort_by_key(rank);
            // at least a few, to see what kind of row it is
            let clear = all.iter().filter(|c| rank(c) < REST).count().clamp(4, WIDE);
            self.aside = all.split_off(clear).into_iter().collect();
        }
    }
}

impl Focus {
    pub fn on(&self, results: &mut [&mut Grid], tables: &mut [Grid]) {
        results.iter_mut().for_each(|g| g.narrow(|_, name| if self.ours.contains(name) { 0 } else { REST }));
        // what is shown of one result is shown of the other as well
        let there = |g: &Grid| {
            g.columns
                .iter()
                .enumerate()
                .filter(|(i, c)| c.1 && !g.aside.contains(i))
                .map(|(_, c)| c.0.to_ascii_lowercase())
                .collect::<Vec<_>>()
        };
        let there: HashSet<String> = results.iter().flat_map(|g| there(g)).collect();
        for g in results.iter_mut() {
            let columns = &g.columns;
            g.aside.retain(|i| !there.contains(&columns[*i].0.to_ascii_lowercase()));
        }
        for (t, grid) in tables.iter_mut().enumerate() {
            let several = grid.rows.len() > 1;
            grid.narrow(|c, _| match (t, c) {
                c if self.theirs.contains(&c) || several && self.keys.contains(&c) => 0,
                c => self.odd.get(&c).copied().unwrap_or(if self.keys.contains(&c) { 2 } else { REST }),
            });
        }
    }
}

/// The names in a text of SQL.
fn names(text: &str) -> HashSet<String> {
    let sql = Sql::new(text);
    (0..sql.tokens.len()).filter(|i| sql.name(*i)).map(|i| sql.low(i)).chain([text.to_ascii_lowercase()]).collect()
}

/// Where two JSON texts differ: the way to the field, what it was and what it is.
fn fields(way: &str, a: Option<&Value>, b: Option<&Value>, found: &mut Vec<(String, String, String)>) {
    let text = |v: Option<&Value>| v.map_or("missing".into(), |v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
    match (a, b) {
        _ if a == b => {}
        (Some(Value::Object(x)), Some(Value::Object(y))) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter().for_each(|k| fields(&format!("{way}.{k}"), x.get(k), y.get(k), found));
        }
        (Some(Value::Array(x)), Some(Value::Array(y))) if x.len() == y.len() => {
            (0..x.len()).for_each(|i| fields(&format!("{way}[{i}]"), x.get(i), y.get(i), found))
        }
        _ => found.push((way.to_string(), text(a), text(b))),
    }
}

/// A row that arrives and then changes is told as it is in the end.
fn folded(steps: impl Iterator<Item = Step>) -> Vec<Step> {
    let mut told: Vec<Step> = vec![];
    for step in steps {
        let Step::Change { from, to } = step else {
            told.push(step);
            continue;
        };
        let new = |s: &Step| matches!(s, Step::Arrive { row, .. } | Step::Follow { row, .. } | Step::Change { to: row, .. } if *row == from);
        let Some(at) = told.iter().rposition(new) else {
            told.push(step);
            continue;
        };
        if let Step::Arrive { row, .. } | Step::Follow { row, .. } | Step::Change { to: row, .. } = &mut told[at] {
            *row = to;
        }
        for later in &mut told[at + 1..] {
            if let Step::Arrive { like, .. } = later {
                *like = like.map(|l| if l == from { to } else { l });
            }
        }
        told.retain(|s| !matches!(s, Step::Change { from, to } if from == to));
    }
    told
}

impl Lab<'_> {
    /// The columns that a test asks about.
    fn asked(&self, test: usize) -> HashSet<String> {
        let test = &self.project.tests[test];
        match &test.promise {
            Some(promise) => promise.texts().into_iter().map(str::to_ascii_lowercase).collect(),
            None => names(&test.sql),
        }
    }

    /// What is wrong in the result, what tells its rows apart, what the promises talk about, and everything that these come from.
    pub fn focus(&self, wrong: HashSet<String>, needs: &[Need], worlds: &[u32]) -> Focus {
        let mut ours = wrong;
        let keys = self
            .project
            .tests
            .iter()
            .filter(|t| t.node == Some(self.model))
            .filter_map(|t| t.promise.as_ref())
            .filter(|p| matches!(p, Promise::Unique { .. }));
        ours.extend(keys.flat_map(|p| p.texts().into_iter().map(str::to_ascii_lowercase)));
        let mut keys: BTreeSet<Col> = BTreeSet::new();
        let mut theirs: BTreeSet<Col> =
            ours.iter().filter_map(|c| self.origin.column(self.model, c)).flat_map(|t| t.from.iter().copied()).collect();
        for (t, table) in self.space.tables.iter().enumerate() {
            let about = needs.iter().filter(|(node, p)| *node == table.node || p.other() == Some(table.node));
            let words: HashSet<String> = about.flat_map(|(_, p)| p.texts()).flat_map(names).collect();
            theirs.extend(
                (0..table.columns.len())
                    .filter(|c| table.columns[*c].shared || words.contains(&table.columns[*c].name))
                    .map(|c| (t, c)),
            );
            keys.extend(self.space.keys(t).into_iter().map(|c| (t, c)));
        }
        let odd = |(t, row): &(u8, u32)| {
            let row = &self.space.tables[*t as usize].rows[*row as usize];
            let all = (0..row.len()).filter(|c| row[*c] != 0).map(|c| (*t as usize, c));
            all.filter(|c| self.origin.watched.contains(c)).collect::<Vec<Col>>()
        };
        let clauses = self.origin.notes.iter().filter_map(|n| if let Note::Clause(all) = &n.note { Some(all) } else { None });
        let taken: BTreeSet<Col> = clauses.flatten().flat_map(|term| term.from.iter().copied()).collect();
        let odd = worlds.iter().flat_map(|w| &self.space.states[*w as usize]).flat_map(odd);
        let odd = odd.map(|c| (c, if taken.contains(&c) { 1 } else { 2 })).collect();
        Focus { ours, theirs, keys, odd }
    }

    /// Which rows of a result it is about, as far as they can be told from the others.
    fn guilty(&self, about: &About, grid: &Grid, other: Option<&Grid>) -> Vec<bool> {
        let at = |name: &str| grid.columns.iter().position(|c| c.0.eq_ignore_ascii_case(name));
        let each = |guilty: &dyn Fn(&Row) -> bool| grid.rows.iter().map(guilty).collect();
        let promise = if let About::Test(t) = about { self.project.tests[*t].promise.as_ref() } else { None };
        match (promise, other) {
            (Some(Promise::NotNull { column }), _) => each(&|row| at(column).is_some_and(|c| row[c].is_none())),
            (Some(Promise::Accepted { column, values }), _) => {
                each(&|row| at(column).and_then(|c| row[c].as_ref()).is_some_and(|value| !values.contains(value)))
            }
            (Some(Promise::Unique { columns, .. }), _) => {
                let columns: Vec<usize> = columns.iter().filter_map(|c| at(c)).collect();
                let same = |a: &Row, b: &Row| columns.iter().all(|c| a[*c] == b[*c]);
                each(&|row| grid.rows.iter().filter(|other| same(row, other)).count() > 1)
            }
            (_, Some(other)) => {
                let apart = grid.without(other);
                each(&|row| apart.iter().any(|one| std::ptr::eq(*one, row)))
            }
            _ => each(&|row| matches!(about, About::Finite) && row.iter().any(endless)),
        }
    }

    /// The rows of the input tables in one state.
    pub fn grids(&self, world: u32) -> Vec<Grid> {
        let grid = |(t, table): (usize, &crate::space::Table)| {
            let keys = self.space.keys(t);
            let rows = self.space.states[world as usize].iter().filter(|p| p.0 as usize == t);
            Grid {
                name: self.project.nodes[table.node].name.clone(),
                columns: table
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(c, column)| {
                        let shown = column.live || column.echo.is_some() || column.twin != c || keys.contains(&c);
                        (column.name.clone(), shown)
                    })
                    .collect(),
                rows: rows.map(|p| (0..table.columns.len()).map(|c| table.text(p.1, c).map(str::to_string)).collect()).collect(),
                aside: BTreeSet::new(),
            }
        };
        self.space.tables.iter().enumerate().map(grid).collect()
    }

    /// The rows of a model in one state, as text, or the first ones if there are very many.
    pub fn result(&mut self, node: usize, table: &str, world: u32) -> Res<Grid> {
        self.rows(node, table, world, 500)
    }

    pub fn rows(&mut self, node: usize, table: &str, world: u32, most: usize) -> Res<Grid> {
        let columns =
            self.engine.ask(&format!("select column_name as name from (describe {table}) where column_name <> '{W}'"))?;
        let columns: Vec<(String, bool)> = columns.iter().filter_map(|c| Some((c["name"].as_str()?.to_string(), true))).collect();
        let rows = self.engine.ask(&format!(
            "select columns(* exclude ({W}))::varchar from {table} where {W} = {world} order by all limit {most}"
        ))?;
        let rows = rows
            .iter()
            .map(|r| columns.iter().map(|(c, _)| r.get(c).and_then(Value::as_str).map(str::to_string)).collect())
            .collect();
        Ok(Grid { name: self.project.nodes[node].name.clone(), columns, rows: sorted(rows), aside: BTreeSet::new() })
    }

    /// One step in words.
    pub fn told(&self, step: Step, focus: &Focus) -> String {
        let name = |t: u8| &self.project.nodes[self.space.tables[t as usize].node].name;
        // what is another value in the second row, with both values; the rest is not told if there is much of it
        let differ = |t: u8, a: u32, b: u32| {
            let table = &self.space.tables[t as usize];
            let mut found: Vec<(u8, usize, (String, String, String))> = vec![];
            for (c, column) in table.columns.iter().enumerate() {
                let (old, new) = (table.text(a, c), table.text(b, c));
                let place = (t as usize, c);
                let about = [&focus.theirs, &focus.keys].iter().any(|those| those.contains(&place));
                let rank = if about { 0 } else { focus.odd.get(&place).copied().unwrap_or(REST) };
                let mut inside = vec![];
                if let (Some(Ok(x @ (Value::Object(_) | Value::Array(_)))), Some(Ok(y))) =
                    (old.map(serde_json::from_str::<Value>), new.map(serde_json::from_str::<Value>))
                {
                    fields(&column.name, Some(&x), Some(&y), &mut inside);
                } else if old != new {
                    inside.push((column.name.clone(), shown(old).to_string(), shown(new).to_string()));
                }
                found.extend(inside.into_iter().map(|one| (rank, c, one)));
            }
            let all = found.len();
            if all > 4 && found.iter().any(|f| f.0 < REST) {
                found.retain(|f| f.0 < REST);
            }
            found.sort_by_key(|f| f.0);
            found.truncate(WIDE);
            found.sort_by_key(|f| f.1);
            let more = if found.len() < all { ", …" } else { "" };
            (found.into_iter().map(|f| f.2).collect::<Vec<_>>(), more)
        };
        match step {
            Step::Start | Step::Together => "nothing happens".into(),
            Step::Gone { row } => format!("a row of {} is gone", name(row.0)),
            Step::Crowd { table, rows } => format!("{rows} more rows arrive in {}", table.map_or("each table", |t| name(t))),
            Step::Arrive { row, like: None } => format!("a first row arrives in {}", name(row.0)),
            Step::Arrive { row, like: Some(old) } => {
                let (new, more) = differ(row.0, old.1, row.1);
                let new: Vec<String> = new.into_iter().map(|(c, _, b)| format!("{c} {b}")).collect();
                if new.is_empty() {
                    format!("the same row arrives in {} once more", name(row.0))
                } else {
                    format!("another row arrives in {}: {}{more}", name(row.0), new.join(", "))
                }
            }
            Step::Follow { ended, row } => {
                let (new, more) = differ(row.0, ended.1, row.1);
                let new: Vec<String> = new.into_iter().map(|(c, _, b)| format!("{c} {b}")).collect();
                format!("in {}, a version ends and another one starts: {}{more}", name(row.0), new.join(", "))
            }
            Step::Change { from, to } | Step::Alike { from, to } => {
                let (new, more) = differ(from.0, from.1, to.1);
                let new: Vec<String> = new.into_iter().map(|(c, a, b)| format!("{c} is {b} instead of {a}")).collect();
                let all = if matches!(step, Step::Alike { .. }) { "every row of " } else { "" };
                format!("in {all}{}, {}{more}", name(from.0), new.join(", "))
            }
        }
    }

    pub fn tell(&mut self, world: u32, model: &str, other: Option<(usize, String)>, about: &About, needs: &[Need]) -> Res<Story> {
        let mut result = self.result(self.model, model, world)?;
        let mut other = other.map(|(node, table)| self.result(node, &table, world)).transpose()?;
        let wrong: HashSet<String> = match about {
            About::Test(t) => self.asked(*t),
            About::Columns(columns) => columns.names().cloned().collect(),
            About::Once(sums) => sums.twice.columns.iter().cloned().collect(),
            _ => other.iter().flat_map(|other| result.unlike(other)).collect(),
        };
        let guilty =
            [Some(self.guilty(about, &result, other.as_ref())), other.as_ref().map(|o| self.guilty(about, o, Some(&result)))];
        for (grid, guilty) in [Some(&mut result), other.as_mut()].into_iter().zip(guilty) {
            grid.zip(guilty).into_iter().filter(|(_, guilty)| guilty.len() > ROWS).for_each(|(grid, guilty)| grid.first(&guilty));
        }
        let odd = result
            .columns
            .iter()
            .enumerate()
            .filter(|(c, _)| matches!(about, About::Finite) && result.rows.iter().any(|r| endless(&r[*c])))
            .map(|(_, c)| c.0.to_ascii_lowercase());
        let focus = self.focus(wrong.into_iter().chain(odd.collect::<Vec<_>>()).collect(), needs, &[world]);
        let trace = self.space.trace(world);
        let taken = |w: &u32| match self.space.steps[*w as usize] {
            (from, Step::Together) => self.steps_between(&self.space.states[from as usize], &self.space.states[*w as usize]),
            (_, step) => vec![step],
        };
        let steps = folded(trace[1..].iter().flat_map(taken));
        let steps: Vec<String> = steps.into_iter().map(|step| self.told(step, &focus)).collect();
        let mut end = self.grids(world);
        let many = self.space.crowded(world);
        if many {
            end.iter_mut().for_each(|g| g.rows = sorted(std::mem::take(&mut g.rows)));
        }
        focus.on(&mut [Some(&mut result), other.as_mut()].into_iter().flatten().collect::<Vec<_>>(), &mut end);
        Ok(Story { world, steps, end, result, other, luck: false, many, parts: false })
    }
}
