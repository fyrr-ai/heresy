//! The state space: small databases, and the steps that lead from one to the next.
//! A state is what a few tables contain. A step is one thing that happens to data: a row arrives, is gone, or changes.
use crate::project::Project;
use crate::values::{further, moment};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A row holds, for each column, the place of its value in the pool of that column.
pub type Row = Vec<u8>;
/// Which table, and which of the rows made for it.
pub type Place = (u8, u32);
/// The rows of a database, sorted; a row that is there twice is listed twice.
pub type State = Vec<Place>;

pub struct Column {
    pub name: String, // in lower case
    pub kind: String,
    pub pool: Vec<Option<String>>, // the most ordinary value first, NULL last of those for steps if it is allowed
    pub barred: Vec<u8>,           // values that stop the run or that a test on the way does not let through
    pub live: bool,                // the SQL mentions it, so its value can matter
    pub shared: bool,              // another table has a column that it is compared with
    pub free: bool,                // nobody has a list of the values that it can have
    pub rest: usize,               // so many values at the end are not for steps, but for a branch or a table with many rows
    pub echo: Option<(usize, String)>, // it goes with that other column: this is there wherever that one has not its first value
    pub stands: bool,              // for others that are only passed on as well, so what is said of it is said of all of them
    pub twin: usize,               // the column that always has the same value: itself, or another one in a snapshot
    pub open: Option<String>,      // of the end of a version in a snapshot: what stands there instead of NULL
}

impl Column {
    /// So many of its values are for steps.
    pub fn usual(&self) -> usize {
        self.pool.len() - self.rest
    }

    /// The place of a value for a table with many rows.
    pub fn place(&mut self, value: String) -> u8 {
        let known = self.pool.iter().position(|v| v.as_ref() == Some(&value));
        known.unwrap_or_else(|| {
            self.pool.push(Some(value));
            self.rest += 1;
            self.pool.len() - 1
        }) as u8
    }

    /// The values that can be put there.
    pub fn fit(&self) -> impl Iterator<Item = &String> {
        self.pool.iter().enumerate().filter(|(i, _)| !self.barred.contains(&(*i as u8))).filter_map(|(_, v)| v.as_ref())
    }
}

/// A column here and the one in another table that has to be the same, or what a link makes of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pair {
    pub here: usize,
    pub there: usize,
    pub by: Option<usize>,
}

