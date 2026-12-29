//! One experiment: a model, the tables that it needs, and every small database of them, all in the engine at once.
use crate::engine::{Engine, Res};
use crate::fields::{element, entry, members};
use crate::needs::{Guess, Need};
use crate::origin::{Col, FIXED, Note, Origin, Rows, Term, column_name, news};
use crate::project::{Project, Promise, Test};
use crate::runs::Cursor;
use crate::space::{Column, FAR, Luck, Move, Pair, Place, Rule, Space, State, Step, Table};
use crate::sql::{Clock, Sql, quote, text};
use crate::story::Grid;
use crate::values::{Class, FEW, Strict, Values, When, class, garbage, intervals, literal, moment, textual};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;
use std::time::Duration;

#[derive(Clone)]
pub struct Options {
    pub only: Option<Vec<String>>, // what a change is meant to move: `model` or `model.column`
    pub states: usize,
    pub steps: u8,
    pub budget: Duration, // how long one model may be worked on, as a rule, or one of the parts in which it is checked
    pub second: Duration, // a tenth of that for the whole model: small trials take one or a few of these
    pub samples: usize,   // how many databases and runs to hand out in full
    pub every: bool,      // every column that is only copied has to vary, as it can be one that differs
}

/// What became of a state.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seen {
    Not,    // there was no time for it
    Fine,   // every model ran, and dbt would have come this far
    Stops,  // DuckDB refuses to go on
    Barred, // a test on the way to the model fails, so dbt never builds it
}

/// How the models are computed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Plain,
    Turned, // the rows of every table lie in the opposite order
    Mixed,  // they lie in an order that was drawn by lot
    Early,  // the clock says that it is the day before
}

/// Some states in which this model and another one were computed for more orders of the rows, and those of them for which it was every order.
pub struct Mixed {
    pub other: usize,
    pub worlds: HashSet<u32>,
    pub every: HashSet<u32>,
}

/// How often and until when the halves are tried where DuckDB stops.
struct Patience {
    tries: usize,
    until: Duration, // as `Engine::worked` counts it
}

/// The worlds in which a test fails, and those in which it stops itself, with what DuckDB says then.
#[derive(Default)]
pub struct Outcome {
    pub fails: Vec<u32>,
    pub halts: HashSet<u32>,
    pub said: String,
}

/// What makes DuckDB refuse to go on, and what it says then.
pub struct Stop {
    pub cause: Cause,
    pub said: String,
}

pub enum Cause {
    Values(String, Vec<String>), // a column, and what is in it
    Unless(Need),                // a promise that nobody made is not kept
    Other(usize, Vec<Grid>),     // in so many states, for reasons of their own; the smallest of them
}

pub struct Lab<'a> {
    pub engine: &'a mut Engine,
    pub project: &'a Project,
    pub inputs: Vec<usize>, // nodes whose contents are made up
    pub views: Vec<usize>,  // models computed from them, parents first
    pub model: usize,       // the one that is checked
    pub space: Space,
    pub origin: Origin,
    pub values: Values,
    pub seen: Vec<Seen>,
    pub stops: Vec<Stop>,
    pub guesses: Vec<Guess>,
    pub often: Vec<(usize, Vec<usize>)>, // columns of an input table by which a model adds up its rows
    pub drawn: Vec<Col>,                 // columns that the model compares with a limit
    pub conditions: Vec<String>,         // of the joins that a guess is about
    pub always: BTreeMap<usize, Vec<String>>, // models that contain the same in every world, so they are computed once; and their columns
    pub ignored: Vec<(usize, Option<String>)>, // tests on the way that are left out: DuckDB cannot run them, or no small database passes them
    pub halted: Vec<(usize, usize, String)>,   // tests that stop themselves, in how many worlds, and what DuckDB says
    pub newly: BTreeSet<usize>,                // tests on the way that fail now where they did not before the change
    stubborn: BTreeSet<usize>,                 // and tests that do it so often that it takes too long to find out where
    pub since: usize,                          // only the worlds from this number on are asked
    pub other: Option<usize>,                  // the earlier version, or whatever the model is compared with
    pub cursors: Vec<Cursor>,                  // the columns by which a later run of an incremental model picks its rows
    pub then: Vec<Cursor>,                     // and those by which the earlier version did
    pub vague: Option<String>,                 // why nobody can say which they are
    pub taken: Vec<Vec<usize>>,                // the columns of each table that tell its rows apart if one believes the model
    pub key: Vec<Term>,                        // what an incremental model finds its rows by, if it comes from one table
    pub pairs: Vec<(u32, u32)>, // two states, and a row that arrives between them, beside those that a step connects
    pub ahead: Vec<[u32; 3]>,   // and three, where both rows that arrive are newer than those before them
    pub when: When,             // the days on which it runs, and how far back it looks
    mirror: bool,               // the input tables are there with their rows in the opposite order as well
    pub turned: Option<HashSet<u32>>, // the models were computed from the rows in the opposite order as well, and these worlds stopped then
    shaky: HashMap<usize, HashSet<u32>>, // and the states in which a model gives something else then
    pub mixed: Vec<Mixed>,            // two models computed for more orders
    early: Option<HashSet<u32>>,      // and the same for the day before
    pub twice: HashMap<u32, Vec<String>>, // the sums that count a row twice in a state
    pub weight: usize,                // so many values are in the rows of all models of one state
    pub sql: HashMap<usize, String>,
    past: HashMap<usize, String>,        // the SQL as it is on the day before
    pub swapped: HashMap<usize, String>, // the SQL with the parts of each `union all` the other way round
    pub order: HashMap<usize, String>,   // by what the rows are sorted where a model says so and another one reads them
    pub second: Duration,                // as in the options
}

/// The column that says in which world a row lies. Nobody else has a name like this.
pub const W: &str = "_sin_w";

/// So many values in the rows of all models together are as much as the engine can hold and compare.
const MANY: usize = 32_000_000;

/// How many more databases there is time for, if each of them takes this long.
fn room(each: Duration, time: Duration) -> usize {
    (time.as_secs_f64() / each.as_secs_f64().max(1e-6)) as usize
}

/// The tables whose contents can be made up independently of each other, and the models to compute from them. Two models with a common
/// ancestor know something about each other, so they are computed as well, down to tables that have nothing in common, and so are those
/// that always contain the same. With `whole`, everything is computed that has SQL.
pub fn cut(project: &Project, roots: &[usize], whole: bool) -> (Vec<usize>, Vec<usize>) {
    let order = project.order();
    let mut above: Vec<HashSet<usize>> = vec![HashSet::new(); project.nodes.len()];
    for n in order.iter().filter(|n| !project.nodes[**n].fixed) {
        let mut all: HashSet<usize> = project.nodes[*n].parents.iter().flat_map(|p| above[*p].clone()).collect();
        all.insert(*n);
        above[*n] = all;
    }
    let (model, others) = roots.split_last().unwrap();
    // a source that only a test reads is one more table to make up
    let (mut views, raw): (Vec<usize>, Vec<usize>) = others.iter().partition(|r| project.nodes[**r].sql.is_ok());
    views.push(*model);
    loop {
        let mut inputs: Vec<usize> = views
            .iter()
            .flat_map(|v| project.nodes[*v].parents.clone())
            .chain(raw.clone())
            .filter(|p| !views.contains(p))
            .collect();
        inputs.sort_unstable();
        inputs.dedup();
        let related = |a: &usize| inputs.iter().any(|b| a != b && !above[*a].is_disjoint(&above[*b]));
        match order
            .iter()
            .rev()
            .find(|n| inputs.contains(n) && project.nodes[**n].sql.is_ok() && (whole || project.nodes[**n].fixed || related(n)))
        {
            Some(n) => views.push(*n),
            None => {
                views.sort_by_key(|v| order.iter().position(|n| n == v));
                return (inputs, views);
            }
        }
    }
}

/// A list of numbers as SQL that gives a row for each.
pub fn numbers(list: &str, kind: &str) -> String {
    format!("unnest(string_split(nullif('{}', ''), ',')::{kind}[])", list.trim_end_matches(','))
}

/// The number of rows of a table in each world, and what they hash to.
pub fn digest(table: &str, row: &str) -> String {
    format!("(select {W}, count(*) as n, sum(hash({row})::hugeint) as h from {table} group by {W})")
}

/// Computes a model that always contains the same, unless the engine still has it. Returns its columns.
fn once(engine: &mut Engine, project: &Project, node: usize, sql: &str, always: &[usize]) -> Res<Vec<String>> {
    let known = format!("select column_name as name from (describe sin.always{node})");
    let names =
        |rows: Vec<Value>| rows.iter().filter_map(|c| Some(c["name"].as_str()?.to_ascii_lowercase())).collect::<Vec<String>>();
    if let Ok(rows) = engine.ask(&known) {
        return Ok(names(rows));
    }
    let tables: Vec<(&[String], String)> =
        always.iter().map(|n| (project.nodes[*n].tags.as_slice(), format!("sin.always{n}"))).collect();
    engine.ask(&format!("create table sin.always{node} as {}", Sql::new(sql).redirect(&tables)))?;
    Ok(names(engine.ask(&known)?))
}

