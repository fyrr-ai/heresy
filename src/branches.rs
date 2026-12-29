//! Every branch. A `case` with many conditions can hide one that is true only if five columns have certain values at once, and single steps
//! hardly ever lead there. So the conditions are tried on many rows, for which no model has to run, and the rows that take a branch with the
//! fewest changes become databases. So do rows that a test looks for, and rows about which two versions say something different.
use crate::engine::Res;
use crate::lab::{Lab, Mode, W};
use crate::mutate::plain;
use crate::origin::{Col, column_name, columns_of, gathers, sides};
use crate::space::{Luck, Move, Space, Step};
use crate::sql::{Sql, quote};
use crate::tree::Tree;
use crate::values::{gather, literal, written};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

/// So many rows are drawn for each question.
const LOTS: usize = 10_000;

/// Where two versions differ on the way only, the search goes on from so many of the nearest databases and so many others, with so many of
/// the things that can happen next.
const NEAR: usize = 10;
const LOT: usize = 30;
const NEXT: usize = 150;

/// A piece of the SQL of a model: its line and what it says.
pub struct Place {
    pub node: usize,
    pub line: usize,
    pub text: String,
}

/// Something that can be asked about a row.
struct Question<'v> {
    sql: String,
    from: Vec<Col>,             // the columns that decide it
    keep: usize,                // so many rows for each answer that is not NULL
    days: usize,                // and so many of the ordinary days to start from
    wishes: Vec<Vec<&'v Tree>>, // conditions that have to be true together somewhere in it
}

/// The values of a column with which a condition is true, by their places.
type Fits = HashMap<String, (Col, BTreeSet<u8>)>;

