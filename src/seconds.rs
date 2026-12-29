//! A second set of rows: one more in each table, and each of its columns is as likely the same as in the first row as it is something else.
//! Two orders of one customer, each with a payment of its own, would be many steps away if they came one value at a time.
use crate::lab::Lab;
use crate::origin::Col;
use crate::space::{Luck, Place, Space, State, Step, with};
use std::collections::HashMap;

impl Lab<'_> {
    /// Draws such sets beside the rows of the ordinary days, as long as there is room for more states.
    pub fn seconds(&mut self, room: usize) {
        let (mut luck, starts, end) = (Luck(3), self.space.states.len() as u32, self.space.states.len() + room);
        let starts: Vec<u32> = (0..starts).filter(|s| self.space.depth[*s as usize] == 0).collect();
        let strict = self.space.tables.iter().any(|t| !t.habits.is_empty());
        for round in 0..room {
            let mut at = starts[round % starts.len()];
            let strict = strict && luck.next() < 0.9;
            for _ in 0..if luck.next() < 0.3 { 2 } else { 1 } {
                let mut rows = self.second(&self.space.states[at as usize].clone(), &mut luck);
                // a row arrives as soon as that breaks no promise, or two of them together, or all that are left
                loop {
                    let one = |i: usize| vec![rows[i]];
                    let two = |i: usize| (i + 1..rows.len()).map(move |j| (i, j));
                    let sets = (0..rows.len()).map(one).chain((0..rows.len()).flat_map(two).map(|(i, j)| vec![rows[i], rows[j]]));
                    let all = |set: &Vec<(Place, Place)>| {
                        set.iter().fold(self.space.states[at as usize].clone(), |state, row| with(&state, row.0))
                    };
                    let possible = |next: &State| self.space.kept(next) && (!strict || self.space.likely(next));
                    let last = (rows.len() > 2).then(|| rows.clone());
                    let Some((set, next)) = sets
                        .chain(last)
                        .map(|set| (all(&set), set))
                        .find(|(next, _)| possible(next))
                        .map(|(next, set)| (set, next))
                    else {
                        break;
                    };
                    rows.retain(|row| !set.contains(row));
                    let step = if let [(row, like)] = set[..] { Step::Arrive { row, like: Some(like) } } else { Step::Together };
                    self.space.add(next.clone(), at, step, self.space.further(at));
                    at = self.space.find(&next).unwrap();
                }
            }
            if self.space.states.len() >= end {
                return;
            }
        }
    }

    /// A row for each table, with the one that it is like. What belongs together gets the same new value.
    fn second(&mut self, state: &State, luck: &mut Luck) -> Vec<(Place, Place)> {
        let mut found = vec![];
        let tables: Vec<(usize, u32)> = (0..self.space.tables.len())
            .filter_map(|t| {
                let rows: Vec<u32> = Space::rows(state, t).collect();
                // or both sets have this one in common
                (!rows.is_empty() && luck.next() < 0.85).then(|| (t, rows[luck.pick(rows.len())]))
            })
            .collect();
        let mut draw = |space: &Space, (t, c): Col, old: u32| {
            let (now, column) = (space.tables[t].rows[old as usize][c], &space.tables[t].columns[c]);
            let new = match luck.next() {
                x if x < 0.5 => return None,
                x if x < 0.75 => space.fresh(state, t, c)?,
                _ => luck.pick(column.usual()) as u8,
            };
            (new != now && !column.barred.contains(&new)).then_some(new)
        };
        let mut joined: HashMap<Col, Option<Option<String>>> = HashMap::new(); // the new value of a family of columns, or nothing if it is the old one
        let columns = |space: &Space, t: usize| {
            let keys = space.keys(t);
            (0..space.tables[t].columns.len())
                .filter(|c| space.tables[t].columns[*c].live || keys.contains(c))
                .collect::<Vec<usize>>()
        };
        for (t, old) in &tables {
            for c in columns(&self.space, *t).into_iter().filter(|c| self.space.tables[*t].columns[*c].shared) {
                let pool = &self.space.tables[*t].columns[c].pool;
                joined
                    .entry(self.values.root((*t, c)))
                    .or_insert_with(|| draw(&self.space, (*t, c), *old).map(|v| pool[v as usize].clone()));
            }
        }
        for link in &self.values.links {
            let gives = joined.get(&self.values.root(link.from)).and_then(|v| link.gives.get(v.as_ref()?.as_ref()?)).cloned();
            if let Some(gives) = gives {
                joined.extend(link.to.iter().map(|to| (self.values.root(*to), Some(Some(gives.clone())))));
            }
        }
        for (t, old) in tables {
            let mut row = self.space.tables[t].rows[old as usize].clone();
            for c in columns(&self.space, t) {
                let column = &self.space.tables[t].columns[c];
                let new = match joined.get(&self.values.root((t, c))).filter(|_| column.shared) {
                    Some(value) => value
                        .as_ref()
                        .and_then(|value| column.pool.iter().position(|v| v == value))
                        .map(|v| v as u8)
                        .filter(|v| !column.barred.contains(v)),
                    None => draw(&self.space, (t, c), old),
                };
                row[c] = new.unwrap_or(row[c]);
            }
            found.push(((t as u8, self.space.tables[t].row(row)), (t as u8, old)));
        }
        found
    }
}