/// What can be promised about a table. The numbers are columns.
#[derive(Clone, PartialEq, Debug)]
pub enum Rule {
    NotNull(usize),
    Unique(Vec<usize>, bool),  // the flag: two NULLs count as the same, as they do in `group by`
    Related(Vec<Pair>, usize), // every row finds a partner in that other table
    Known(usize, Vec<String>),
    Never(usize, Vec<String>),
    Fixed(Vec<usize>, usize), // rows that agree in the first columns agree in the second
    Compared(usize, &'static str, Result<usize, String>), // with another column or with a value
    /// The rows with one key are true from one moment to another, never two at a time. If they are `kept`, each of them ends where the next
    /// one starts, and only the last one has no end. The next one differs in one of the columns that are `checked`.
    History {
        key: Vec<usize>,
        from: usize,
        to: usize,
        kept: bool,
        checked: Vec<usize>,
        dated: bool,
    },
    Filled,
    // these are about expressions of the SQL, by their number in the lab
    Joined {
        other: usize,
        on: Vec<usize>,
        once: Option<Vec<usize>>,
    }, // every row finds one in that other table, or never two that agree in these columns
    Listed {
        what: usize,
        other: usize,
        with: usize,
    }, // it is always there in a table that never changes
    Distinct(Vec<usize>), // no two rows agree in them
    Apart {
        what: Vec<usize>,
        other: usize,
        with: Vec<usize>,
    }, // no row there has the same
    Gives {
        what: usize,
        test: Option<usize>,
    }, // it is always something that this test expects, or at least never NULL
    Short(usize),         // a list never has more than one element
}

pub struct Table {
    pub node: usize,
    pub columns: Vec<Column>,
    pub rules: Vec<Rule>,    // kept in every state; what a pool rules out by itself is not listed
    pub habits: Vec<Rule>,   // where one of these is broken, a test on the way has failed so far
    pub apart: Vec<usize>,   // the columns by which a test on the way to the model tells rows apart
    pub mark: Option<usize>, // the column that says how new a row is, if a later run of the model goes by it
    pub was: Option<usize>,  // the same for the model before a change, if that was another column
    pub rows: Vec<Row>,
    index: HashMap<Row, u32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Start,
    Arrive { row: Place, like: Option<Place> },
    Follow { ended: Place, row: Place }, // a new version of something, and the one before it with its end
    Gone { row: Place },
    Change { from: Place, to: Place },
    Alike { from: Place, to: Place }, // the same change in every row of the table, of which these are the first
    Crowd { table: Option<u8>, rows: usize }, // so many rows at once, in one table or in all that are joined
    Together,                         // a row, and with it what belongs to it in other tables, came or is gone
}

/// One thing that can happen to a database.
pub enum Move {
    First(u8), // a row in a table without any
    Gone(Place),
    Change(Place, (usize, u8), Option<(usize, u8)>), // of one column, or of two at once
    Arrive { like: Place, row: Rc<Row>, change: Option<(usize, u8)> },
    Follow { like: Place, ended: Row, next: Row }, // a version ends, and the next one starts
}

impl Move {
    /// What kind of a move it is, in which table, and in which column.
    fn about(&self) -> (u8, u8, usize) {
        let column = |change: &Option<(usize, u8)>| change.map_or(usize::MAX, |c| c.0);
        match self {
            Move::First(t) => (0, *t, 0),
            Move::Gone(row) => (1, row.0, 0),
            Move::Change(row, (c, _), _) => (2, row.0, *c),
            Move::Arrive { like, change, .. } => (3, like.0, column(change)),
            Move::Follow { like, .. } => (4, like.0, 0),
        }
    }
}

/// The depth of a state from which no step leads any further.
pub const FAR: u8 = u8::MAX;

pub struct Space {
    pub tables: Vec<Table>,
    pub links: Vec<HashMap<String, String>>, // what an expression makes of the values of a column
    pub states: Vec<State>,
    pub steps: Vec<(u32, Step)>, // how each state was first reached
    pub depth: Vec<u8>,
    pub full: u8, // every state within this many steps is there
    seen: HashMap<State, u32>,
}

impl Table {
    pub fn new(node: usize, columns: Vec<Column>) -> Table {
        Table {
            node,
            columns,
            rules: vec![],
            habits: vec![],
            apart: vec![],
            mark: None,
            was: None,
            rows: vec![],
            index: HashMap::new(),
        }
    }

    pub fn row(&mut self, row: Row) -> u32 {
        if let Some(id) = self.index.get(&row) {
            return *id;
        }
        let id = self.rows.len() as u32;
        self.rows.push(row.clone());
        self.index.insert(row, id);
        id
    }

    pub fn text(&self, row: u32, column: usize) -> Option<&str> {
        let column = self.columns[column].twin;
        if let Some((_, other)) = self.columns[column].echo.as_ref().filter(|(c, _)| self.rows[row as usize][*c] > 0) {
            return Some(other);
        }
        self.columns[column].pool[self.rows[row as usize][column] as usize].as_deref().or(self.columns[column].open.as_deref())
    }

    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().find(|c| c.name == name).map(|c| c.twin)
    }

    /// Of a snapshot: the columns that say from when to when a version is true.
    pub fn times(&self) -> Option<[usize; 2]> {
        self.rules.iter().find_map(|r| if let Rule::History { from, to, .. } = r { Some([*from, *to]) } else { None })
    }

    /// The moment in a cell. The version of today in a snapshot has no end, whatever is written there.
    pub fn moment(&self, row: u32, column: usize) -> Option<f64> {
        let column = self.columns[column].twin;
        let open = self.columns[column].open.is_some() && self.open(row, column);
        self.text(row, column).filter(|_| !open).and_then(moment)
    }

    /// Is this version in a snapshot the one of today?
    pub fn open(&self, row: u32, to: usize) -> bool {
        self.columns[to].pool[self.rows[row as usize][to] as usize].is_none()
    }
}