impl Lab<'_> {
    /// Adds such databases as long as there is room for more states.
    pub fn branches(&mut self, room: usize) {
        let end = self.space.states.len() + room;
        let differ = self.other.map_or(vec![], |other| {
            let roots = [other, self.model];
            self.origin.differences(&sides(self.project, &self.views, roots), roots)
        });
        let ways: Vec<Tree> = self.origin.branches().cloned().collect();
        let aims = self.origin.aims.clone();
        // for a difference and for a test, only one answer is of interest
        let one = |e: &str| format!("nullif({e}, false)");
        let asked: Vec<(&Tree, usize, usize)> = (differ.iter().map(|e| (e, 40, 3)))
            .chain(aims.iter().map(|e| (e, 20, 2)))
            .chain(ways.iter().map(|e| (e, 4, 1)))
            .filter(|a| !gathers(a.0)) // DuckDB adds up nothing inside of `try`
            .collect();
        let texts = written(self.engine, &asked.iter().map(|a| a.0).collect::<Vec<_>>());
        let (mut questions, mut seen): (Vec<Question>, HashSet<String>) = (vec![], HashSet::new());
        for ((e, keep, days), sql) in asked.into_iter().zip(texts).filter_map(|(a, sql)| Some((a, sql?))) {
            let from: Vec<Col> = columns_of(e).into_iter().collect();
            if !from.is_empty() && from.iter().all(|c| c.0 < self.inputs.len()) && seen.insert(sql.clone()) {
                let mut wishes = vec![];
                together(e, &mut wishes);
                questions.push(Question { sql: if days > 1 { one(&sql) } else { sql }, from, keep, days, wishes });
            }
        }
        let fits = self.fits(questions.iter().flat_map(|q| &q.wishes).flatten().copied());
        let starts: Vec<u32> =
            (0..self.space.states.len() as u32).filter(|s| self.space.depth[*s as usize] == 0).take(3).collect();
        // where a test on the way may not let a row through, others have to take its place
        let more = if self.space.tables.iter().any(|t| !t.habits.is_empty()) { 4 } else { 1 };
        for (i, start) in starts.into_iter().enumerate() {
            let mut rows = vec![];
            let asked = questions.iter().enumerate().filter(|(_, q)| i < q.days);
            let all: Vec<String> = asked.map(|(k, q)| self.lots(k, q, &fits, start, more)).collect();
            gather(self.engine, &all, &mut rows);
            rows.sort_by_key(|r| (r["k"].as_u64(), r["r"].as_u64()));
            let mut found: HashMap<(u64, String), usize> = HashMap::new();
            for row in rows {
                let k = row["k"].as_u64().unwrap_or_default();
                let question = &questions[k as usize];
                let found = found.entry((k, row["b"].to_string())).or_default();
                if *found >= question.keep {
                    continue;
                }
                let places = row["p"].as_array().into_iter().flatten().map(|p| p.as_u64().map(|p| p as u8));
                let at = self.walk(start, question.from.iter().copied().zip(places).filter_map(|(c, p)| Some((c, p?))).collect());
                *found += usize::from(more == 1 || self.space.likely(&self.space.states[at as usize]));
                if self.space.states.len() >= end {
                    return;
                }
            }
        }
    }

    /// Two versions can give the same everywhere although one of the `with` differs already, and what it says gets lost on the way. From
    /// there one more step may bring it to light. Adds such databases, if one of the `with` differs in any from this number on.
    pub fn follow(&mut self, other: usize, first: usize) -> Res<bool> {
        let (from, mut worlds) = (self.space.states.len(), vec![]);
        let [ours, theirs] = [self.model, other].map(|n| Sql::new(&self.sql[&n]).steps());
        for (name, ours) in ours.iter().rev() {
            let Some((_, theirs)) = theirs.iter().find(|step| step.0 == *name) else { continue };
            if ours == theirs {
                break;
            }
            for (table, sql) in [("ours", ours), ("theirs", theirs)] {
                let sql = self.lift(sql, Mode::Plain, "sin.worlds", first, from);
                self.engine.ask(&format!("create or replace table sin.{table} as {sql}"))?;
            }
            worlds = self.different("sin.ours", "sin.theirs")?;
            worlds.retain(|w| !self.space.crowded(*w));
            if !worlds.is_empty() {
                break;
            }
        }
        // the nearest ones, and others by lot
        worlds.sort_by_key(|w| (self.space.depth[*w as usize], self.space.states[*w as usize].len(), *w));
        let mut luck = Luck(11);
        for i in 0..worlds.len().min(NEAR + LOT) {
            let world = worlds.remove(if i < NEAR { 0 } else { luck.pick(worlds.len()) });
            let state = self.space.states[world as usize].clone();
            for one in self.space.some(&state, &mut luck, NEXT) {
                if let Some((next, step)) = self.space.make(&state, one) {
                    self.space.add(next, world, step, self.space.further(world));
                }
            }
        }
        let more = self.space.states.len() > from;
        if more {
            self.more(from)?;
        }
        Ok(more)
    }

    /// The conditions after `when`, `if` and `filter` in the SQL of a model that make no difference in any database: it gives the same
    /// without them. The rows of the tables show quickly which ones are worth such a trial.
    pub fn untaken(&mut self, node: usize, time: Duration) -> Res<Vec<Place>> {
        let until = self.engine.worked() + time;
        let all: Vec<(Vec<Tree>, Vec<usize>)> = self.origin.branches_of(node).map(|(e, p)| (e.clone(), p.clone())).collect();
        let ways: Vec<(usize, &Tree)> = all.iter().enumerate().flat_map(|(i, a)| a.0.iter().map(move |e| (i, e))).collect();
        let texts = written(self.engine, &ways.iter().map(|w| w.1).collect::<Vec<_>>());
        let mut asked: Vec<String> = vec![];
        for ((i, e), sql) in ways.iter().zip(texts) {
            let from = columns_of(e);
            let known = !from.is_empty() && !gathers(e) && from.iter().all(|c| c.0 < self.inputs.len());
            let Some(sql) = sql.filter(|_| known) else { continue };
            let mut rows = String::new();
            for (n, t) in from.iter().map(|c| c.0).collect::<BTreeSet<usize>>().into_iter().enumerate() {
                let columns: Vec<&Col> = from.iter().filter(|c| c.0 == t).collect();
                let named = |c: &&Col| format!(", {} as {}", quote(&self.space.tables[t].columns[c.1].name), column_name(**c));
                rows += &format!(
                    "{}(select {W}{} from {}) _sin_r{t}{}",
                    if n > 0 { " join " } else { "" },
                    columns.iter().map(named).collect::<String>(),
                    self.table(self.inputs[t]),
                    if n > 0 { format!(" using ({W})") } else { String::new() }
                );
            }
            asked.push(format!("select {i} as k, list(distinct b) as b from (select try({sql}) as b from {rows})"));
        }
        let mut rows = vec![];
        gather(self.engine, &asked, &mut rows);
        let mut taken: HashSet<(usize, usize)> = HashSet::new();
        for row in &rows {
            let numbers = row["b"].as_array().into_iter().flatten().filter_map(Value::as_u64);
            taken.extend(numbers.map(|n| (row["k"].as_u64().unwrap_or_default() as usize, n as usize)));
        }
        // the other version may read no data at all
        let Some(parsed) = self.origin.parsed.get(&node) else { return Ok(vec![]) };
        let text = self.text(node);
        let (sql, whole) = (Sql::new(&text), Sql::new(parsed));
        let conditions = whole.conditions();
        // the innermost one around this place
        let around = |at: usize| {
            let holds = |c: &&(usize, (usize, usize))| whole.tokens[c.1.0].a <= at && at < whole.tokens[c.1.1 - 1].b;
            conditions.iter().copied().enumerate().filter(|c| holds(&c)).max_by_key(|c| c.1.0).map(|c| c.0)
        };
        let doubtful = all.iter().enumerate().flat_map(|(i, a)| a.1.iter().enumerate().map(move |(n, at)| ((i, n + 1), *at)));
        let doubtful: BTreeSet<usize> =
            doubtful.filter(|(way, _)| !taken.contains(way)).filter_map(|(_, at)| around(at)).collect();
        let places = sql.conditions();
        let places = doubtful.into_iter().filter_map(|k| places.get(k)).map(|p| (sql.tokens[p.0].a, sql.tokens[p.1 - 1].b));
        // all at once, and the halves only if that changes anything
        let (model, mut groups, mut found) = (self.table(node), vec![places.collect::<Vec<_>>()], vec![]);
        while let Some(mut group) = groups.pop().filter(|g| !g.is_empty() && self.engine.worked() < until) {
            let within = |a: &(usize, usize), b: &(usize, usize)| a != b && b.0 <= a.0 && a.1 <= b.1;
            let outer = group.iter().filter(|a| !group.iter().any(|b| within(a, b)));
            let without = sql.replace(outer.map(|(a, b)| (*a, *b, "null".to_string())).collect());
            let without = self.lift(&without, Mode::Plain, "sin.worlds", 0, self.seen.len());
            let made = self.engine.ask(&format!("create or replace table sin.mutant as {without}"));
            if made.is_ok() && self.different(&model, "sin.mutant")?.is_empty() {
                found.extend(group);
            } else if group.len() > 1 {
                let rest = group.split_off(group.len() / 2);
                groups.extend([rest, group]);
            }
        }
        let line = |a: usize| text[..a].matches('\n').count() + 1;
        let place = |(a, b): (usize, usize)| Place { node, line: line(a), text: plain(&text[a..b]) };
        Ok(found.into_iter().map(place).collect())
    }

    /// Which values make each condition true that is about one column?
    fn fits<'v>(&mut self, all: impl Iterator<Item = &'v Tree>) -> Fits {
        let mut conditions: BTreeMap<String, (&Tree, Col)> = BTreeMap::new();
        for e in all {
            if let [c] = columns_of(e).into_iter().collect::<Vec<Col>>()[..] {
                conditions.insert(e.to_string(), (e, c));
            }
        }
        let texts = written(self.engine, &conditions.values().map(|c| c.0).collect::<Vec<_>>());
        let ask = |(k, ((_, c), sql)): (usize, (&(&Tree, Col), Option<String>))| {
            let (column, values) = (&self.space.tables[c.0].columns[c.1], self.pool(*c));
            Some(format!(
                "select {k} as k, list(p) as p from (select p, ({values})[p + 1] as {} from (select unnest(range({}))::int as p)) where try({})",
                column_name(*c),
                column.pool.len(),
                sql?
            ))
        };
        let parts: Vec<String> = conditions.values().zip(texts).enumerate().filter_map(ask).collect();
        let mut rows = vec![];
        gather(self.engine, &parts, &mut rows);
        let mut found = Fits::new();
        for (row, (name, (_, c))) in rows.iter().filter_map(|r| Some((r, conditions.iter().nth(r["k"].as_u64()? as usize)?))) {
            let places = row["p"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|p| p as u8);
            let barred = &self.space.tables[c.0].columns[c.1].barred;
            found.insert(name.clone(), (*c, places.filter(|p| !barred.contains(p)).collect()));
        }
        found
    }

    /// The values of a column as a list.
    fn pool(&self, (t, c): Col) -> String {
        let column = &self.space.tables[t].columns[c];
        format!("[{}]", column.pool.iter().map(|v| literal(v, &column.kind)).collect::<Vec<_>>().join(", "))
    }

    /// Asks a question about many rows that have other values than on this day, and keeps the nearest ones for each answer. Some of the rows
    /// are changed in most of the columns, others in a few, and each fulfils one of the wishes, or none.
    fn lots(&self, k: usize, question: &Question, fits: &Fits, day: u32, more: usize) -> String {
        let wishes: Vec<BTreeMap<Col, BTreeSet<u8>>> = question
            .wishes
            .iter()
            .map(|all| {
                let mut wish: BTreeMap<Col, BTreeSet<u8>> = BTreeMap::new();
                for (c, places) in all.iter().filter_map(|e| fits.get(&e.to_string())) {
                    wish.entry(*c).and_modify(|own| own.retain(|p| places.contains(p))).or_insert_with(|| places.clone());
                }
                wish
            })
            .collect();
        // the more of them there are, the more rows are for what is not among them
        let turns = wishes.len() + wishes.len() / 4 + 1;
        // first every value of every column alone, and then many at once by lot
        let others = |(t, c): &Col| -> Vec<u8> {
            let (column, row) = (&self.space.tables[*t].columns[*c], Space::rows(&self.space.states[day as usize], *t).next());
            let own = row.map(|row| self.space.tables[*t].rows[row as usize][*c]);
            (0..column.pool.len() as u8).filter(|p| own.is_some_and(|own| *p != own) && !column.barred.contains(p)).collect()
        };
        let others: Vec<Vec<u8>> = question.from.iter().map(others).collect();
        let (alone, mut from) = (others.iter().map(Vec::len).sum::<usize>(), 0);
        let (mut places, mut values, mut far) = (String::new(), String::new(), "0".to_string());
        for (n, (t, c)) in question.from.iter().enumerate() {
            let (table, name) = (&self.space.tables[*t], column_name((*t, *c)));
            let column = &table.columns[*c];
            let Some(row) = Space::rows(&self.space.states[day as usize], *t).next() else {
                places += &format!(", null as p{n}");
                values += &format!(", null::{} as {name}", column.kind);
                continue;
            };
            let own = table.rows[row as usize][*c];
            let pick = |places: &BTreeSet<u8>| {
                let others: Vec<String> = places.iter().filter(|p| **p != own).map(|p| p.to_string()).collect();
                let one = format!("[{}][(1 + hash({n}, i) % {})::int]", others.join(", "), others.len().max(1));
                match (others.is_empty(), places.contains(&own)) {
                    (true, _) => own.to_string(),
                    (_, false) => one,
                    _ => format!("if(hash(i, {n}) % 8 <= i // {turns} % 6, {one}, {own})"),
                }
            };
            let when: String = wishes
                .iter()
                .enumerate()
                .filter_map(|(w, wish)| Some(format!(" when {w} then {}", pick(wish.get(&(*t, *c))?))))
                .collect();
            let any = pick(&others[n].iter().copied().chain([own]).collect());
            let lot = if when.is_empty() { any } else { format!("case i % {turns}{when} else {any} end") };
            let to = from + others[n].len();
            let one = format!("{:?}[i - {from} + 1]", others[n]);
            places +=
                &format!(", case when i >= {alone} then {lot} when i >= {from} and i < {to} then {one} else {own} end as p{n}");
            from = to;
            values += &format!(", ({})[p{n} + 1] as {name}", self.pool((*t, *c)));
            // one change alone is a step, and steps are tried anyway, but not those to a value from the end of the list
            far += &format!(" + (p{n} <> {own})::int + (p{n} >= {})::int", column.usual());
        }
        let all: Vec<String> = (0..question.from.len()).map(|n| format!("p{n}")).collect();
        format!(
            "select {k} as k, b, r, p from (select b, p, far, row_number() over (partition by b order by far, p) as r from (select distinct try({})::varchar as b, [{}] as p, {far} as far from (select *{values} from (select i{places} from range({}) r(i))))) where b is not null and far > {} and r <= {}",
            question.sql,
            all.join(", "),
            LOTS + alone,
            // unless there were too many steps
            usize::from(self.space.full > 0),
            question.keep * more
        )
    }

    /// Changes one value after the other, each as soon as that breaks no promise. Returns where that has led.
    fn walk(&mut self, start: u32, mut changes: Vec<(Col, u8)>) -> u32 {
        let mut rows: HashMap<usize, u32> = HashMap::new();
        for (t, _) in changes.iter().map(|c| c.0) {
            rows.extend(Space::rows(&self.space.states[start as usize], t).next().map(|row| (t, row)));
        }
        // whoever looks for this row has to find it
        let shared: BTreeSet<(Col, u8)> = changes.iter().flat_map(|(c, v)| self.kin(*c, *v)).collect();
        changes.extend(shared);
        let mut at = start;
        loop {
            let state = self.space.states[at as usize].clone();
            let made = (0..changes.len()).find_map(|i| {
                let ((t, c), v) = changes[i];
                let row = *rows.get(&t)?;
                (self.space.tables[t].rows[row as usize][c] != v)
                    .then(|| self.space.make(&state, Move::Change((t as u8, row), (c, v), None)))?
                    .map(|made| (i, made))
            });
            let Some((i, (next, step))) = made else { return at };
            changes.swap_remove(i);
            if let Step::Change { to, .. } = step {
                rows.insert(to.0 as usize, to.1);
            }
            at = self.space.add(next, at, step, self.space.further(at));
        }
    }

    /// The columns of other tables that are compared with this one, and where they have the same value.
    fn kin(&self, (t, c): Col, place: u8) -> Vec<(Col, u8)> {
        let column = &self.space.tables[t].columns[c];
        let Some(value) = column.pool[place as usize].as_ref().filter(|_| column.shared) else { return vec![] };
        let mut found = vec![];
        for (other, table) in self.space.tables.iter().enumerate().filter(|(other, _)| *other != t) {
            for (d, column) in table.columns.iter().enumerate() {
                if self.values.root((other, d)) == self.values.root((t, c)) {
                    let there = column.pool.iter().position(|v| v.as_ref() == Some(value)).map(|v| v as u8);
                    found.extend(there.filter(|v| !column.barred.contains(v)).map(|v| ((other, d), v)));
                }
            }
        }
        found
    }
}

/// The conditions that stand together after a `when`, or anywhere between `and`.
fn together<'v>(e: &'v Tree, found: &mut Vec<Vec<&'v Tree>>) {
    fn parts<'v>(e: &'v Tree, all: &mut Vec<&'v Tree>) {
        if e["type"] == "CONJUNCTION_AND" {
            e["children"].list().iter().for_each(|c| parts(c, all));
        } else {
            all.push(e);
        }
    }
    let mut add = |e: &'v Tree| {
        let mut all = vec![];
        parts(e, &mut all);
        if !found.contains(&all) && found.len() < 200 {
            found.push(all);
        }
    };
    match e["type"].as_str() {
        Some("CASE_EXPR") => e["case_checks"].list().iter().for_each(|c| add(&c["when_expr"])),
        Some("CONJUNCTION_OR") => e["children"].list().iter().for_each(add),
        Some("CONJUNCTION_AND") => add(e),
        _ => {}
    }
    e.parts().for_each(|(_, part)| together(part, found));
}