/// A few rows of a model that always contains the same: all of them if there are not many, or else the first, one from the middle and the
/// last. Before them come those that the SQL picks, one for each text that it asks for, as in `where kind = 'code'`.
fn some(engine: &mut Engine, node: usize, columns: &[String], picked: &[(Col, Vec<String>)]) -> Res<()> {
    let named: String =
        columns.iter().enumerate().map(|(c, name)| format!(", {} as {}", quote(name), column_name((FIXED + node, c)))).collect();
    let here = picked.iter().filter(|(c, _)| c.0 == FIXED + node);
    let picks: Vec<(String, String)> =
        here.map(|(c, texts)| (quote(&columns[c.1]), texts.iter().map(|t| text(t)).collect::<Vec<_>>().join(", "))).collect();
    let score: String = picks.iter().map(|(c, list)| format!(" + ({c} in ({list}))::int")).collect();
    let first: String = picks
        .iter()
        .map(|(c, list)| format!(" or {c} in ({list}) and row_number() over (partition by {c} order by _sin_s desc, _sin_i) = 1"))
        .collect();
    engine
        .ask(&format!(
            "create or replace table sin.some{node} as select row_number() over (order by _sin_s desc, _sin_i) as _sin_r{named} from
             (select *, coalesce(0{score}, 0) as _sin_s, row_number() over () as _sin_i, count(*) over () as _sin_n from sin.always{node})
             qualify _sin_n <= {FEW} or _sin_i in (1, _sin_n // 2, _sin_n){first}"
        ))
        .map(drop)
}

impl<'a> Lab<'a> {
    pub fn open(engine: &'a mut Engine, project: &'a Project, roots: &[usize], options: &Options, whole: bool) -> Res<Lab<'a>> {
        let model = *roots.last().unwrap();
        let (inputs, views) = cut(project, roots, whole);
        if views.len() > 61 {
            return Err(format!("{} models lie between it and the sources", views.len() - 1));
        }
        // the number of a table is a byte
        if inputs.len() > 255 {
            return Err(format!("it reads {} tables", inputs.len()));
        }
        let (mut sql, mut past) = (HashMap::new(), HashMap::new());
        let later: Vec<&str> =
            roots.iter().filter_map(|r| project.nodes[*r].again.as_ref()?.as_ref().ok()).map(|a| a.sql.as_str()).collect();
        let clock = Clock::of(views.iter().filter_map(|v| project.nodes[*v].sql.as_deref().ok()).chain(later.iter().copied()));
        for v in &views {
            let of = |why: String| if *v == model { why } else { format!("{}: {why}", project.nodes[*v].name) };
            let text = project.nodes[*v].sql.clone().map_err(of)?;
            let text = Sql::new(text.trim_end().trim_end_matches(';'));
            if let Some(why) = text.moody() {
                return Err(of(why));
            }
            sql.insert(*v, text.stop_clock(clock.today));
            past.insert(*v, text.stop_clock(clock.yesterday));
        }
        let inside = |n: &usize| inputs.contains(n) || views.contains(n);
        let tests: Vec<(&Test, bool)> = project
            .tests
            .iter()
            .filter(|t| t.unfit.is_none() && t.reads.iter().all(inside))
            .map(|t| (t, t.reads.iter().any(|r| roots.contains(r))))
            .collect();
        let (always, steps): (Vec<usize>, Vec<usize>) = views.iter().partition(|v| **v != model && project.nodes[**v].fixed);
        let mut known: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for v in &always {
            known
                .insert(*v, once(engine, project, *v, &sql[v], &always).map_err(|e| format!("{}: {e}", project.nodes[*v].name))?);
        }
        let always = known;
        let steps: Vec<(usize, &str)> = steps.iter().map(|v| (*v, sql[v].as_str())).collect();
        let fresh = if options.every { news(project, &steps, [roots[0], model]) } else { HashMap::new() };
        let origin = Origin::trace(engine, project, &inputs, &always, &steps, roots, &tests, fresh, clock)?;
        for (node, columns) in &always {
            some(engine, *node, columns, &origin.picked)?;
        }
        let mut spans: Vec<i64> = sql
            .values()
            .map(String::as_str)
            .chain(later)
            .chain(tests.iter().map(|t| t.0.sql.as_str()))
            .flat_map(|t| intervals(&Sql::new(t)))
            .collect();
        spans.sort_unstable();
        spans.dedup();
        let when = When { clock, spans };
        let columns =
            inputs.iter().map(|n| project.nodes[*n].columns.as_deref().map_err(String::clone)).collect::<Res<Vec<_>>>()?;
        let values = Values::choose(engine, &origin, &columns, &when, options.every)?;
        let space = Space::new(vec![], vec![]);
        let mut lab = Lab {
            engine,
            project,
            inputs,
            views,
            model,
            space,
            origin,
            values,
            seen: vec![],
            stops: vec![],
            guesses: vec![],
            often: vec![],
            drawn: vec![],
            conditions: vec![],
            always,
            other: options.every.then_some(roots[0]),
            cursors: vec![],
            then: vec![],
            vague: None,
            taken: vec![],
            key: vec![],
            pairs: vec![],
            ahead: vec![],
            when,
            mirror: false,
            turned: None,
            shaky: HashMap::new(),
            mixed: vec![],
            twice: HashMap::new(),
            weight: 1,
            early: None,
            ignored: vec![],
            halted: vec![],
            newly: BTreeSet::new(),
            since: 0,
            stubborn: BTreeSet::new(),
            sql,
            past,
            order: HashMap::new(),
            swapped: HashMap::new(),
            second: options.second,
        };
        let links: Vec<HashMap<String, String>> = lab.values.links.iter().map(|l| l.gives.clone()).collect();
        lab.space = Space::new(lab.tables(&columns), links.clone());
        if lab.suit(|lab| lab.tables(&columns))? {
            lab.space = Space::new(lab.tables(&columns), links);
        }
        match lab.find_cursors(model) {
            Ok(cursors) => lab.cursors = cursors,
            Err(why) => lab.vague = Some(why),
        }
        lab.cursors.iter().for_each(|c| lab.space.tables[c.table].mark = Some(c.column));
        lab.then = lab.other.and_then(|other| lab.find_cursors(other).ok()).unwrap_or_default();
        for then in &lab.then {
            let table = &mut lab.space.tables[then.table];
            table.was = Some(then.column).filter(|column| table.mark.is_some_and(|mark| mark != *column));
        }
        if let Some(Ok(again)) = &project.nodes[model].again {
            lab.take(again);
        }
        let starts = lab.ordinary()?;
        lab.explore(starts, options)?;
        Ok(lab)
    }

    /// Does the model add up something that a join may have repeated, here or in a model before it?
    pub fn repeats(engine: &mut Engine, project: &Project, roots: &[usize]) -> bool {
        let (inputs, views) = cut(project, roots, true);
        let sql = |v: &usize| Some((*v, project.nodes[*v].sql.as_deref().ok()?));
        let Some(views) = views.iter().filter(|v| !project.nodes[**v].fixed).map(sql).collect::<Option<Vec<_>>>() else {
            return false;
        };
        let model = *roots.last().unwrap();
        Origin::trace(engine, project, &inputs, &BTreeMap::new(), &views, &[model], &[], HashMap::new(), Clock::default())
            .is_ok_and(|origin| origin.adds_up(model) == Some(true))
    }

    /// The input tables: which columns matter, which values are worth trying in them, and what is promised.
    fn tables(&mut self, columns: &[&[crate::project::Column]]) -> Vec<Table> {
        let project = self.project;
        let nodes = &project.nodes;
        let mut promises: Vec<(usize, &Promise)> = vec![];
        let copied: Vec<Vec<Promise>> = self.inputs.clone().into_iter().map(|input| self.copied(input)).collect();
        for (t, input) in self.inputs.iter().enumerate() {
            promises.extend(copied[t].iter().map(|p| (t, p)));
            let tests = self.project.tests.iter().filter(|test| test.error && test.node == Some(*input));
            promises.extend(tests.filter_map(|test| test.promise.as_ref()).map(|p| (t, p)));
            promises.extend(nodes[*input].history.iter().flat_map(|h| &h.promises).map(|p| (t, p)));
        }
        let mut tables = vec![];
        for (t, input) in self.inputs.iter().enumerate() {
            let (mut stood, mut codes) = (None, HashSet::new());
            // in a snapshot, one version ends when the next one starts
            let past = nodes[*input].history.as_ref();
            let mut times: Vec<String> = vec![];
            for (c, _) in columns[t].iter().enumerate().filter(|(_, c)| past.is_some_and(|h| h.says(&c.name))) {
                times.extend(self.values.pools[&(t, c)].iter().filter(|v| !times.contains(v)).cloned().collect::<Vec<_>>());
            }
            let open = past.zip(past.and_then(|h| h.open.as_ref())).and_then(|(past, sql)| {
                let kind = &columns[t].iter().find(|c| c.name.eq_ignore_ascii_case(&past.to))?.kind;
                let rows = self.engine.ask(&format!("select ({sql})::{kind}::varchar as open")).ok()?;
                rows.first()?["open"].as_str().map(str::to_string)
            });
            times.retain(|v| moment(v).zip(open.as_deref().and_then(moment)).is_none_or(|(time, open)| time < open));
            let columns = columns[t].iter().enumerate().map(|(c, column)| {
                let name = column.name.to_ascii_lowercase();
                let mut pool =
                    if past.is_some_and(|h| h.says(&name)) { times.clone() } else { self.values.pools[&(t, c)].clone() };
                let list = promises.iter().find_map(|(n, p)| match p {
                    Promise::Accepted { column, values } if *n == t && *column == name => Some(values),
                    _ => None,
                });
                pool.retain(|v| list.is_none_or(|l| l.contains(v)));
                if let Some(list) = list.filter(|_| pool.is_empty()) {
                    pool.extend(list.iter().take(48).cloned());
                }
                let dates = past.is_some_and(|h| h.says(&name) || h.key.contains(&name));
                let named = (dates || self.origin.busy.contains(&(t, c))) && !pool.is_empty();
                // a key that nobody mentions still tells rows apart
                let key = promises
                    .iter()
                    .any(|(n, p)| *n == t && matches!(p, Promise::Unique { columns, .. } if columns.contains(&name)));
                // what only a test on the way talks about needs a value that passes it
                let watched = self.origin.watched.contains(&(t, c));
                // The columns that are only passed on are all alike, so one of them stands for the others. Where it matters which of them
                // is where, they change together with it. Alone are those with the values of another one, and those that have to pass a test.
                let passed = self.origin.passed.contains(&(t, c)) && !named && !key && pool.len() > 1;
                let alone =
                    passed && self.other.is_some() && (!codes.insert(pool[..2].to_vec()) || self.origin.tested.contains(&(t, c)));
                let stands = passed && (alone || stood.is_none());
                let echo = stood.filter(|_| passed && !stands && self.other.is_some()).map(|first| (first, pool[1].clone()));
                stood = stood.or((stands && !alone).then_some(c));
                let gathered = self.origin.gathered.contains(&(t, c)) && !named && !key && pool.len() > 1;
                let live = named || stands || gathered;
                // a test may want it to be the same as another one, of which the SQL asks something
                let mut others = self.origin.busy.iter().filter(|b| b.0 == t && b.1 != c);
                let bound =
                    self.origin.tested.contains(&(t, c)) && others.any(|b| self.values.root(*b) == self.values.root((t, c)));
                let most = if named || watched && !stands && !gathered || bound {
                    48
                } else if stands || gathered {
                    2
                } else if key {
                    4
                } else {
                    1
                };
                let further = pool.split_off(pool.len().min(most));
                let further = further.into_iter().take(if named && !dates { 72 } else { 0 });
                let mut pool: Vec<Option<String>> = pool.into_iter().map(Some).collect();
                let ends = past.is_some_and(|h| h.to == name);
                let filled = dates
                    || column.blank.is_some()
                    || promises.iter().any(|(n, p)| *n == t && matches!(p, Promise::NotNull { column } if *column == name));
                // the version of today has no end, and what is not deleted has no `deleted_at`
                if ends || live && !filled && self.origin.absent.contains(&(t, c)) && !self.values.has_twin((t, c)) {
                    pool.insert(0, None);
                } else if pool.is_empty() || (live && !filled) {
                    pool.push(None);
                }
                let (usual, free) = (pool.len(), list.is_none() && !self.values.known.contains_key(&(t, c)));
                pool.extend(further.map(Some));
                let rest = pool.len() - usual;
                let twin = nodes[*input].twin(c);
                let open = open.clone().filter(|_| ends);
                Column {
                    name,
                    kind: column.kind.clone(),
                    pool,
                    barred: vec![],
                    live,
                    shared: false,
                    free,
                    rest,
                    echo,
                    stands: false,
                    twin,
                    open,
                }
            });
            let mut table = Table::new(*input, columns.collect());
            let silent = |c: usize| !table.columns[c].live && self.origin.passed.contains(&(t, c));
            if let Some(first) = stood.filter(|_| (0..table.columns.len()).any(silent)) {
                table.columns[first].stands = true;
            }
            if let Some(past) = &nodes[*input].history {
                let all = |names: &[String]| names.iter().map(|c| table.column(c)).collect::<Option<Vec<usize>>>();
                let seen = |c: &usize| table.columns[*c].live || table.columns[*c].echo.is_some();
                if let (Some(key), Some(from), Some(to)) = (all(&past.key), table.column(&past.from), table.column(&past.to)) {
                    // it can also be a column that nobody asks for that has changed
                    let checked = all(&past.checked).filter(|all| all.iter().all(seen)).unwrap_or_default();
                    table.rules.push(Rule::History { key, from, to, kept: past.kept, checked, dated: past.dated });
                }
            }
            tables.push(table);
        }
        let places: Vec<(Col, Col)> = tables
            .iter()
            .enumerate()
            .flat_map(|(t, table)| (0..table.columns.len()).filter(|c| table.columns[*c].live).map(move |c| (t, c)))
            .map(|c| (c, self.values.root(c)))
            .collect();
        let linked: Vec<Col> =
            self.values.links.iter().flat_map(|l| l.to.iter().filter(|t| t.0 != l.from.0).flat_map(|t| [l.from, *t])).collect();
        for (at, root) in &places {
            tables[at.0].columns[at.1].shared = linked.contains(at) || places.iter().any(|(o, r)| o.0 != at.0 && r == root);
        }
        for note in self.origin.notes.iter().filter(|n| n.test) {
            let Note::Keys(terms, _) = &note.note else { continue };
            for (t, c) in terms.iter().flat_map(|term| &term.from) {
                if let Some(table) = tables.get_mut(*t).filter(|table| !table.apart.contains(c)) {
                    table.apart.push(*c);
                }
            }
        }
        for (t, p) in &promises {
            let own = |names: &[String], t: usize| names.iter().map(|c| tables[t].column(c)).collect::<Option<Vec<usize>>>();
            let rule = match p {
                Promise::Unique { columns, nulls } => own(columns, *t).map(|c| Rule::Unique(c, *nulls)),
                Promise::Related { columns, to, fields } => self.inputs.iter().position(|i| i == to).and_then(|other| {
                    let pairs = own(columns, *t)?.into_iter().zip(own(fields, other)?).map(|(here, there)| Pair {
                        here,
                        there,
                        by: None,
                    });
                    Some(Rule::Related(pairs.collect(), other))
                }),
                _ => None,
            };
            if let Some(rule) = rule.filter(|r| !tables[*t].rules.contains(r)) {
                tables[*t].rules.push(rule);
            }
        }
        for (t, rule) in self.handed_down() {
            if !tables[t].rules.contains(&rule) {
                tables[t].rules.push(rule);
            }
        }
        tables
    }

    /// A snapshot is taken of rows that have passed their tests, so what these say of every single row is true of its versions as well.
    fn copied(&mut self, snapshot: usize) -> Vec<Promise> {
        let project = self.project;
        let Some((sql, mut at)) = project.nodes[snapshot].history.as_ref().and_then(|h| h.taken.clone()) else { return vec![] };
        // the models between it and a table, if there is one below the other
        let mut views = vec![(snapshot, sql.as_str())];
        while let (Ok(sql), None, [parent]) = (&project.nodes[at].sql, &project.nodes[at].again, &project.nodes[at].parents[..]) {
            views.push((at, sql));
            at = *parent;
        }
        views.reverse();
        let joins = |sql: &str| {
            let sql = Sql::new(sql);
            (0..sql.tokens.len()).any(|i| sql.is(i, "join"))
        };
        if views.iter().any(|v| joins(v.1)) {
            return vec![];
        }
        let origin =
            Origin::trace(self.engine, project, &[at], &BTreeMap::new(), &views, &[], &[], HashMap::new(), self.when.clock);
        let (Ok(origin), Ok(table), Ok(own)) = (origin, &project.nodes[at].columns, &project.nodes[snapshot].columns) else {
            return vec![];
        };
        let copy = |node: usize, name: &str| {
            if node == at {
                return table.iter().position(|c| c.name.eq_ignore_ascii_case(name));
            }
            let term = origin.column(node, name).filter(|term| term.plain() && !term.gathered())?;
            term.copy.first().filter(|_| term.copy.len() == 1).map(|c| c.1)
        };
        let mut found = vec![];
        for test in project.tests.iter().filter(|t| t.error) {
            let Some(node) = test.node.filter(|n| *n == at || views.iter().any(|v| v.0 == *n && *n != snapshot)) else {
                continue;
            };
            let (Some(Promise::NotNull { column } | Promise::Accepted { column, .. }), names) = (&test.promise, own.iter())
            else {
                continue;
            };
            let Some(from) = copy(node, column) else { continue };
            for name in names.map(|c| c.name.to_ascii_lowercase()).filter(|name| copy(snapshot, name) == Some(from)) {
                found.push(match &test.promise {
                    Some(Promise::Accepted { values, .. }) => Promise::Accepted { column: name, values: values.clone() },
                    _ => Promise::NotNull { column: name },
                });
            }
        }
        found
    }

    /// Many a project has its tests under models that only give other names to the columns of a source. Such a test is about the source as
    /// well: wherever one of these rules is broken, it fails.
    fn handed_down(&self) -> Vec<(usize, Rule)> {
        let rule = |test: &Test| {
            let node = test.node?;
            let Rows { table, filled } = self.origin.rows(node)?;
            let terms = |columns: &[String]| columns.iter().map(|c| self.origin.column(node, c)).collect::<Option<Vec<&Term>>>();
            // the rows that are not there have nothing in the key, and then the rule says nothing about them
            let own = |all: Vec<Col>| {
                let own: Vec<usize> = all.into_iter().map(|(t, c)| (t == *table).then_some(c)).collect::<Option<_>>()?;
                (!own.is_empty() && filled.iter().all(|c| own.contains(c))).then_some(own)
            };
            let never = |c: &String| {
                let mut others = self.on_the_way().filter(|(_, other)| other.node == Some(node));
                others.any(|(_, other)| matches!(&other.promise, Some(Promise::NotNull { column }) if column == c))
            };
            let rule = match test.promise.as_ref()? {
                Promise::Unique { columns, nulls } => {
                    let terms = terms(columns)?;
                    if let Some(key) = terms.iter().map(|x| x.cast()).collect() {
                        Rule::Unique(own(key)?, *nulls && filled.is_empty())
                    } else {
                        // the same values always give the same, but they may also give NULL
                        let from: Vec<&BTreeSet<Col>> = terms.iter().map(|x| x.alone()).collect::<Option<_>>()?;
                        let from: BTreeSet<Col> = from.into_iter().flatten().copied().collect();
                        let key = own(from.into_iter().collect()).filter(|_| *nulls || columns.iter().all(never))?;
                        Rule::Unique(key, filled.is_empty())
                    }
                }
                Promise::Related { columns, to, fields } => {
                    let copy = |x: &Term| x.cast().filter(|_| x.plain());
                    let there: Vec<Col> = fields.iter().map(|f| copy(self.origin.column(*to, f)?)).collect::<Option<_>>()?;
                    let here = own(terms(columns)?.into_iter().map(copy).collect::<Option<_>>()?)?;
                    let other = there.first()?.0;
                    let fits = there.iter().all(|c| c.0 == other) && other < self.inputs.len();
                    let pairs = here.into_iter().zip(there).map(|(here, there)| Pair { here, there: there.1, by: None });
                    Rule::Related(pairs.filter(|_| fits).collect(), fits.then_some(other)?)
                }
                _ => return None,
            };
            Some((*table, rule))
        };
        self.on_the_way().filter_map(|(_, test)| rule(test)).collect()
    }

    /// The tests that dbt runs before it builds the model.
    fn on_the_way(&self) -> impl Iterator<Item = (usize, &'a Test)> + '_ {
        self.project.tests.iter().enumerate().filter(|(i, test)| {
            let known =
                |n: usize, name: &&str| self.project.nodes[n].columns.iter().flatten().any(|c| c.name.eq_ignore_ascii_case(name));
            let pooled = test.promise.as_ref().zip(test.node).is_some_and(|(promise, n)| {
                let names = match promise {
                    Promise::Related { columns, .. } => columns.iter().map(String::as_str).collect(),
                    promise => promise.texts(),
                };
                self.inputs.contains(&n) && names.iter().all(|name| known(n, name))
            });
            let before = !test.reads.is_empty() && test.reads.iter().all(|r| *r != self.model && self.inside(*r));
            test.error && !pooled && before && self.ignored.iter().all(|t| t.0 != *i)
        })
    }

    /// Puts some states into the engine and runs the models on them.
    pub fn evaluate(&mut self, states: &[State], said: &mut HashMap<usize, String>) -> Res<()> {
        self.load(states, 0)?;
        self.compile()?;
        self.seen = vec![Seen::Not; states.len()];
        let patience = self.patience(200, self.second * 3);
        self.run(Mode::Plain, 0, states.len(), patience, false, said).map(drop)
    }

    /// Everything that can happen on some days, one step at a time. What stops the run by itself would stop it for all states at once, so
    /// it is looked for first and then left out.
    pub fn sift(&mut self, starts: &[State], time: Duration) -> Res<()> {
        let mut said = HashMap::new();
        self.visit(starts, 1, 12_000, false)?;
        let (all, began) = (self.seen.len(), self.engine.worked());
        let patience = || Patience { tries: 1000, until: began + time };
        // a few first, if there are many: they show how many there is time for
        let part = if all > 2000 { 500 } else { all };
        self.run(Mode::Plain, 0, part, patience(), true, &mut said)?;
        if part < all {
            let took = self.engine.worked().saturating_sub(began);
            let room = room(took / part as u32, time.saturating_sub(took));
            self.run(Mode::Plain, part, all.min(part + room), patience(), true, &mut said)?;
        }
        self.bar(&said);
        Ok(())
    }

    fn explore(&mut self, mut starts: Vec<State>, options: &Options) -> Res<()> {
        let end = self.engine.worked() + options.budget;
        self.sift(&starts, options.budget / 2)?;
        self.settle()?;
        self.newly()?;
        self.halt();
        self.spare()?;
        self.learn();
        starts.retain(|s| self.space.kept(s));
        self.visit(&starts, options.steps, options.states, true)?;

        // a first part shows how fast the SQL is, and so how much of the rest fits into the budget
        let all = self.space.depth.iter().filter(|d| **d < FAR).count();
        let (part, began, mut said) = (all.min(1000), self.engine.worked(), HashMap::new());
        self.run(Mode::Plain, 0, part, Patience { tries: 100, until: began + options.budget / 4 }, false, &mut said)?;
        let now = self.engine.worked();
        let room = room(now.saturating_sub(began) / part as u32, end.saturating_sub(now));
        // and how large the results are
        let wide = |v: usize| self.project.nodes[v].columns.as_ref().map_or(1, Vec::len) + 1;
        let counts: Vec<String> =
            self.lifted().map(|v| format!("{} * (select count(*) from {})", wide(v), self.table(v))).collect();
        let values =
            self.engine.ask(&format!("select {} as n", counts.join(" + ")))?[0]["n"].as_u64().unwrap_or(0).max(1) as usize;
        self.weight = values.div_ceil(part);
        // the later ones have more rows, and so do their results
        let rows = |states: &[State]| states.iter().map(|s| s.len() + 1).sum::<usize>();
        let (states, mut held) = (&self.space.states, 0);
        let most = MANY * rows(&states[..part]) / values;
        let fit = |s: &&State| {
            held += s.len() + 1;
            held <= most
        };
        let room = room.min(states[part..all].iter().take_while(fit).count());
        let patience = Patience { tries: 300, until: end };
        self.run(Mode::Plain, part, part + room, patience, false, &mut said)?;
        if let Some(least) = said.keys().copied().min_by_key(|w| (self.space.depth[*w], self.space.states[*w].len(), *w)) {
            let cause = Cause::Other(said.len(), self.grids(least as u32));
            self.stops.push(Stop { cause, said: said[&least].clone() });
        }
        if all < self.seen.len() {
            let patience = self.patience(100, options.budget / 4);
            self.run(Mode::Plain, all, self.seen.len(), patience, false, &mut said)?;
        }
        self.settle()?;
        self.newly()?;
        self.halt();
        self.settle()?;
        // evaluating all states at once must not change what the SQL means
        let (mut luck, mut fine) = (Luck(5), self.fine().filter(|w| (*w as usize) < all).collect::<Vec<u32>>());
        for _ in 0..fine.len().min(8) {
            let world = fine.swap_remove(luck.pick(fine.len()));
            if !self.faithful(world)? {
                return Err("it gives another result when a database is evaluated alone".into());
            }
        }
        Ok(())
    }

    /// The tests on the way to the model, and the worlds in which they fail.
    pub fn stopping(&mut self) -> Vec<(usize, HashSet<u32>)> {
        let mut found = vec![];
        for i in self.on_the_way().map(|(i, _)| i).collect::<Vec<_>>() {
            match self.outcome(i, &[]) {
                Ok(asked) if asked.fails.is_empty() && asked.halts.is_empty() => {}
                Ok(asked) => found.push((i, asked.halts.into_iter().chain(asked.fails).collect())),
                Err(e) => self.ignored.push((i, Some(e))),
            }
        }
        found
    }

    /// Do they also fail there with the models as they were before the change?
    fn newly(&mut self) -> Res<()> {
        for (test, worlds) in if self.other.is_some() { self.stopping() } else { vec![] } {
            let then = |n: &usize| Some((*n, self.table(self.project.earlier(*n).filter(|then| self.inside(*then))?)));
            let others: Vec<(usize, String)> = self.project.tests[test].reads.iter().filter_map(then).collect();
            if !others.is_empty() {
                let then = self.outcome(test, &others)?;
                let then: HashSet<u32> = then.fails.into_iter().chain(then.halts).collect();
                self.newly.extend((!worlds.is_subset(&then)).then_some(test));
            }
        }
        Ok(())
    }

    /// Where one of them fails, dbt never builds the model.
    fn halt(&mut self) {
        for w in self.stopping().into_iter().flat_map(|(_, worlds)| worlds) {
            if self.seen[w as usize] == Seen::Fine {
                self.seen[w as usize] = Seen::Barred;
            }
        }
    }

    /// Leaves only the worlds in which everything went well.
    fn settle(&mut self) -> Res<()> {
        let fine: Vec<String> = self.fine().map(|w| w.to_string()).collect();
        self.mirror = false;
        self.shaky.clear();
        self.mixed.clear();
        let tables = self.inputs.iter().copied().chain(self.lifted()).map(|n| self.table(n));
        let drops: Vec<String> =
            tables.map(|t| format!("delete from {t} where {W} not in (select w from sin.worlds);")).collect();
        self.engine
            .ask(&format!(
                "create or replace table sin.worlds as select {} as w;\n{}",
                numbers(&fine.join(","), "int"),
                drops.join("\n")
            ))
            .map(drop)
    }

    /// All states within some steps of the first ones, as rows in the engine, and those with many rows, if somebody wants them.
    fn visit(&mut self, starts: &[State], steps: u8, limit: usize, many: bool) -> Res<()> {
        self.space = Space::new(std::mem::take(&mut self.space.tables), std::mem::take(&mut self.space.links));
        for start in starts {
            self.space.add(start.clone(), 0, Step::Start, 0);
        }
        self.space.explore(steps, limit);
        if many {
            self.seconds(limit.saturating_sub(self.space.states.len()) / 4);
            self.branches(limit.saturating_sub(self.space.states.len()) / 4);
        }
        self.space.draw(steps, limit);
        self.pairs.clear();
        self.ahead.clear();
        if many {
            self.delays();
            self.together();
            self.crowds();
            self.many();
        }
        self.guesses.clear();
        self.seen = vec![Seen::Not; self.space.states.len()];
        let states = std::mem::take(&mut self.space.states);
        self.load(&states, 0)?;
        self.space.states = states;
        self.compile()
    }

    /// Computes everything for the states from this number on, which somebody has added to the space after the others.
    pub fn more(&mut self, from: usize) -> Res<()> {
        let states = self.space.states[from..].to_vec();
        let to = self.space.states.len();
        self.load(&states, from)?;
        self.seen.resize(to, Seen::Not);
        self.run(Mode::Plain, from, to, self.patience(50, self.second), false, &mut HashMap::new())?;
        self.since = from;
        self.halt();
        self.since = 0;
        self.seen[from..].iter_mut().filter(|s| **s == Seen::Not).for_each(|s| *s = Seen::Barred);
        let gone: Vec<String> = (from..to).filter(|w| self.seen[*w] != Seen::Fine).map(|w| w.to_string()).collect();
        let gone = numbers(&gone.join(","), "int");
        let tables = self.inputs.iter().copied().chain(self.lifted()).map(|n| (self.table(n), W));
        let drops = tables
            .chain([("sin.worlds".to_string(), "w")])
            .map(|(t, w)| format!("delete from {t} where {w} in (select {gone});\n"));
        self.engine.ask(&drops.collect::<String>())?;
        if let Some(mut stops) = self.early.take() {
            let mut said = HashMap::new();
            if self.run(Mode::Early, from, to, self.patience(50, self.second), false, &mut said)? {
                stops.extend(said.into_keys().map(|w| w as u32));
                self.early = Some(stops);
            }
        }
        if let Some(mut stops) = self.turned.take() {
            let copy = |n: &usize| {
                format!(
                    "insert into {} from {} where {W} >= {from} order by {W}, rowid desc;\n",
                    self.table_in(*n, Mode::Turned),
                    self.table(*n)
                )
            };
            self.engine.ask(&self.inputs.iter().map(copy).collect::<String>())?;
            self.mirror = true;
            let mut said = HashMap::new();
            if self.run(Mode::Turned, from, to, self.patience(50, self.second), false, &mut said)? {
                stops.extend(said.into_keys().map(|w| w as u32));
                self.turned = Some(stops);
            }
        }
        for g in 0..self.guesses.len() {
            if let Some(sql) = self.guesses[g].since(from) {
                let worlds = self.worlds(&sql).unwrap_or_default();
                self.guesses[g].worlds.iter_mut().for_each(|all| all.extend(&worlds));
            }
        }
        Ok(())
    }

    /// The rows of a table in the worlds that are asked.
    pub fn asked_of(&self, table: &str) -> String {
        if self.since == 0 { table.to_string() } else { format!("(from {table} where {W} >= {})", self.since) }
    }

    /// What do the states that stop the run have in common: a missing key, as when a subquery returns two rows, or a value that does not fit?
    fn bar(&mut self, said: &HashMap<usize, String>) {
        let (mut bad, good): (Vec<usize>, Vec<usize>) =
            (0..self.seen.len()).filter(|w| self.seen[*w] != Seen::Not).partition(|w| self.seen[*w] == Seen::Stops);
        self.guess();
        loop {
            let count = |list: &[usize], g: &Guess| {
                list.iter().filter(|w| self.space.breaks(&self.space.states[**w], g.table, &g.rule)).count()
            };
            let keys =
                self.guesses.iter().filter(|g| matches!(g.rule, Rule::Unique(..))).map(|g| (count(&bad, g), count(&good, g), g));
            let Some((_, _, best)) =
                keys.filter(|(hits, waste, _)| *hits > 1 && hits >= waste).max_by_key(|(hits, waste, _)| hits * 2 - waste)
            else {
                break;
            };
            let (t, rule) = (best.table, best.rule.clone());
            let first = bad.iter().find(|w| self.space.breaks(&self.space.states[**w], t, &rule)).unwrap();
            self.stops.push(Stop { cause: Cause::Unless(self.named(t, &rule)), said: said[first].clone() });
            bad.retain(|w| !self.space.breaks(&self.space.states[*w], t, &rule));
            self.space.tables[t].rules.push(rule);
        }
        for w in bad {
            let Some((t, c, value)) = self.changed(w).filter(|(t, c, v)| !self.space.tables[*t].columns[*c].barred.contains(v))
            else {
                continue;
            };
            let table = &mut self.space.tables[t];
            table.columns[c].barred.push(value);
            let column = format!("{}.{}", self.project.nodes[table.node].name, table.columns[c].name);
            let text = table.columns[c].pool[value as usize].clone().unwrap_or_else(|| "NULL".to_string());
            // a text that is no number stops the run, as it should, and so does a number that is too large for a cast, unless it is one that
            // the SQL talks about
            let large = ["Could not cast value", "out of range for the destination type", "value is out of range"]
                .iter()
                .any(|s| said[&w].contains(s))
                && self.values.odd.contains(&((t, c), text.clone()));
            if garbage(&said[&w]) && (textual(&table.columns[c].kind) || large) {
                if !self.values.strict.iter().any(|s| s.column == (t, c)) {
                    self.values.strict.push(Strict { column: (t, c), value: text, said: said[&w].clone() });
                }
                continue;
            }
            let known = self.stops.iter_mut().find_map(|s| match &mut s.cause {
                Cause::Values(name, values) if *name == column => Some(values),
                _ => None,
            });
            match known {
                Some(values) => values.push(text),
                None => self.stops.push(Stop { cause: Cause::Values(column, vec![text]), said: said[&w].clone() }),
            }
        }
    }

    /// The table, the column and the new value, if a state was reached by changing this value and nothing else.
    fn changed(&self, world: usize) -> Option<(usize, usize, u8)> {
        let (_, Step::Change { from, to }) = self.space.steps[world] else { return None };
        let table = &self.space.tables[to.0 as usize];
        let (old, new) = (&table.rows[from.1 as usize], &table.rows[to.1 as usize]);
        let mut found = (0..new.len()).filter(|c| old[*c] != new[*c]);
        found.next().filter(|_| found.next().is_none()).map(|c| (to.0 as usize, c, new[c]))
    }

    /// Values that no test on the way lets through are not worth a try, unless another value only has to fit, in the same row or in one that
    /// belongs to it. A value that looks for a partner may find one later.
    fn spare(&mut self) -> Res<()> {
        type Changed = (usize, usize, u8);
        /// The value that is tried, the columns that change with it, and the state that this gives.
        type Try = (Option<Changed>, Vec<(usize, usize)>, u32);
        let (mut out, mut fine): (BTreeMap<Changed, usize>, HashSet<Changed>) = Default::default();
        for w in 0..self.seen.len() {
            match (self.seen[w], self.changed(w)) {
                (Seen::Barred, Some(one)) => drop(out.entry(one).or_insert(w)),
                (Seen::Fine, Some(one)) => drop(fine.insert(one)),
                _ => {}
            }
        }
        out.retain(|one, _| {
            let column = &self.space.tables[one.0].columns[one.1];
            !fine.contains(one) && (!column.shared || column.pool[one.2 as usize].is_none())
        });
        let mut tries: Vec<Try> = vec![];
        let most = 3000 / out.len().max(1);
        for (one, w) in &out {
            let (state, Step::Change { to, .. }) = (self.space.states[*w].clone(), self.space.steps[*w].1) else { continue };
            let (mut here, mut there) = (vec![], vec![]);
            for row in &state {
                let columns = self.space.tables[row.0 as usize].columns.iter().enumerate();
                for (c, column) in columns.filter(|(c, _)| (*row, *c) != (to, one.1)) {
                    let values = (0..column.usual() as u8).filter(|v| !column.barred.contains(v));
                    if *row == to { &mut here } else { &mut there }.extend(values.map(|v| (*row, (c, v))));
                }
            }
            let mut luck = Luck(8);
            there.sort_by_cached_key(|_| (luck.next() * 1e9) as u64);
            let changes = here.into_iter().chain(there).map(|(row, change)| (row.0, change.0, Move::Change(row, change, None)));
            let made: Vec<(u8, usize, (State, Step))> =
                changes.filter_map(|(t, c, change)| Some((t, c, self.space.make(&state, change)?))).take(most).collect();
            tries.extend(
                made.into_iter()
                    .map(|(t, c, (next, step))| (Some(*one), vec![(t as usize, c)], self.space.add(next, *w as u32, step, 2))),
            );
        }
        // a row may also stand beside another one only if something in it is different that nobody but the test looks at
        let mut lonely: Vec<(usize, u32, Place)> = vec![];
        for w in (0..self.seen.len()).filter(|w| self.seen[*w] == Seen::Barred) {
            let (_, Step::Arrive { row, like: Some(like) }) = self.space.steps[w] else { continue };
            let table = &self.space.tables[row.0 as usize];
            let apart = table.rows[row.1 as usize].iter().zip(&table.rows[like.1 as usize]).filter(|(a, b)| a != b).count();
            lonely.push((apart, w as u32, row));
        }
        lonely.sort_unstable();
        for (_, w, row) in lonely.into_iter().take(40) {
            let state = self.space.states[w as usize].clone();
            let columns = self.space.tables[row.0 as usize].columns.iter().enumerate().filter(|(_, c)| !c.live);
            let values = columns.flat_map(|(c, column)| {
                (0..column.usual() as u8).filter(|v| !column.barred.contains(v)).map(move |v| (c, v)).collect::<Vec<_>>()
            });
            for change in values.collect::<Vec<_>>() {
                if let Some((next, step)) = self.space.make(&state, Move::Change(row, change, None)) {
                    tries.push((None, vec![(row.0 as usize, change.0)], self.space.add(next, w, step, 2)));
                }
            }
        }
        for round in 0..2 {
            if !tries.is_empty() {
                self.more(self.seen.len())?;
                // a column that only a test looks at keeps its value, unless another one lets something through that matters
                for (one, places, _) in tries.drain(..).filter(|t| self.seen[t.2 as usize] == Seen::Fine) {
                    places.into_iter().for_each(|(t, c)| self.space.tables[t].columns[c].live = true);
                    fine.extend(one);
                }
            }
            // some tests want the same in several columns
            for (one, w) in out.iter().filter(|(one, _)| round == 0 && !fine.contains(one)) {
                let (state, Step::Change { to, .. }) = (self.space.states[*w].clone(), self.space.steps[*w].1) else { continue };
                let table = &self.space.tables[one.0];
                let mut row = table.rows[to.1 as usize].clone();
                let same = |c: &Column| {
                    let place = c.pool[..c.usual()].iter().position(|v| *v == table.columns[one.1].pool[one.2 as usize])? as u8;
                    (!c.barred.contains(&place)).then_some(place)
                };
                let others = table.columns.iter().enumerate().filter(|(c, _)| *c != one.1);
                let others: Vec<(usize, u8)> = others.filter_map(|(c, column)| Some((c, same(column)?))).collect();
                others.iter().for_each(|(c, v)| row[*c] = *v);
                if let Some((next, step)) = self.space.exchange(&state, to, row).filter(|_| others.len() > 1) {
                    let places = others.into_iter().map(|(c, _)| (one.0, c)).collect();
                    tries.push((Some(*one), places, self.space.add(next, *w as u32, step, 2)));
                }
            }
        }
        for (t, c, value) in out.into_keys().filter(|one| !fine.contains(one)) {
            let barred = &mut self.space.tables[t].columns[c].barred;
            if !barred.contains(&value) {
                barred.push(value);
            }
        }
        Ok(())
    }

    /// Many tests have SQL of their own, and nobody knows what they ask for. But where a test on the way fails whenever a database breaks some
    /// rule, what is drawn by lot had better keep to that rule.
    fn learn(&mut self) {
        let all = |seen: Seen| (0..self.seen.len()).filter(|w| self.seen[*w] == seen).collect::<Vec<usize>>();
        let (barred, fine) = (all(Seen::Barred), all(Seen::Fine));
        if barred.is_empty() {
            return;
        }
        self.guess();
        let mut habits: Vec<(usize, Rule)> = vec![];
        for Guess { table, rule, .. } in &self.guesses {
            let breaks = |w: &&usize| self.space.breaks(&self.space.states[**w], *table, rule);
            let known =
                matches!(rule, Rule::Unique(..) | Rule::Related(..) | Rule::Fixed(..) | Rule::Compared(..) | Rule::Known(..));
            if known && barred.iter().filter(breaks).take(3).count() == 3 && !fine.iter().any(|w| breaks(&w)) {
                habits.push((*table, rule.clone()));
            }
        }
        self.guesses.clear();
        habits.into_iter().for_each(|(t, rule)| self.space.tables[t].habits.push(rule));
    }

    pub fn fine(&self) -> impl Iterator<Item = u32> {
        (0..self.seen.len() as u32).filter(|w| self.seen[*w as usize] == Seen::Fine)
    }

    /// Every state within this many steps was tried.
    pub fn full(&self) -> u8 {
        let missed = (0..self.seen.len()).filter(|w| self.seen[*w] == Seen::Not).map(|w| self.space.depth[w]).min();
        missed.map_or(self.space.full, |depth| self.space.full.min(depth.saturating_sub(1)))
    }

    pub fn inside(&self, node: usize) -> bool {
        self.inputs.contains(&node) || self.views.contains(&node)
    }

    /// The models that are computed in every world.
    pub fn lifted(&self) -> impl Iterator<Item = usize> {
        self.views.iter().copied().filter(|v| !self.always.contains_key(v))
    }

    /// The engine's table for a node inside.
    pub fn table(&self, node: usize) -> String {
        self.table_in(node, Mode::Plain)
    }

    pub fn table_in(&self, node: usize, mode: Mode) -> String {
        match self.inputs.iter().position(|n| *n == node) {
            Some(i) => {
                let name = match mode {
                    Mode::Plain | Mode::Early => "t",
                    Mode::Turned => "u",
                    Mode::Mixed => "x",
                };
                format!("sin.{name}{i}")
            }
            None if self.always.contains_key(&node) => format!("sin.each{node}"),
            None => {
                let name = match mode {
                    Mode::Plain => "v",
                    Mode::Turned => "r",
                    Mode::Mixed => "y",
                    Mode::Early => "early",
                };
                format!("sin.{name}{}", self.views.iter().position(|n| *n == node).unwrap())
            }
        }
    }

    /// SQL that reads one world of each table. `place` says for a node which table of the engine it is, and which world.
    pub fn inner(&self, sql: &str, mode: Mode, place: impl Fn(usize) -> (String, String)) -> String {
        let nodes = self.inputs.iter().chain(&self.views).filter(|n| !self.project.nodes[**n].tags.is_empty());
        let tables = nodes.map(|n| {
            let (table, world) = place(*n);
            let one = if self.always.contains_key(n) {
                format!("sin.{}{n}", if mode == Mode::Early { "past" } else { "always" })
            } else {
                format!("(select * exclude ({W}) from {table} where {W} = {world})")
            };
            (self.project.nodes[*n].tags.as_slice(), one)
        });
        Sql::new(sql).redirect(&tables.collect::<Vec<_>>())
    }

    /// The same SQL for all worlds of a range at once. Every table names the range as well: DuckDB would otherwise be free to send the
    /// other worlds through the SQL first, and stop at something that is wrong there.
    pub fn lift(&self, sql: &str, mode: Mode, worlds: &str, from: usize, to: usize) -> String {
        let placed = Sql::new(sql).placed();
        let sql = placed.as_deref().unwrap_or(sql);
        let inner = self.inner(sql, mode, |n| (self.table_in(n, mode), format!("_sin.w and {W} >= {from} and {W} < {to}")));
        format!(
            "select _sin.w as {W}, _sin_q.* from (from {worlds} where w >= {from} and w < {to}) _sin, lateral ({inner}\n) _sin_q"
        )
    }

    /// Does another model read the table of this one?
    fn read(&self, node: usize) -> bool {
        self.lifted().any(|v| self.project.nodes[v].parents.contains(&node))
    }

    /// Does another model read the table of this one, and nothing says in which order its rows lie?
    pub fn loose(&self, node: usize) -> bool {
        self.read(node) && !self.order.contains_key(&node)
    }

    /// Where a model gives the same for the opposite order of its input, its own table gets the opposite order as well: a join or a group
    /// inside may have lost the one of what it read.
    fn reverse(&mut self, plain: &str, turned: &str, from: usize) -> Res<()> {
        let apart: Vec<String> = self.different(plain, turned)?.iter().map(u32::to_string).collect();
        let same = format!("{W} >= {from} and {W} not in (select {})", numbers(&apart.join(","), "int"));
        let sql = format!(
            "delete from {turned} where {same};\ninsert into {turned} from {plain} where {same} order by {W}, rowid desc"
        );
        self.engine.ask(&sql).map(drop)
    }

    /// Rows with their world and position go in as lists of numbers, so the engine needs no access to files.
    /// `from` is the number of the first state; if it is not 0, the others stay.
    fn load(&mut self, states: &[State], from: usize) -> Res<()> {
        self.mirror = false;
        self.shaky.clear();
        self.mixed.clear();
        let make =
            |table: &str| if from == 0 { format!("create or replace table {table} as") } else { format!("insert into {table}") };
        let mut sql = format!("{} select range::int as w from range({from}, {});\n", make("sin.worlds"), from + states.len());
        for (t, table) in self.space.tables.iter().enumerate() {
            let (mut worlds, mut rows) = (String::new(), String::new());
            for (w, state) in states.iter().enumerate() {
                for (_, r) in state.iter().filter(|p| p.0 as usize == t) {
                    let _ = write!(worlds, "{},", from + w);
                    let _ = write!(rows, "{r},");
                }
            }
            // many more rows were thought of than there are in these states
            let used: BTreeSet<u32> = states.iter().flatten().filter(|p| p.0 as usize == t).map(|p| p.1).collect();
            let mut cells = String::new();
            let mut names = String::new();
            for (c, column) in table.columns.iter().enumerate() {
                let twin = column.twin;
                let of = &table.columns[twin];
                let pool: Vec<String> =
                    of.pool.iter().map(|v| literal(if v.is_some() { v } else { &of.open }, &column.kind)).collect();
                let value = if pool.len() == 1 { pool[0].clone() } else { format!("([{}])[_sin_c{twin} + 1]", pool.join(", ")) };
                let _ = match &column.echo {
                    Some((first, other)) => write!(
                        names,
                        ", if(_sin_c{first} > 0, {}, {value}) as {}",
                        literal(&Some(other.clone()), &column.kind),
                        quote(&column.name)
                    ),
                    None => write!(names, ", {value} as {}", quote(&column.name)),
                };
                if pool.len() == 1 || twin != c {
                    continue;
                }
                let list: Vec<String> = used.iter().map(|r| table.rows[*r as usize][c].to_string()).collect();
                let _ = write!(cells, ", {} as _sin_c{c}", numbers(&list.join(","), "bigint"));
            }
            let _ = write!(
                sql,
                "create or replace table sin.rows as select _sin_r{names} from (select {} as _sin_r{cells});
                 create or replace table sin.places as select {} as w, {} as _sin_r;
                 {} select p.w as {W}, r.* exclude (_sin_r) from sin.places p join sin.rows r using (_sin_r) order by p.w, _sin_r;\n",
                numbers(&used.iter().map(u32::to_string).collect::<Vec<_>>().join(","), "bigint"),
                numbers(&worlds, "int"),
                numbers(&rows, "bigint"),
                make(&format!("sin.t{t}")),
            );
        }
        self.engine.ask(&sql).map(drop)
    }

    /// Creates the tables for the models, still empty: DuckDB says here whether it understands the SQL.
    fn compile(&mut self) -> Res<()> {
        for v in self.views.clone() {
            let none = self.lift(&self.sql[&v], Mode::Plain, "sin.worlds", 0, 0);
            let sql = if self.always.contains_key(&v) {
                format!(
                    "create or replace view {} as select w as {W}, _sin_a.* from sin.worlds, sin.always{v} _sin_a",
                    self.table(v)
                )
            } else {
                format!("create or replace table {} as {none} limit 0", self.table(v))
            };
            let of = |e: String| if v == self.model { e } else { format!("{}: {e}", self.project.nodes[v].name) };
            self.engine.ask(&sql).map_err(of)?;
            if let Some(other) = Sql::new(&self.sql[&v]).swapped().filter(|_| !self.always.contains_key(&v)) {
                let columns = self.columns(&format!("({})", self.lift(&other, Mode::Plain, "sin.worlds", 0, 0)));
                if columns.is_ok_and(|c| self.columns(&self.table(v)).is_ok_and(|own| own == c)) {
                    self.swapped.insert(v, other);
                }
            }
            // it can also be sorted by something that its table does not have
            if let Some(by) = Sql::new(&self.sql[&v]).order().filter(|_| self.read(v)) {
                let by = if by.to_ascii_lowercase().starts_with("all") { by } else { format!("_sin.w, {by}") };
                if self.engine.ask(&format!("{none} order by {by} limit 0")).is_ok() {
                    self.order.insert(v, format!("order by {by}"));
                }
            }
        }
        Ok(())
    }

    fn patience(&self, tries: usize, time: Duration) -> Patience {
        Patience { tries, until: self.engine.worked() + time }
    }

    /// Sends the worlds of a range through all models, one model after the other. Where one of them stops the run, the halves are tried, as
    /// long as there is patience, and what stops is not sent to the next one. With `sift`, a value that stops the run by itself is not tried
    /// a second time. Returns whether every world got an answer.
    fn run(
        &mut self,
        mode: Mode,
        from: usize,
        to: usize,
        mut patience: Patience,
        sift: bool,
        said: &mut HashMap<usize, String>,
    ) -> Res<bool> {
        let mut going: Vec<bool> = (from..to).map(|w| mode == Mode::Plain || self.seen[w] == Seen::Fine).collect();
        let mut whole = true;
        self.engine
            .ask(&format!("create or replace table sin.going as select w from sin.worlds where w >= {from} and w < {to}"))?;
        for v in self.lifted().collect::<Vec<_>>() {
            let mut ranges = vec![(from, to)];
            while let Some((a, b)) = ranges.pop() {
                let left: Vec<usize> = (a..b).filter(|w| going[*w - from]).collect();
                let Some(end) = left.last() else { continue };
                let all = self.lift(self.query(v, mode), mode, "sin.going", left[0], end + 1);
                let sql =
                    format!("insert into {} {all} {}", self.table_in(v, mode), self.order.get(&v).map_or("", String::as_str));
                let Err(e) = self.engine.ask(&sql) else { continue };
                let mut out = vec![];
                if left.len() == 1 {
                    said.insert(left[0], e.lines().next().unwrap_or_default().to_string());
                    out.push(left[0]);
                    if let Some((t, c, value)) = if sift { self.changed(left[0]) } else { None } {
                        let has = |w: &usize| {
                            self.space.states[*w]
                                .iter()
                                .any(|p| p.0 as usize == t && self.space.tables[t].rows[p.1 as usize][c] == value)
                        };
                        out.extend((from..to).filter(|w| going[*w - from] && *w != left[0]).filter(has));
                    }
                } else if patience.tries == 0 || self.engine.worked() > patience.until {
                    out = left;
                } else {
                    patience.tries -= 1;
                    let middle = left[left.len() / 2];
                    ranges.extend([(middle, b), (a, middle)]);
                }
                if !out.is_empty() {
                    whole &= out.len() == 1;
                    out.iter().for_each(|w| going[*w - from] = false);
                    let list = numbers(&out.iter().map(usize::to_string).collect::<Vec<_>>().join(","), "int");
                    // as long as their rows are there, DuckDB may stop at them again, and others would have to be tried one by one
                    let tables = self.inputs.iter().copied().chain(self.lifted());
                    let tables = tables.filter(|_| mode == Mode::Plain).map(|n| self.table(n));
                    let drops: String = tables.map(|t| format!("delete from {t} where {W} in (select {list});\n")).collect();
                    self.engine.ask(&format!("{drops}delete from sin.going where w in (select {list})"))?;
                }
            }
            if mode == Mode::Turned && self.loose(v) {
                self.reverse(&self.table(v), &self.table_in(v, mode), from)?;
            }
        }
        if mode == Mode::Plain {
            for w in from..to {
                self.seen[w] = if going[w - from] {
                    Seen::Fine
                } else if said.contains_key(&w) {
                    Seen::Stops
                } else {
                    Seen::Not
                };
            }
        }
        Ok(whole)
    }

    pub fn worlds(&mut self, sql: &str) -> Res<Vec<u32>> {
        Ok(self.engine.ask(sql)?.iter().filter_map(|row| row["w"].as_u64()).map(|w| w as u32).collect())
    }

    /// The worlds in which a test fails, by the SQL that dbt itself would run.
    pub fn failing(&mut self, test: usize) -> Res<Vec<u32>> {
        self.failing_in(test, &self.table(self.model))
    }

    /// The same with another table in the place of the model.
    pub fn failing_in(&mut self, test: usize, table: &str) -> Res<Vec<u32>> {
        Ok(self.outcome(test, &[(self.model, table.to_string())])?.fails)
    }

    /// A test can stop itself, as a cast in it does at a text that is no number. It says nothing about such a world, and is asked about the
    /// others alone. `others` are tables of the engine that it reads in the place of some models.
    pub fn outcome(&mut self, test: usize, others: &[(usize, String)]) -> Res<Outcome> {
        if let Some(why) = &self.project.tests[test].unfit {
            return Err(why.clone());
        }
        let reads: Vec<usize> = self.project.tests[test].reads.iter().copied().filter(|n| !self.always.contains_key(n)).collect();
        let place = |n: &usize| (*n, others.iter().find(|o| o.0 == *n).map_or_else(|| self.table(*n), |o| o.1.clone()));
        let tables: BTreeMap<usize, String> = reads.iter().map(place).collect();
        let said = match self.ask(test, self.since, self.seen.len(), &tables) {
            Ok(fails) => return Ok(Outcome { fails, ..Outcome::default() }),
            Err(said) => said,
        };
        let hopeless = ["Binder Error", "Catalog Error", "Parser Error"].iter().any(|e| said.starts_with(e));
        if hopeless || self.stubborn.contains(&test) {
            return Err(said);
        }
        // copies, from which the worlds that stop can be taken away
        let copies: BTreeMap<usize, String> = reads.iter().map(|n| (*n, format!("sin.asked{n}"))).collect();
        for n in &reads {
            self.engine.ask(&format!("create or replace table {} as select * from {}", copies[n], tables[n]))?;
        }
        let worlds = self.worlds(&format!("select w from sin.worlds where w >= {} order by 1", self.since))?;
        let mut found = Outcome { said: said.lines().next().unwrap_or_default().to_string(), ..Outcome::default() };
        let mut ranges = vec![(0, worlds.len())];
        let mut patience = self.patience(200, self.second * 2);
        while let Some((a, b)) = ranges.pop() {
            let left: Vec<u32> = worlds[a..b].iter().copied().filter(|w| !found.halts.contains(w)).collect();
            let (Some(first), Some(last)) = (left.first(), left.last()) else { continue };
            let said = match self.ask(test, *first as usize, *last as usize + 1, &copies) {
                Ok(fails) => {
                    found.fails.extend(fails.into_iter().filter(|w| !found.halts.contains(w)));
                    continue;
                }
                Err(said) => said.lines().next().unwrap_or_default().to_string(),
            };
            if left.len() > 1 {
                if patience.tries == 0 || self.engine.worked() > patience.until {
                    self.stubborn.insert(test);
                    return Err(said);
                }
                patience.tries -= 1;
                ranges.extend([((a + b) / 2, b), (a, (a + b) / 2)]);
                continue;
            }
            // DuckDB names the value that it does not like, and will not like it in other worlds either
            let mut same = vec![*first];
            let columns = copies.values().map(|t| Ok((t, self.columns(t)?))).collect::<Res<Vec<_>>>()?;
            let source = |c: &str| said.rsplit_once("source column ").is_some_and(|s| s.1 == c);
            let sure = columns.iter().any(|(_, all)| all.iter().any(|c| source(&c.0)));
            for (table, all) in columns {
                let named = |c: &(String, _)| format!("contains({}, '''' || {}::varchar || '''')", text(&said), quote(&c.0));
                let names: Vec<String> = all.iter().filter(|c| !sure || source(&c.0)).map(named).collect();
                if !names.is_empty() {
                    same.extend(self.worlds(&format!("select distinct {W} as w from {table} where {}", names.join(" or ")))?);
                }
            }
            let list = numbers(&same.iter().map(u32::to_string).collect::<Vec<_>>().join(","), "int");
            for table in copies.values() {
                self.engine.ask(&format!("delete from {table} where {W} in (select {list})"))?;
            }
            found.halts.extend(same);
        }
        if found.halts.len() == worlds.len() { Err(said) } else { Ok(found) }
    }

    /// Asks a test about a range of worlds, with these tables of the engine in the place of what it reads.
    fn ask(&mut self, test: usize, from: usize, to: usize, tables: &BTreeMap<usize, String>) -> Res<Vec<u32>> {
        let test = &self.project.tests[test];
        let world = format!("_sin.w and {W} >= {from} and {W} < {to}");
        let place = |n: usize| (tables.get(&n).cloned().unwrap_or_else(|| self.table(n)), world.clone());
        let sql = self.inner(&Sql::new(&test.sql).stop_clock(self.when.clock.today), Mode::Plain, place);
        let limit = test.limit.map_or(String::new(), |n| format!("limit {n}\n"));
        self.worlds(&format!(
            "select _sin.w as w from (select w from sin.worlds where w >= {from} and w < {to}) _sin, lateral (select {} as f from ({sql}\n{limit}) dbt_internal_test) _sin_q where _sin_q.f {} order by 1",
            test.fails, test.wrong
        ))
    }

    /// Does a test fail in a state that was evaluated alone?
    pub fn fails(&mut self, test: usize, world: u32) -> Res<bool> {
        let test = &self.project.tests[test];
        let place = |n| (self.single(n), world.to_string());
        let sql = self.inner(&Sql::new(&test.sql).stop_clock(self.when.clock.today), Mode::Plain, place);
        let limit = test.limit.map_or(String::new(), |n| format!("limit {n}\n"));
        let sql = format!(
            "select 1 as yes from (select {} as f from ({sql}\n{limit}) dbt_internal_test) where f {}",
            test.fails, test.wrong
        );
        Ok(!self.engine.ask(&sql)?.is_empty())
    }

    /// The SQL of a model, with the clock stopped.
    pub fn text(&self, node: usize) -> String {
        self.sql[&node].clone()
    }

    /// Puts the input tables beside themselves with their rows in the opposite order.
    pub fn turn(&mut self) -> Res<()> {
        if !std::mem::replace(&mut self.mirror, true) {
            let copy = |n: &usize| {
                format!(
                    "create or replace table {} as from {} order by {W}, rowid desc;",
                    self.table_in(*n, Mode::Turned),
                    self.table(*n)
                )
            };
            let all: String = self.inputs.iter().map(copy).collect();
            self.engine.ask(&all)?;
        }
        Ok(())
    }

    /// Evaluates one state alone, with the SQL as it is. Whatever people get to see comes from here.
    pub fn alone(&mut self, world: u32, mode: Mode) -> Res<()> {
        self.alone_by(world, mode, mode, "")
    }

    /// The SQL of a model. For the opposite order, the parts of a `union all` change places as well.
    fn query(&self, node: usize, mode: Mode) -> &str {
        match mode {
            Mode::Early => &self.past[&node],
            Mode::Turned => self.swapped.get(&node).unwrap_or(&self.sql[&node]),
            _ => &self.sql[&node],
        }
    }

    /// The same, with an order for the tables of the models that do not say one.
    pub fn alone_by(&mut self, world: u32, mode: Mode, text: Mode, order: &str) -> Res<()> {
        if mode == Mode::Turned {
            self.turn()?;
        }
        for v in self.lifted().collect::<Vec<_>>() {
            let sql = self.inner(self.query(v, text), mode, |n| (self.single_in(n, mode), world.to_string()));
            let (table, loose) = (self.single_in(v, mode), self.loose(v));
            let order = if loose { order } else { "" };
            self.engine.ask(&format!(
                "create or replace table {table} as select {world}::int as {W}, _sin_q.* from ({sql}\n) _sin_q {order}"
            ))?;
            if mode == Mode::Turned && loose {
                self.reverse(&self.single(v), &table, 0)?;
            }
        }
        Ok(())
    }

    /// The table of a state that was evaluated alone.
    pub fn single(&self, node: usize) -> String {
        self.single_in(node, Mode::Plain)
    }

    pub fn single_in(&self, node: usize, mode: Mode) -> String {
        let table = self.table_in(node, mode);
        if self.lifted().any(|v| v == node) { table.replacen("sin.", "sin.one_", 1) } else { table }
    }

    /// Does a state give the same alone as among the others? It may give something else only if the order of the rows decides.
    fn faithful(&mut self, world: u32) -> Res<bool> {
        let Some(v) = self.unlike(world)? else { return Ok(true) };
        self.any_order(world, v)
    }

    /// The first model that gives something else in a state that is computed alone. The state is in the tables `sin.one_…` afterwards.
    pub fn unlike(&mut self, world: u32) -> Res<Option<usize>> {
        self.alone(world, Mode::Plain)?;
        for v in self.lifted().collect::<Vec<_>>() {
            self.engine
                .ask(&format!("create or replace table sin.shown as select * from {} where {W} = {world}", self.table(v)))?;
            if !self.different(&self.single(v), "sin.shown")?.is_empty() {
                return Ok(Some(v));
            }
        }
        Ok(None)
    }

    /// The worlds in which a table holds the same rows as in this one.
    pub fn like(&mut self, table: &str, world: usize) -> Res<Vec<u32>> {
        let row: Vec<String> = self.columns(table)?.iter().map(|c| quote(&c.0)).collect();
        let all = digest(table, &row.join(", "));
        self.worlds(&format!(
            "select a.{W} as w from {all} a join {all} b on b.{W} = {world} and a.n = b.n and a.h = b.h order by 1"
        ))
    }

    /// How far the rows get in each world: the models that give some, and in the first one that gives none anywhere, the `with` that do.
    pub fn reach(&mut self, worlds: usize) -> Res<Vec<usize>> {
        let mut far = vec![0; worlds];
        for v in self.lifted().collect::<Vec<_>>() {
            let full = self.worlds(&format!("select distinct {W} as w from {}", self.table(v)))?;
            full.iter().for_each(|w| far[*w as usize] += 100);
            if full.is_empty() {
                for (_, step) in Sql::new(&self.sql[&v]).steps() {
                    let sql =
                        format!("select distinct {W} as w from ({})", self.lift(&step, Mode::Plain, "sin.worlds", 0, worlds));
                    // where one of them stops, the others still show the way
                    self.worlds(&sql).unwrap_or_default().iter().for_each(|w| far[*w as usize] += 1);
                }
                break;
            }
        }
        Ok(far)
    }

    /// The states in which a model depends on the order in which the rows happen to lie: it runs again on the same rows, last ones first. If
    /// that makes no difference, they are shuffled in some of the states.
    pub fn unsteady(&mut self, node: usize) -> Res<HashSet<u32>> {
        if self.always.contains_key(&node) {
            return Ok(HashSet::new());
        }
        if self.turned.is_none() {
            self.turn()?;
            self.turned = Some(self.again(Mode::Turned, "when the rows lie in the opposite order")?);
        }
        let all = self.since == 0;
        if let Some(worlds) = self.shaky.get(&node).filter(|_| all) {
            return Ok(worlds.clone());
        }
        let mut worlds: HashSet<u32> =
            self.different(&self.table(node), &self.table_in(node, Mode::Turned))?.into_iter().collect();
        worlds.extend(self.turned.iter().flatten().filter(|w| self.seen[**w as usize] == Seen::Fine));
        if all {
            if worlds.is_empty() {
                worlds = self.shuffled(node)?;
            }
            self.shaky.insert(node, worlds.clone());
        }
        Ok(worlds)
    }

    /// Does the SQL of a model, or of one before it, read the clock?
    pub fn clocked(&self) -> bool {
        self.views.iter().any(|v| self.sql[v] != self.past[v])
    }

    /// The models are there as they were on the day before as well. Returns the states in which that is not so, as the run stops then.
    pub fn earlier(&mut self) -> Res<HashSet<u32>> {
        if self.early.is_none() {
            let always: Vec<usize> = self.views.iter().copied().filter(|v| self.always.contains_key(v)).collect();
            let tables: Vec<(&[String], String)> =
                always.iter().map(|n| (self.project.nodes[*n].tags.as_slice(), format!("sin.past{n}"))).collect();
            for v in &always {
                let sql = Sql::new(&self.past[v]).redirect(&tables);
                self.engine.ask(&format!("create or replace table sin.past{v} as {sql}"))?;
            }
            self.early = Some(self.again(Mode::Early, "on the day before")?);
        }
        Ok(self.early.clone().unwrap_or_default())
    }

    /// Computes the models of all states once more, in another way. Returns the states in which the run stops then.
    fn again(&mut self, mode: Mode, when: &str) -> Res<HashSet<u32>> {
        for v in self.lifted().collect::<Vec<_>>() {
            let (table, new) = (self.table(v), self.table_in(v, mode));
            self.engine.ask(&format!("create or replace table {new} as from {table} limit 0"))?;
        }
        let (mut said, patience) = (HashMap::new(), self.patience(300, self.second * 10));
        if !self.run(mode, 0, self.seen.len(), patience, false, &mut said)? {
            let why = said.into_values().next().unwrap_or_default();
            return Err(format!("the run stops too often {when}: {why}"));
        }
        Ok(said.into_keys().map(|w| w as u32).collect())
    }

    /// An input table with the names that its columns have in the expressions of the SQL.
    pub fn called(&self, t: usize) -> String {
        let columns = self.space.tables[t].columns.iter().enumerate();
        let columns: String =
            columns.map(|(c, column)| format!(", {} as {}", quote(&column.name), column_name((t, c)))).collect();
        format!("(select {W}{columns} from {})", self.table(self.inputs[t]))
    }

    /// The columns of a table in the engine, in lower case, with their types.
    pub fn columns(&mut self, table: &str) -> Res<Vec<(String, String)>> {
        let rows = self.engine.ask(&format!(
            "select column_name as name, column_type as kind from (describe {table}) where column_name <> '{W}'"
        ))?;
        Ok(rows
            .iter()
            .filter_map(|c| Some((c["name"].as_str()?.to_ascii_lowercase(), c["kind"].as_str()?.to_string())))
            .collect())
    }

    /// The worlds in which two tables do not hold the same rows. Their order does not count, a number is a number whatever its type is, and
    /// a double counts to the twelfth digit, which may be the last one that a sum has right. Columns that only one of the tables has are left out.
    pub fn different(&mut self, a: &str, b: &str) -> Res<Vec<u32>> {
        self.differing(a, b, None)
    }

    /// The same for some of the columns. Without any, only the number of rows counts.
    pub fn differing(&mut self, a: &str, b: &str, only: Option<&[String]>) -> Res<Vec<u32>> {
        let row = self.row(a, b, only)?;
        let digest = |table: &str| digest(&self.asked_of(table), &row);
        let sql = format!(
            "select coalesce(a.{W}, b.{W}) as w from {} a full join {} b on a.{W} = b.{W} where a.n is distinct from b.n or a.h is distinct from b.h order by 1",
            digest(a),
            digest(b)
        );
        self.worlds(&sql)
    }

    /// The columns that two tables have in common, written so that values which count as equal are equal.
    pub fn row(&mut self, a: &str, b: &str, only: Option<&[String]>) -> Res<String> {
        let kinds: [HashMap<String, String>; 2] =
            [self.columns(a)?.into_iter().collect(), self.columns(b)?.into_iter().collect()];
        let mut names: Vec<&String> =
            kinds[0].keys().filter(|n| kinds[1].contains_key(*n) && only.is_none_or(|only| only.contains(n))).collect();
        names.sort();
        let cells: Vec<String> = names.iter().map(|n| cell(&quote(n), &kinds[0][*n], &kinds[1][*n], 0)).collect();
        Ok(if cells.is_empty() { "0".to_string() } else { cells.join(", ") })
    }
}

/// Written so that two values which count as equal are equal, whichever of the two types they have.
fn cell(value: &str, a: &str, b: &str, depth: usize) -> String {
    let double = |kind: &str| kind == "DOUBLE" || kind == "FLOAT";
    let nested = |kind: &str| kind.ends_with(']') || kind.contains('(') && !kind.starts_with("DECIMAL");
    match (class(a), class(b)) {
        // DuckDB gives the same hash for [NULL] and for []
        _ if nested(a) || nested(b) => format!("{}::varchar", parts(value, a, b, depth).unwrap_or(value.to_string())),
        _ if a == b && !double(a) => value.to_string(),
        (Class::Int, Class::Int) => format!("{value}::hugeint"),
        // two decimals are the same if every digit is
        (Class::Int | Class::Float, Class::Int | Class::Float) if !double(a) && !double(b) => {
            format!(
                "case when contains({value}::varchar, '.') then rtrim(rtrim({value}::varchar, '0'), '.') else {value}::varchar end"
            )
        }
        (Class::Float, _) | (_, Class::Float) => {
            let number = format!("try_cast({value} as double)");
            format!(
                "case when {number} is null then {value}::varchar when abs({number}) < 1e-9 then '0' else printf('%.11e', {number}) end"
            )
        }
        (Class::Date | Class::Time, Class::Date | Class::Time) => format!("{value}::timestamp"),
        _ => format!("{value}::varchar"),
    }
}

/// The same for each number in a list, a struct or a map, if the two have the same shape and doubles in them.
fn parts(value: &str, a: &str, b: &str, depth: usize) -> Option<String> {
    if ![a, b].iter().any(|kind| kind.contains("DOUBLE") || kind.contains("FLOAT")) {
        return None;
    }
    if let (Some(a), Some(b)) = (element(a), element(b)) {
        let one = format!("_sin_e{depth}");
        return Some(format!("list_transform({value}, lambda {one}: {})", cell(&one, a, b, depth + 1)));
    }
    if let (Some(a), Some(b)) = (entry(a), entry(b)) {
        let rows = |(key, value)| format!("STRUCT(\"key\" {key}, \"value\" {value})[]");
        return parts(&format!("map_entries({value})"), &rows(a), &rows(b), depth);
    }
    let (a, b) = (members(a), members(b));
    let alike = !a.is_empty() && a.iter().map(|m| &m.0).eq(b.iter().map(|m| &m.0));
    let field = |((name, a), (_, b)): (&(String, String), &(String, String))| {
        format!("{} := {}", quote(name), cell(&format!("{value}.{}", quote(name)), a, b, depth))
    };
    let fields: Vec<String> = a.iter().zip(&b).map(field).collect();
    alike.then(|| format!("if({value} is null, null, struct_pack({}))", fields.join(", ")))
}