impl Space {
    pub fn new(tables: Vec<Table>, links: Vec<HashMap<String, String>>) -> Space {
        Space { tables, links, states: vec![], steps: vec![], depth: vec![], full: 0, seen: HashMap::new() }
    }

    /// A column with the name of its table.
    pub fn title(&self, project: &Project, (table, column): (usize, usize)) -> String {
        format!("{}.{}", project.nodes[self.tables[table].node].name, self.tables[table].columns[column].name)
    }

    pub fn rows(state: &State, table: usize) -> impl Iterator<Item = u32> {
        state.iter().filter(move |p| p.0 as usize == table).map(|p| p.1)
    }

    /// What a row looks for in a column of another table.
    pub fn wanted(&self, table: usize, row: u32, pair: &Pair) -> Option<&str> {
        let value = self.tables[table].text(row, pair.here)?;
        pair.by.map_or(Some(value), |link| self.links[link].get(value).map(String::as_str))
    }

    /// Does a row find this one in another table?
    pub fn meet(&self, table: usize, row: u32, other: usize, partner: u32, pairs: &[Pair]) -> bool {
        pairs.iter().all(|p| self.wanted(table, row, p).is_some_and(|v| self.tables[other].text(partner, p.there) == Some(v)))
    }

    /// Does the database break this rule about the table? As a rule, NULL is never the same as anything and needs no partner.
    pub fn breaks(&self, state: &State, table: usize, rule: &Rule) -> bool {
        let t = &self.tables[table];
        let mut rows = Space::rows(state, table);
        let same = |columns: &[usize], a: u32, b: u32| columns.iter().all(|c| t.rows[a as usize][*c] == t.rows[b as usize][*c]);
        match rule {
            Rule::NotNull(c) => rows.any(|r| t.text(r, *c).is_none()),
            Rule::Known(c, values) => rows.any(|r| t.text(r, *c).is_some_and(|v| !values.iter().any(|k| k == v))),
            Rule::Never(c, values) => rows.any(|r| t.text(r, *c).is_some_and(|v| values.iter().any(|k| k == v))),
            Rule::Related(pairs, other) => rows.any(|r| {
                let asks = pairs.iter().all(|p| self.wanted(table, r, p).is_some());
                asks && !Space::rows(state, *other).any(|o| self.meet(table, r, *other, o, pairs))
            }),
            Rule::Unique(columns, nulls) => {
                let rows: Vec<u32> = rows.filter(|r| *nulls || columns.iter().all(|c| t.text(*r, *c).is_some())).collect();
                rows.iter().enumerate().any(|(i, a)| rows[..i].iter().any(|b| same(columns, *a, *b)))
            }
            Rule::Fixed(by, column) => {
                let rows: Vec<u32> = rows.filter(|r| by.iter().all(|c| t.text(*r, *c).is_some())).collect();
                rows.iter().enumerate().any(|(i, a)| rows[..i].iter().any(|b| same(by, *a, *b) && !same(&[*column], *a, *b)))
            }
            Rule::Compared(column, sign, other) => rows.any(|r| {
                let other = match other {
                    Ok(c) => t.text(r, *c),
                    Err(value) => Some(value.as_str()),
                };
                let sides = t.text(r, *column).and_then(moment).zip(other.and_then(moment));
                sides.is_some_and(|(a, b)| !compares(a, sign, b))
            }),
            Rule::History { key, from, to, kept, checked, .. } => {
                let time = |r: u32, c: usize, open: f64| t.moment(r, c).unwrap_or(open);
                let rows: Vec<(u32, f64, f64)> = rows.map(|r| (r, time(r, *from, f64::MIN), time(r, *to, f64::MAX))).collect();
                rows.iter().enumerate().any(|(i, (a, start, end))| {
                    let next = || rows.iter().find(|(b, first, _)| same(key, *a, *b) && first == end).map(|next| next.0);
                    start >= end
                        || rows[..i].iter().any(|(b, first, last)| same(key, *a, *b) && start < last && first < end)
                        || !t.open(*a, *to) && next().map_or(*kept, |next| !checked.is_empty() && same(checked, *a, next))
                })
            }
            Rule::Filled => rows.next().is_none(),
            Rule::Joined { .. }
            | Rule::Listed { .. }
            | Rule::Distinct(_)
            | Rule::Apart { .. }
            | Rule::Gives { .. }
            | Rule::Short(_) => {
                unreachable!("only the engine knows what an expression means")
            }
        }
    }

