//! What belongs together arrives together: an order and its lines, or an order and a new customer. One row at a time, that would be an order that
//! no model has anything to say about yet, and then lines that come after the order that needs them. And where a test asks that each of the two
//! has the other, neither could ever arrive alone.
use crate::lab::Lab;
use crate::space::{FAR, Luck, Pair, Place, Row, Space, State, Step, with, without};

/// So many of them are enough beside one row, and so many that have nothing in common with it.
const MOST: usize = 60;
const OTHERS: usize = 12;

/// Rows of one table that look for a partner in another one, by these columns.
type Partners = [(usize, usize, Vec<Pair>)];

impl Lab<'_> {
    /// The ordinary days, each with one more row that a later run goes by and all that belongs to it, and the same without such rows.
    pub fn together(&mut self) {
        let (partners, mut luck) = (self.partners(), Luck(12));
        let starts: Vec<u32> = (0..self.space.states.len() as u32).filter(|s| self.space.depth[*s as usize] == 0).collect();
        for start in starts {
            let state = self.space.states[start as usize].clone();
            for head in self.heads() {
                let Some(row) = Space::rows(&state, head).next() else { continue };
                let columns = partners.iter().filter(|p| p.0 == head).flat_map(|p| &p.2).map(|p| Some(p.here));
                let columns: Vec<Option<usize>> = [None].into_iter().chain(columns).collect();
                for (i, column) in columns.iter().enumerate().filter(|(i, c)| !columns[..*i].contains(c)) {
                    let Some((old, new)) = self.relatives(&state, (head as u8, row), *column, &partners) else { continue };
                    let less = old.iter().fold(state.clone(), |state, row| without(&state, *row));
                    if i == 0 && old.len() > 1 && self.space.kept(&less) {
                        let less = self.space.add(less, start, Step::Together, FAR);
                        self.pairs.extend([(start, less), (less, start)]);
                    }
                    let mut all: Vec<State> = (0..OTHERS).map(|_| self.other(&state, &new, &mut luck)).collect();
                    if old.len() > 1 {
                        all.extend(self.varied(new, &mut luck));
                    }
                    for rows in all {
                        let more = rows.iter().fold(state.clone(), |state, row| with(&state, *row));
                        if self.space.kept(&more) {
                            let step =
                                if let [row] = rows[..] { Step::Arrive { row, like: Some(old[0]) } } else { Step::Together };
                            let more = self.space.add(more, start, step, FAR);
                            self.pairs.push((start, more));
                        }
                    }
                }
            }
        }
    }

    /// The tables whose rows a later run asks for. If it reads all of them as a whole, the one that the rows of the model come from.
    pub fn heads(&self) -> Vec<usize> {
        if self.cursors.is_empty() { vec![self.main()] } else { self.cursors.iter().map(|c| c.table).collect() }
    }

    /// A row and those that go with it by this column, or by a key that is only theirs. With each of them the same under another key, and newer.
    pub fn relatives(&mut self, state: &State, row: Place, column: Option<usize>, partners: &Partners) -> Option<(State, State)> {
        let (mut old, mut new, mut now) = (vec![row], vec![], state.clone());
        let mut asked: Vec<Vec<(usize, String)>> = vec![vec![]];
        while new.len() < old.len() {
            let (i, one) = (new.len(), old[new.len()]);
            let t = one.0 as usize;
            if self.space.tables[t].times().is_some() {
                return None;
            }
            let was = self.space.tables[t].rows[one.1 as usize].clone();
            let mut next = was.clone();
            for (c, value) in &asked[i] {
                next[*c] = self.space.tables[t].columns[*c].pool.iter().position(|v| v.as_ref() == Some(value))? as u8;
            }
            let keys = self.space.keys(t).into_iter().chain(column.filter(|_| i == 0));
            for c in keys.filter(|c| !asked[i].iter().any(|a| a.0 == *c)).collect::<Vec<usize>>() {
                next[c] = self.space.novel(&now, t, c).unwrap_or(was[c]);
            }
            if let Some((mark, value)) = self.space.newer(state, t).filter(|(mark, _)| !asked[i].iter().any(|a| a.0 == *mark)) {
                next[mark] = value;
            }
            let place = (one.0, self.space.tables[t].row(next.clone()));
            now = with(&now, place);
            new.push(place);
            let known: Vec<usize> = old.iter().map(|o| o.0 as usize).collect();
            for (_, other, pairs) in partners.iter().filter(|p| p.0 == t && !known.contains(&p.1)) {
                if pairs.iter().all(|p| was[p.here] == next[p.here]) {
                    continue;
                }
                for theirs in Space::rows(state, *other).filter(|o| self.space.meet(t, one.1, *other, *o, pairs)) {
                    let value = |p: &Pair| Some((p.there, self.space.wanted(t, place.1, p)?.to_string()));
                    asked.push(pairs.iter().map(value).collect::<Option<_>>()?);
                    old.push((*other as u8, theirs));
                }
            }
        }
        Some((old, new))
    }

    /// These rows with nothing in them that is there already, as far as there is something else: whatever goes wrong then, no promise about
    /// what is there twice would have helped.
    fn other(&mut self, state: &State, rows: &State, luck: &mut Luck) -> State {
        let mut found = vec![];
        for place in rows {
            let t = place.0 as usize;
            let (keys, table) = (self.space.keys(t), &mut self.space.tables[t]);
            let mut row: Row = table.rows[place.1 as usize].clone();
            for (c, column) in table.columns.iter().enumerate().filter(|(c, _)| table.mark != Some(*c) && !keys.contains(c)) {
                let used: Vec<u8> = Space::rows(state, t).map(|r| table.rows[r as usize][c]).collect();
                let free = |v: &u8| !used.contains(v) && !column.barred.contains(v) && column.pool[*v as usize].is_some();
                let free: Vec<u8> = (0..column.usual() as u8).filter(free).collect();
                if column.live && !column.shared && !free.is_empty() {
                    row[c] = free[luck.pick(free.len())];
                }
            }
            found.push((place.0, table.row(row)));
        }
        found
    }

    /// These rows as they are, each time with another value in one of them; those that only differ in how new they are, first.
    fn varied(&mut self, rows: State, luck: &mut Luck) -> Vec<State> {
        let mut changes: Vec<(bool, u64, usize, usize, u8)> = vec![];
        for (i, row) in rows.iter().enumerate() {
            let t = row.0 as usize;
            let keys = self.space.keys(t);
            let table = &self.space.tables[t];
            let all = self.space.changes(t, &table.rows[row.1 as usize]).into_iter();
            changes.extend(
                all.filter(|(c, _)| table.mark == Some(*c) || !keys.contains(c) && !table.columns[*c].shared)
                    .map(|(c, v)| (table.mark != Some(c), (luck.next() * 1e9) as u64, i, c, v)),
            );
        }
        changes.sort_unstable();
        let mut found = vec![rows.clone()];
        for (_, _, i, c, value) in changes.into_iter().take(MOST) {
            let table = &mut self.space.tables[rows[i].0 as usize];
            let mut row: Row = table.rows[rows[i].1 as usize].clone();
            row[c] = value;
            let mut other = rows.clone();
            other[i].1 = table.row(row);
            found.push(other);
        }
        found
    }

    /// The rows that came between two states, or those that are gone, if they are one that a later run goes by and what belongs to it, and
    /// nothing that is there anyway asks for any of the others.
    pub fn family(&self, a: &State, b: &State) -> Option<Vec<Step>> {
        let (gone, new) = Space::difference(a, b);
        let (rows, rest) = match (gone.len(), new.len()) {
            (0, 2..) => (&new, a),
            (2.., 0) => (&gone, b),
            _ => return None,
        };
        let (partners, heads) = (self.partners(), self.heads());
        let meet = |x: &Place, y: &Place| {
            let mut both = partners.iter().filter(|p| (p.0, p.1) == (x.0 as usize, y.0 as usize));
            both.any(|(t, other, pairs)| self.space.meet(*t, x.1, *other, y.1, pairs))
        };
        for head in rows.iter().filter(|row| heads.contains(&(row.0 as usize))) {
            let mut known = vec![*head];
            while let Some(next) = rows.iter().find(|row| {
                let mut kin = known.iter().filter(|k| meet(k, row));
                !known.contains(row) && kin.any(|k| !rest.iter().any(|old| old.0 == k.0 && meet(old, row)))
            }) {
                known.push(*next);
            }
            if known.len() == rows.len() {
                let like = |row: &Place| self.space.nearest(rest, *row);
                let step = |row: Place| if gone.is_empty() { Step::Arrive { row, like: like(&row) } } else { Step::Gone { row } };
                return Some(known.into_iter().map(step).collect());
            }
        }
        None
    }

    /// What was done from one state to another, one thing after the other.
    pub fn steps_between(&self, a: &State, b: &State) -> Vec<Step> {
        self.family(a, b).unwrap_or_else(|| vec![self.space.between(a, b)])
    }
}
