//! Many rows. A few of them say nothing about `limit 30`, `count(*) >= 5` or `rows between 6 preceding and current row`, so there are also
//! days with as many rows as the SQL counts, and with one more.
use crate::lab::Lab;
use crate::space::{FAR, Space, State, Step, without};
use crate::values::further;
use std::collections::BTreeSet;

/// More rows than this are too many for one table, and for all these days together.
const MOST: usize = 101;
const ALL: usize = 40_000;
/// So many of them are for the small databases that get many rows.
const SOME: usize = 15_000;

/// A day on which some tables get many rows, and the columns in which these differ.
struct Crowd {
    start: usize,
    table: Option<u8>, // the only one
    apart: Vec<(usize, BTreeSet<usize>)>,
    with: Option<(usize, u8)>, // a value that all of its rows have in the place of the one that they had on that day
}

/// Such a day with all its rows, in the order in which they were thought of.
struct Swollen {
    start: usize,
    table: Option<u8>,
    tables: Vec<usize>,
    rows: usize,
    state: State,
}

impl Lab<'_> {
    /// The ordinary days with many rows, and where a later run goes by a date, the same without the newest one, and with the oldest one alone.
    pub fn crowds(&mut self) {
        let starts: Vec<State> =
            self.space.states.iter().zip(&self.space.depth).filter(|s| *s.1 == 0).map(|s| s.0.clone()).collect();
        for Swollen { start, table, tables, rows, state } in self.swell(&starts) {
            let whole = self.space.add(state.clone(), start as u32, Step::Crowd { table, rows: rows - 1 }, FAR);
            for (t, mark) in tables.into_iter().filter_map(|t| Some((t, self.space.tables[t].mark?))).collect::<Vec<_>>() {
                let at = |row: &u32, never: f64| self.space.tables[t].moment(*row, mark).unwrap_or(never);
                let newest = Space::rows(&state, t).max_by(|a, b| at(a, f64::MIN).total_cmp(&at(b, f64::MIN))).unwrap();
                let oldest = Space::rows(&state, t).min_by(|a, b| at(a, f64::MAX).total_cmp(&at(b, f64::MAX))).unwrap();
                let one =
                    |state: &State| state.iter().copied().filter(|p| p.0 as usize != t).chain([(t as u8, oldest)]).collect();
                let mut one: State = one(&state);
                one.sort_unstable();
                for (less, rows) in [(without(&state, (t as u8, newest)), rows - 2), (one, 0)] {
                    if self.space.kept(&less) {
                        let less = self.space.add(less, start as u32, Step::Crowd { table, rows }, FAR);
                        self.pairs.push((less, whole));
                    }
                }
            }
        }
    }

    /// What goes wrong in a small database may need more rows of the same kind, as `having count(*) >= 3` does. So where a table has one row,
    /// it gets so many that the SQL counts them, and only their key tells them apart, and what is counted. Where an ordinary day has many rows
    /// already, all of them change at once, in one column or in two.
    pub fn many(&mut self) {
        let sizes = self.sizes();
        let apart = |t: usize| {
            let counted = self.origin.counted.iter().filter(|c| c.0 == t).map(|c| c.1);
            self.space.keys(t).into_iter().chain(counted).collect::<BTreeSet<usize>>()
        };
        let apart: Vec<BTreeSet<usize>> = (0..self.space.tables.len()).map(apart).collect();
        let one = |state: &State, t: usize| {
            let mut rows = Space::rows(state, t);
            rows.next().filter(|_| rows.next().is_none())
        };
        let near = (0..self.space.states.len()).filter(|w| self.space.depth[*w] == 2);
        let changed = |w: &usize| match self.space.steps[*w].1 {
            Step::Change { to, .. } if one(&self.space.states[*w], to.0 as usize) == Some(to.1) => Some((*w as u32, to)),
            _ => None,
        };
        let near: Vec<(u32, (u8, u32))> = near.filter_map(|w| changed(&w)).collect();
        let step = (near.len() * sizes.iter().sum::<usize>()).div_ceil(SOME).max(1);
        let start = self.space.states[0].clone();
        for t in (0..self.space.tables.len()).filter(|t| self.space.tables[*t].times().is_none()).collect::<Vec<_>>() {
            let rows: Vec<u32> = Space::rows(&start, t).collect();
            let table = &self.space.tables[t];
            let columns = (0..table.columns.len()).filter(|c| rows.len() > 2 && table.columns[*c].live && !apart[t].contains(c));
            let values = |c: usize| (0..table.columns[c].usual() as u8).map(move |v| (c, v));
            let cells = columns.flat_map(values).filter(|(c, v)| !table.columns[*c].barred.contains(v));
            let cells: Vec<(usize, u8)> = cells.filter(|(c, v)| table.rows[rows[0] as usize][*c] != *v).collect();
            let two = cells.iter().flat_map(|a| cells.iter().filter(|b| b.0 > a.0).map(|b| vec![*a, *b]));
            let sets: Vec<Vec<(usize, u8)>> = cells.iter().map(|one| vec![*one]).chain(two).collect();
            for set in sets.iter().step_by((sets.len() * rows.len()).div_ceil(SOME).max(1)) {
                let mut change = |row: &u32| {
                    let mut new = self.space.tables[t].rows[*row as usize].clone();
                    set.iter().for_each(|(c, v)| new[*c] = *v);
                    (t as u8, self.space.tables[t].row(new))
                };
                let new: State = rows.iter().map(&mut change).collect();
                let mut state: State = start.iter().filter(|p| p.0 as usize != t).chain(&new).copied().collect();
                state.sort_unstable();
                if self.space.kept(&state) {
                    self.space.add(state, 0, Step::Alike { from: (t as u8, rows[0]), to: new[0] }, FAR);
                }
            }
        }
        for rows in sizes {
            for (world, place) in near.iter().step_by(step) {
                let t = place.0 as usize;
                let table = &mut self.space.tables[t];
                let base = table.rows[place.1 as usize].clone();
                let mut state = self.space.states[*world as usize].clone();
                for i in 1..rows {
                    let mut row = base.clone();
                    for c in &apart[t] {
                        let Some(value) = table.text(place.1, *c).map(str::to_string) else { continue };
                        let column = &mut table.columns[*c];
                        let new = further(&value, &column.kind, i).filter(|_| column.free && column.pool.len() < 255);
                        row[*c] = new.map_or(row[*c], |v| column.place(v));
                    }
                    state.push((t as u8, table.row(row)));
                }
                state.sort_unstable();
                if table.times().is_none() && self.space.kept(&state) {
                    self.space.add(state, *world, Step::Crowd { table: Some(t as u8), rows: rows - 1 }, FAR);
                }
            }
        }
    }

    /// So many rows does the SQL count, and one or two more.
    fn sizes(&self) -> BTreeSet<usize> {
        // one is there before the others arrive
        let more = 1 + usize::from(self.space.tables.iter().any(|t| t.mark.is_some()));
        self.origin.counts.iter().flat_map(|n| *n..=n + more).filter(|n| (3..=MOST).contains(n)).collect()
    }

    /// The same for days that are not enough for the model to return anything.
    pub fn swollen(&mut self, days: &[State]) -> Vec<State> {
        self.swell(days).into_iter().map(|s| s.state).collect()
    }

    /// The rows of one table, or of all that are joined, differ in one column, in all but one, or in all; or there is the same row many times.
    fn swell(&mut self, starts: &[State]) -> Vec<Swollen> {
        let sizes = self.sizes();
        let Some(most) = sizes.last().copied() else { return vec![] };
        let keys: Vec<BTreeSet<usize>> = (0..self.space.tables.len()).map(|t| self.space.keys(t).into_iter().collect()).collect();
        let first = |state: &State, t: usize| Space::rows(state, t).next();
        let (mut crowds, mut values) = (vec![], vec![]);
        for (start, state) in starts.iter().enumerate() {
            // for each column in which rows can differ, the value of each row
            let mut new: Vec<Vec<(usize, Vec<u8>)>> = vec![vec![]; self.space.tables.len()];
            let mut joined: Vec<(usize, BTreeSet<usize>)> = vec![];
            for (t, table) in self.space.tables.iter_mut().enumerate() {
                let Some(row) = first(state, t).filter(|_| table.times().is_none()) else { continue };
                for c in 0..table.columns.len() {
                    if table.columns[c].free && (table.columns[c].live || keys[t].contains(&c)) {
                        let base = table.text(row, c).map(str::to_string);
                        let column = &mut table.columns[c];
                        let further: Option<Vec<String>> = (1..most).map(|i| further(base.as_ref()?, &column.kind, i)).collect();
                        if let Some(further) = further.filter(|all| column.pool.len() + all.len() < 256) {
                            new[t].push((c, further.into_iter().map(|v| column.place(v)).collect()));
                        }
                    }
                }
                let all: BTreeSet<usize> = new[t].iter().map(|v| v.0).collect();
                let own: BTreeSet<usize> = all.iter().copied().filter(|c| !table.columns[*c].shared).collect();
                let but = |c: &usize| all.iter().copied().filter(|o| o != c).collect::<BTreeSet<usize>>();
                let key = |c: &usize| all.iter().copied().filter(|o| o == c || keys[t].contains(o)).collect();
                let sets: BTreeSet<BTreeSet<usize>> = all
                    .iter()
                    .flat_map(|c| [[*c].into(), key(c), but(c)])
                    .chain([own.clone(), all.clone()])
                    .filter(|s| !s.is_empty())
                    .collect();
                let one = |set| Crowd { start, table: Some(t as u8), apart: vec![(t, set)], with: None };
                crowds.extend(sets.into_iter().map(one));
                if own.len() < all.len() {
                    joined.push((t, all));
                }
            }
            if joined.len() > 1 {
                let all = |apart| Crowd { start, table: None, apart, with: None };
                let shared = |t: usize, c: &usize| self.space.tables[t].columns[*c].shared;
                // each has a partner of its own, and what else is there is the same for all of them, or for all but one column
                let key = |t: usize, c: &usize| shared(t, c) || keys[t].contains(c);
                let own: Vec<(usize, BTreeSet<usize>)> =
                    joined.iter().map(|(t, all)| (*t, all.iter().copied().filter(|c| key(*t, c)).collect())).collect();
                crowds.push(all(own.clone()));
                for (i, (t, columns)) in joined.iter().enumerate() {
                    for c in columns.iter().filter(|c| !key(*t, c)) {
                        let mut apart = own.clone();
                        apart[i].1.insert(*c);
                        crowds.push(all(apart));
                    }
                    for c in columns.iter().filter(|c| !shared(*t, c)) {
                        let mut apart = joined.clone();
                        apart[i].1.remove(c);
                        crowds.push(all(apart));
                    }
                }
                crowds.push(all(joined));
            }
            values.push(new);
        }
        // the same row again and again, but for its key and what the SQL counts, as it is on the first day and with each other value
        for (t, table) in self.space.tables.iter().enumerate().filter(|(_, table)| table.times().is_none()) {
            let Some(row) = starts.first().and_then(|state| first(state, t)) else { continue };
            let columns = table.columns.iter().enumerate().filter(|(_, column)| column.live);
            let others = columns.flat_map(|(c, column)| (0..column.usual() as u8).map(move |v| (c, v)));
            let others = others.filter(|(c, v)| table.rows[row as usize][*c] != *v && !table.columns[*c].barred.contains(v));
            let others: Vec<Option<(usize, u8)>> = [None].into_iter().chain(others.map(Some)).collect();
            let counted =
                self.origin.counted.iter().filter(|c| c.0 == t).map(|c| [&keys[t], &BTreeSet::from([c.1])].map(|s| s.clone()));
            let sets: BTreeSet<BTreeSet<usize>> =
                [BTreeSet::new(), keys[t].clone()].into_iter().chain(counted.map(|[key, own]| &key | &own)).collect();
            for apart in sets {
                let one = |with: &Option<(usize, u8)>| Crowd {
                    start: 0,
                    table: Some(t as u8),
                    apart: vec![(t, apart.clone())],
                    with: *with,
                };
                crowds.extend(others.iter().filter(|with| with.is_none_or(|(c, _)| !apart.contains(&c))).map(one));
            }
        }
        let (mut room, mut found) = (ALL, vec![]);
        for rows in sizes {
            for crowd in &crowds {
                let mut state = starts[crowd.start].clone();
                let marks = crowd.apart.iter().filter(|(t, _)| self.space.tables[*t].mark.is_some()).count();
                room = room.saturating_sub((state.len() + (rows - 1) * crowd.apart.len()) * (1 + marks));
                if room == 0 {
                    return found;
                }
                for (t, apart) in &crowd.apart {
                    let table = &mut self.space.tables[*t];
                    let old = first(&starts[crowd.start], *t).unwrap();
                    let mut base = table.rows[old as usize].clone();
                    if let Some((c, value)) = crowd.with {
                        base[c] = value;
                        let new = table.row(base.clone());
                        state.iter_mut().filter(|p| **p == (*t as u8, old)).for_each(|p| p.1 = new);
                    }
                    for i in 0..rows - 1 {
                        let mut row = base.clone();
                        values[crowd.start][*t].iter().filter(|(c, _)| apart.contains(c)).for_each(|(c, new)| row[*c] = new[i]);
                        state.push((*t as u8, table.row(row)));
                    }
                }
                state.sort_unstable();
                if self.space.kept(&state) {
                    let tables = crowd.apart.iter().map(|a| a.0).collect();
                    found.push(Swollen { start: crowd.start, table: crowd.table, tables, rows, state });
                }
            }
        }
        found
    }
}