    /// Does the database keep every promise about its tables?
    pub fn kept(&self, state: &State) -> bool {
        self.tables.iter().enumerate().all(|(i, t)| t.rules.iter().all(|rule| !self.breaks(state, i, rule)))
    }

    /// Everything that can happen next. The databases that break a promise are left out.
    pub fn next(&mut self, state: &State) -> Vec<(State, Step)> {
        self.moves(state).into_iter().filter_map(|one| self.make(state, one)).collect()
    }

    /// Does each version of a snapshot start when the source says so? Then it can be before the versions of others.
    pub fn dated(&self, table: usize) -> bool {
        self.tables[table].rules.iter().any(|r| matches!(r, Rule::History { dated: true, .. }))
    }

    /// Everything that can happen between two runs: a snapshot only ever gets new versions and ends old ones.
    pub fn happens(&self, state: &State) -> Vec<Move> {
        let mut moves = self.moves(state);
        moves.retain(|one| match one {
            Move::First(_) | Move::Follow { .. } => true,
            Move::Gone(row) => self.tables[row.0 as usize].times().is_none(),
            Move::Change(row, (c, _), more) => {
                self.tables[row.0 as usize].times().is_none_or(|[_, to]| *c == to && more.is_none())
            }
            Move::Arrive { like, row, change } => {
                let table = &self.tables[like.0 as usize];
                let base = &table.rows[like.1 as usize];
                let dated = self.dated(like.0 as usize);
                table.times().is_none_or(|[from, to]| {
                    (dated || row[from] != base[from]) && change.is_none_or(|(c, _)| c != to && (dated || c != from))
                })
            }
        });
        moves
    }

    /// The same before anything has happened: there is much of it where a table has many columns, and often only a few are drawn.
    pub fn moves(&self, state: &State) -> Vec<Move> {
        let mut found = vec![];
        for (t, table) in self.tables.iter().enumerate() {
            let mut rows: Vec<u32> = Space::rows(state, t).collect();
            rows.dedup();
            if rows.is_empty() {
                found.push(Move::First(t as u8));
            }
            let (keys, newer) = (self.keys(t), self.newer(state, t));
            // of many rows that differ in nothing but their key, two stand for all
            if rows.len() > 6 {
                let mut seen: HashMap<Row, usize> = HashMap::new();
                rows.retain(|row| {
                    let mut row = table.rows[*row as usize].clone();
                    keys.iter().for_each(|c| row[*c] = 0);
                    let there = seen.entry(row).or_default();
                    *there += 1;
                    *there <= 2
                });
            }
            let times = table.times();
            for old in rows {
                let (like, base) = ((t as u8, old), &table.rows[old as usize]);
                let changes = self.changes(t, base);
                found.push(Move::Gone(like));
                found.extend(changes.iter().map(|change| Move::Change(like, *change, None)));
                // another row arrives: the same again but for its key, or one that has nothing in common with the others but its partner, or
                // not even that; and the first two with one value different
                let [mut own, mut other] = [base.clone(), base.clone()];
                for c in (0..base.len())
                    .filter(|c| (table.columns[*c].live || keys.contains(c)) && !times.is_some_and(|t| t.contains(c)))
                {
                    let fresh = self.fresh(state, t, c).unwrap_or(base[c]);
                    other[c] = fresh;
                    own[c] = if table.columns[c].shared { base[c] } else { fresh };
                }
                // where a column says how new a row is, whoever changes something changes that as well, and there is a row that is only newer
                let kin = newer.map(|(mark, value)| {
                    let mut kin = base.clone();
                    keys.iter().for_each(|c| kin[*c] = self.fresh(state, t, *c).unwrap_or(base[*c]));
                    kin[mark] = value;
                    if let Some([from, to]) = times {
                        (kin[from], kin[to]) = (self.after(state, t, from).unwrap_or(base[from]), 0);
                    }
                    kin
                });
                let before = table.was.and_then(|mark| Some((mark, self.after(state, t, mark)?)));
                for newer in newer.into_iter().chain(before) {
                    let others = changes.iter().filter(|(c, _)| *c != newer.0 && !keys.contains(c));
                    found.extend(others.map(|change| Move::Change(like, *change, Some(newer))));
                }
                let [after, beside] = [Some(&own), kin.as_ref()].map(|row| row.map_or(vec![], |row| self.changes(t, row)));
                let [own, other] = [own, other].map(Rc::new);
                for same in self.twins(state, t, base).into_iter().map(Rc::new) {
                    found.push(Move::Arrive { like, row: same.clone(), change: None });
                    found.extend(changes.iter().map(|c| Move::Arrive { like, row: same.clone(), change: Some(*c) }));
                }
                found.extend([&own, &other].map(|row| Move::Arrive { like, row: row.clone(), change: None }));
                found.extend(after.into_iter().map(|c| Move::Arrive { like, row: own.clone(), change: Some(c) }));
                if let Some(kin) = kin.map(Rc::new) {
                    found.push(Move::Arrive { like, row: kin.clone(), change: None });
                    let others = beside.into_iter().filter(|(c, _)| Some(*c) != table.mark && !keys.contains(c));
                    found.extend(others.map(|c| Move::Arrive { like, row: kin.clone(), change: Some(c) }));
                }
                if let Some(times) = times {
                    found.extend(self.versions(state, t, base, times, newer).into_iter().map(|(ended, next)| Move::Follow {
                        like,
                        ended,
                        next,
                    }));
                }
            }
        }
        found
    }

    /// Some of these moves by lot. Each column gets as many turns as the others, also beside one with many values.
    pub fn some(&self, state: &State, luck: &mut Luck, most: usize) -> Vec<Move> {
        let mut turns: HashMap<(u8, u8, usize), usize> = HashMap::new();
        let mut moves = self.moves(state);
        let mut all: Vec<(usize, Move)> = vec![];
        while !moves.is_empty() {
            let one = moves.swap_remove(luck.pick(moves.len()));
            let turn = turns.entry(one.about()).or_default();
            all.push((*turn, one));
            *turn += 1;
        }
        all.sort_by_key(|a| a.0);
        all.into_iter().take(most).map(|a| a.1).collect()
    }

    /// Lets it happen, unless the database would break a promise then.
    pub fn make(&mut self, state: &State, one: Move) -> Option<(State, Step)> {
        self.led(state, one, true).filter(|(next, _)| self.kept(next))
    }

    /// Where it leads, if that database is there already.
    pub fn there(&mut self, state: &State, one: Move) -> Option<(u32, Step)> {
        let (next, step) = self.led(state, one, false)?;
        Some((self.find(&next)?, step))
    }

    /// The database after a move. Nothing if it takes a row that is in none of them so far, unless there may be `new` ones.
    fn led(&mut self, state: &State, one: Move, new: bool) -> Option<(State, Step)> {
        let tables = &mut self.tables[..];
        let place = |tables: &mut [Table], t: u8, row: Row| {
            let table = &mut tables[t as usize];
            Some((t, if new { table.row(row) } else { *table.index.get(&row)? }))
        };
        Some(match one {
            Move::First(t) => {
                let row = vec![0; tables[t as usize].columns.len()];
                let row = place(tables, t, row)?;
                (with(state, row), Step::Arrive { row, like: None })
            }
            Move::Gone(row) => (without(state, row), Step::Gone { row }),
            Move::Change(from, change, more) => {
                let mut row = tables[from.0 as usize].rows[from.1 as usize].clone();
                [Some(change), more].into_iter().flatten().for_each(|(c, v)| row[c] = v);
                let to = place(tables, from.0, row)?;
                (with(&without(state, from), to), Step::Change { from, to })
            }
            Move::Arrive { like, row, change } => {
                let mut row = Row::clone(&row);
                change.into_iter().for_each(|(c, v)| row[c] = v);
                let row = place(tables, like.0, row)?;
                (with(state, row), Step::Arrive { row, like: Some(like) })
            }
            Move::Follow { like, ended, next } => {
                let (ended, row) = (place(tables, like.0, ended)?, place(tables, like.0, next)?);
                (with(&with(&without(state, like), ended), row), Step::Follow { ended, row })
            }
        })
    }

    /// The rows that only the first state has, and those that only the second one has.
    pub fn difference(a: &State, b: &State) -> (State, State) {
        let (mut gone, mut new) = (a.clone(), vec![]);
        for row in b {
            match gone.iter().position(|r| r == row) {
                Some(i) => drop(gone.remove(i)),
                None => new.push(*row),
            }
        }
        (gone, new)
    }

    /// In how many columns two rows of a table differ.
    fn far(&self, a: &Place, b: &Place) -> usize {
        let row = |p: &Place| &self.tables[p.0 as usize].rows[p.1 as usize];
        row(a).iter().zip(row(b)).filter(|(a, b)| a != b).count()
    }

    /// The row of the same table that is most like this one.
    pub fn nearest(&self, state: &State, row: Place) -> Option<Place> {
        state.iter().filter(|p| p.0 == row.0).min_by_key(|p| self.far(p, &row)).copied()
    }

    /// What has happened between two states, if it is one thing.
    pub fn between(&self, a: &State, b: &State) -> Step {
        let (gone, new) = Space::difference(a, b);
        match (&gone[..], &new[..]) {
            ([], [one]) => Step::Arrive { row: *one, like: self.nearest(a, *one) },
            ([one], []) => Step::Gone { row: *one },
            ([from], [to]) => Step::Change { from: *from, to: *to },
            ([old], [x, y]) => {
                let (ended, row) = if self.far(old, x) <= self.far(old, y) { (*x, *y) } else { (*y, *x) };
                Step::Follow { ended, row }
            }
            ([], [one, ..]) => Step::Crowd { table: Some(one.0), rows: new.len() },
            _ => Step::Start,
        }
    }

    /// What can follow the version that is true today: it ends, and the next one starts at that moment, with something else in one column.
    fn versions(
        &self,
        state: &State,
        table: usize,
        today: &Row,
        [from, to]: [usize; 2],
        newer: Option<(usize, u8)>,
    ) -> Vec<(Row, Row)> {
        let columns = &self.tables[table].columns;
        let keys = self.keys(table);
        let same: Vec<usize> = self.tables[table]
            .rules
            .iter()
            .flat_map(|r| if let Rule::History { key, .. } = r { key.clone() } else { vec![] })
            .chain([from, to])
            .collect();
        let mut found = vec![];
        for (end, moment) in
            columns[to].pool.iter().enumerate().filter(|(_, v)| v.is_some() && columns[to].pool[today[to] as usize].is_none())
        {
            let Some(start) = columns[from].pool.iter().position(|v| v == moment) else { continue };
            let (mut ended, mut next) = (today.clone(), today.clone());
            (ended[to], next[from]) = (end as u8, start as u8);
            for c in keys.iter().filter(|c| !same.contains(c)) {
                next[*c] = self.fresh(state, table, *c).unwrap_or(next[*c]);
            }
            newer.iter().filter(|(c, _)| !same.contains(c)).for_each(|(c, v)| next[*c] = *v);
            for (c, v) in self
                .changes(table, &next)
                .into_iter()
                .filter(|(c, _)| !same.contains(c) && !keys.contains(c) && newer.is_none_or(|n| n.0 != *c))
            {
                let mut other = next.clone();
                other[c] = v;
                found.push((ended.clone(), other));
            }
            found.push((ended, next));
        }
        found
    }

    /// The columns that tell the rows of a table apart, here or further down, one by one.
    pub fn keys(&self, table: usize) -> Vec<usize> {
        let key = |r: &Rule| if let Rule::Unique(key, _) | Rule::History { key, .. } = r { key.clone() } else { vec![] };
        let mut keys: Vec<usize> =
            self.tables[table].rules.iter().flat_map(key).chain(self.tables[table].apart.iter().copied()).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// The same row again. Where no two rows may have the same key, one of its columns has another value, each of them in turn.
    fn twins(&self, state: &State, table: usize, row: &Row) -> Vec<Row> {
        let mut twins = vec![row.clone()];
        for rule in &self.tables[table].rules {
            let (Rule::Unique(key, _) | Rule::History { key, .. }) = rule else { continue };
            let fresh: Vec<(usize, u8)> = key.iter().filter_map(|c| Some((*c, self.fresh(state, table, *c)?))).collect();
            let with = |twin: &Row, (c, v): (usize, u8)| {
                let mut twin = twin.clone();
                twin[c] = v;
                twin
            };
            twins = twins
                .into_iter()
                .flat_map(|twin| {
                    let told = key.iter().any(|c| twin[*c] != row[*c]);
                    if told { vec![twin] } else { fresh.iter().map(|f| with(&twin, *f)).collect() }
                })
                .take(8)
                .collect();
        }
        twins
    }

    /// Do the tests on the way probably let it through? If not, it is not worth a draw.
    pub fn likely(&self, state: &State) -> bool {
        self.tables.iter().enumerate().all(|(i, t)| t.habits.iter().all(|rule| !self.breaks(state, i, rule)))
    }

    pub fn changes(&self, table: usize, row: &Row) -> Vec<(usize, u8)> {
        let columns = self.tables[table].columns.iter().enumerate().filter(|(_, c)| c.live);
        columns
            .flat_map(|(i, c)| (0..c.usual() as u8).filter(move |v| *v != row[i] && !c.barred.contains(v)).map(move |v| (i, v)))
            .collect()
    }

    /// The column that says how new a row is, with the next value after all that are there.
    pub fn newer(&self, state: &State, table: usize) -> Option<(usize, u8)> {
        let mark = self.tables[table].mark?;
        Some((mark, self.after(state, table, mark)?))
    }

    /// The first value of a column that is later than all that the rows have there. No version of a snapshot starts before another one has ended.
    fn after(&self, state: &State, table: usize, column: usize) -> Option<u8> {
        let (t, c) = (&self.tables[table], &self.tables[table].columns[column]);
        let beside = t.times().filter(|times| times.contains(&column)).map_or(vec![column], |times| times.to_vec());
        let there = Space::rows(state, table).flat_map(|r| beside.iter().filter_map(move |c| t.moment(r, *c)));
        let last = there.max_by(f64::total_cmp);
        let later =
            (0..c.usual()).filter(|v| !c.barred.contains(&(*v as u8))).filter_map(|v| Some((moment(c.pool[v].as_ref()?)?, v)));
        later.filter(|(at, _)| last.is_none_or(|last| *at > last)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, v)| v as u8)
    }

    /// The first value of a column that no row uses yet.
    pub fn fresh(&self, state: &State, table: usize, column: usize) -> Option<u8> {
        let (t, c) = (&self.tables[table], &self.tables[table].columns[column]);
        let used: Vec<u8> = Space::rows(state, table).map(|r| t.rows[r as usize][column]).collect();
        (0..c.usual() as u8).find(|v| !used.contains(v) && !c.barred.contains(v) && c.pool[*v as usize].is_some())
    }

    /// The same, and if every value is taken, one that nobody has thought of so far.
    pub fn novel(&mut self, state: &State, table: usize, column: usize) -> Option<u8> {
        self.fresh(state, table, column).or_else(|| {
            let t = &mut self.tables[table];
            let used: Vec<u8> = Space::rows(state, table).map(|r| t.rows[r as usize][column]).collect();
            let c = &mut t.columns[column];
            let base = c.pool.iter().flatten().next().filter(|_| c.free)?.clone();
            let values = (1..=used.len() + 1).map_while(|i| further(&base, &c.kind, i));
            let new = values.into_iter().find(|v| !used.iter().any(|u| c.pool[*u as usize].as_ref() == Some(v)))?;
            (c.pool.len() < 255).then(|| c.place(new))
        })
    }

    pub fn find(&self, state: &State) -> Option<u32> {
        self.seen.get(state).copied()
    }

    pub fn add(&mut self, state: State, from: u32, step: Step, depth: u8) -> u32 {
        if let Some(id) = self.find(&state) {
            return id;
        }
        self.seen.insert(state.clone(), self.states.len() as u32);
        self.states.push(state);
        self.steps.push((from, step));
        self.depth.push(depth);
        self.states.len() as u32 - 1
    }

    /// How far the states are that come after this one.
    pub fn further(&self, from: u32) -> u8 {
        self.depth[from as usize].saturating_add(1)
    }

    /// How many values there are that the most ordinary day does not have.
    pub fn unusual(&self, state: &State) -> usize {
        let cells = |state: &State| -> HashSet<(u8, usize, u8)> {
            let rows = state.iter().map(|(t, row)| (*t, &self.tables[*t as usize].rows[*row as usize]));
            rows.flat_map(|(t, row)| row.iter().enumerate().map(move |(c, v)| (t, c, *v))).collect()
        };
        cells(state).difference(&cells(&self.states[0])).count()
    }

    /// Does this state have many rows?
    pub fn crowded(&self, state: u32) -> bool {
        matches!(self.steps[state as usize].1, Step::Crowd { .. })
    }

    fn level(&self, depth: u8) -> Vec<u32> {
        (0..self.states.len() as u32).filter(|s| self.depth[*s as usize] == depth).collect()
    }

    /// Breadth first from the states that are there, so the first trace found is a shortest one, for as many steps as fit under the limit
    /// with everything that can happen. `full` says how many that are.
    pub fn explore(&mut self, steps: u8, limit: usize) {
        while self.full < steps {
            let last = self.level(self.full);
            let sample: Vec<u32> = last.iter().copied().step_by(last.len().div_ceil(16).max(1)).collect();
            let size: usize = sample.iter().map(|s| self.next(&self.states[*s as usize].clone()).len()).sum();
            if last.is_empty() || self.states.len() + size * last.len() / sample.len() > limit {
                return;
            }
            self.full += 1;
            for s in last {
                for (next, step) in self.next(&self.states[s as usize].clone()) {
                    self.add(next, s, step, self.full);
                }
            }
        }
    }

    /// The steps after these are drawn by lot, half of the room for each.
    pub fn draw(&mut self, steps: u8, limit: usize) {
        let mut luck = Luck(1);
        for level in self.full + 1..=steps {
            let mut last = self.level(level - 1);
            if last.iter().any(|s| self.likely(&self.states[*s as usize])) {
                last.retain(|s| self.likely(&self.states[*s as usize]));
            }
            let room = limit.saturating_sub(self.states.len());
            if last.is_empty() || room == 0 {
                return;
            }
            let end = self.states.len() + if level == steps { room } else { room / 2 };
            for _ in 0..room / 8 + 1 {
                let s = last[luck.pick(last.len())];
                let state = self.states[s as usize].clone();
                let (mut moves, mut few, mut vain) = (self.moves(&state), 16, 64);
                while few > 0 && vain > 0 && !moves.is_empty() {
                    let one = moves.swap_remove(luck.pick(moves.len()));
                    if let Some((next, step)) = self.make(&state, one) {
                        if self.likely(&next) || luck.next() < 0.1 {
                            self.add(next, s, step, level);
                            few -= 1;
                        } else {
                            vain -= 1;
                        }
                    }
                }
                if self.states.len() >= end {
                    break;
                }
            }
        }
    }

    /// The steps that lead to a state, from the start.
    pub fn trace(&self, state: u32) -> Vec<u32> {
        let mut trace = vec![state];
        while self.steps[*trace.last().unwrap() as usize].1 != Step::Start {
            trace.push(self.steps[*trace.last().unwrap() as usize].0);
        }
        trace.reverse();
        trace
    }
}

pub fn compares(a: f64, sign: &str, b: f64) -> bool {
    match sign {
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        _ => a >= b,
    }
}

pub fn with(state: &State, row: Place) -> State {
    let mut new = state.clone();
    new.insert(new.partition_point(|p| *p < row), row);
    new
}

pub fn without(state: &State, row: Place) -> State {
    let mut new = state.clone();
    new.remove(new.partition_point(|p| *p < row));
    new
}

/// Even numbers between 0 and 1 that are the same in every run (splitmix64).
pub struct Luck(pub u64);

impl Luck {
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn pick(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n - 1)
    }
}
