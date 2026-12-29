//! How late may a row be? The answer lies where a day ends and where the SQL stops looking back. So there are days on which the newest row is from
//! such a moment, and one more row that is older by just as much, give or take a second. To the oldest of them something happens in another table:
//! a later run looks at the new rows, and may not see it. And if it looks back from the newest row of all, how far apart may two new ones be?
use crate::lab::Lab;
use crate::space::{FAR, Luck, Move, Place, Row, Space, State, Step, with};
use crate::sql::{Kind, Sql};
use crate::values::{Class, class, day_number, day_text, time_text};
use std::collections::BTreeSet;

const DAY: i64 = 86_400;

impl Lab<'_> {
    pub fn delays(&mut self) {
        let Some(Ok(again)) = self.project.nodes[self.model].again.as_ref() else { return };
        let sql = Sql::new(&again.sql);
        // `max(day) - 3` looks back as well
        let numbers =
            (0..sql.tokens.len()).filter(|i| sql.kind(*i) == Some(Kind::Number)).filter_map(|i| sql.raw(i).parse::<i64>().ok());
        let spans: BTreeSet<i64> =
            numbers.filter(|n| (1..400).contains(n)).map(|n| n * DAY).chain(self.when.spans.iter().copied()).collect();
        let days: BTreeSet<i64> = [0, 1, 2]
            .into_iter()
            .chain(spans.iter().map(|s| s / DAY).filter(|d| *d > 0).flat_map(|d| [d - 1, d, d + 1]))
            .collect();
        let days: Vec<i64> = days.into_iter().take(14).collect();
        let yesterday = self.when.clock.yesterday;
        let clocked = self.clocked() || sql.stop_clock(yesterday) != sql.text;
        let day = day_number(yesterday).unwrap() * DAY; // the first day of a month, or the next one is, and that is the first of a week
        let noon = day + DAY / 2;
        let give = |at: i64| [at - 1, at, at + 1];
        let starts: Vec<u32> = (0..self.space.states.len() as u32).filter(|s| self.space.depth[*s as usize] == 0).collect();
        for (t, mark) in self.cursors.iter().map(|c| (c.table, c.column)).collect::<Vec<_>>() {
            let kind = class(&self.space.tables[t].columns[mark].kind);
            // the newest row, and then the late ones
            let mut found: Vec<(i64, Vec<i64>)> = match kind {
                _ if self.space.tables[t].times().is_some() => continue,
                Class::Date if clocked => {
                    [day, day - DAY].map(|at| (at, days.iter().map(|d| day - (d + 1) * DAY).collect())).to_vec()
                }
                Class::Date => [day, day + DAY].map(|at| (at, days.iter().map(|d| at - d * DAY).collect())).to_vec(),
                Class::Time if clocked => {
                    let ends =
                        days.iter().flat_map(|d| [noon - d * DAY, day - d * DAY]).chain(spans.iter().map(|s| noon + DAY - s));
                    let late: Vec<i64> = ends.flat_map(give).filter(|at| *at < noon).collect();
                    [noon, day, day - 1].map(|at| (at, late.clone())).to_vec()
                }
                Class::Time => [day, day + DAY, day + 10 * 3600, day + DAY - 1]
                    .map(|at| {
                        let back = days.iter().map(|d| d * DAY).chain(spans.iter().copied()).flat_map(give).filter(|s| *s > 0);
                        (at, back.map(|s| at - s).collect())
                    })
                    .to_vec(),
                _ => continue,
            };
            found.iter_mut().for_each(|(at, late)| late.retain(|l| l < at || clocked));
            // between two runs there is no more than a day if they go by the clock
            let whole = kind == Class::Date;
            let far = days.iter().map(|d| d * DAY).chain(spans.iter().copied());
            let far: BTreeSet<i64> =
                far.flat_map(|s| if whole { [s; 3] } else { give(s) }).filter(|s| *s > 0 && !clocked).collect();
            let mut told = false;
            for start in &starts {
                let state = self.space.states[*start as usize].clone();
                let (own, rest): (State, State) = state.iter().partition(|p| p.0 as usize == t);
                let [old] = own[..] else { continue };
                let base = self.space.tables[t].rows[old.1 as usize].clone();
                let (kin, company, alone) = self.apart_from(&state, (t, mark), old);
                let nobody = vec![];
                for (at, late) in &found {
                    let Some(newest) = self.placed((t, mark), &base, *at) else { continue };
                    let a = with(&rest, newest);
                    let late_since = late.iter().min().copied();
                    let oldest = late_since.and_then(|at| self.placed((t, mark), &kin, at));
                    // one day is enough to see how late a row may be
                    let late = late.iter().filter(|_| !told).filter_map(|at| self.placed((t, mark), &kin, *at));
                    let rows: BTreeSet<Place> = late.chain(oldest).collect();
                    let step = |row, more: &State| {
                        if more.is_empty() { Step::Arrive { row, like: Some(newest) } } else { Step::Together }
                    };
                    for row in rows {
                        // nothing that happens to a customer changes an order without lines
                        let last = Some(row) == oldest;
                        for more in [alone.then_some(&nobody), (last || !alone).then_some(&company)].into_iter().flatten() {
                            let b = more.iter().fold(with(&a, row), |b, one| with(&b, *one));
                            if self.space.kept(&a) && self.space.kept(&b) {
                                let first = self.space.add(a.clone(), *start, Step::Change { from: old, to: newest }, FAR);
                                let second = self.space.add(b, first, step(row, more), FAR);
                                self.pairs.push((first, second));
                                if last && more.len() == company.len() {
                                    self.beside(second, t);
                                }
                            }
                        }
                    }
                    if let Some(at) = late_since {
                        self.behind((*start, &a, (old, newest)), (t, mark), &state, at);
                    }
                    if told {
                        break;
                    }
                }
                let company = if alone { nobody } else { company };
                for at in if whole { vec![day + DAY] } else { vec![day + DAY, day + 2 * DAY - 1] } {
                    let Some(first) = self.placed((t, mark), &base, day) else { continue };
                    let Some(next) = self.placed((t, mark), &kin, at) else { continue };
                    let a = with(&rest, first);
                    let b = company.iter().fold(with(&a, next), |b, one| with(&b, *one));
                    let (other, mut more, alone) = self.apart_from(&b, (t, mark), next);
                    more.retain(|_| !alone);
                    for further in far.iter().rev().take(if told { 1 } else { far.len() }) {
                        let Some(last) = self.placed((t, mark), &other, at + further) else { continue };
                        let c = more.iter().fold(with(&b, last), |c, one| with(&c, *one));
                        if [&a, &b, &c].into_iter().all(|state| self.space.kept(state)) {
                            let one = self.space.add(a.clone(), *start, Step::Change { from: old, to: first }, FAR);
                            let step = |row, like, more: &State| {
                                if more.is_empty() { Step::Arrive { row, like: Some(like) } } else { Step::Together }
                            };
                            let two = self.space.add(b.clone(), one, step(next, first, &company), FAR);
                            let three = self.space.add(c, two, step(last, next, &more), FAR);
                            self.pairs.push((two, three));
                            self.ahead.push([one, two, three]);
                        }
                    }
                }
                told |= !self.pairs.is_empty();
            }
        }
    }

    /// A row that is so late, and with it all but one of those that belong to it: that one comes after the next run.
    fn behind(
        &mut self,
        (start, a, (old, newest)): (u32, &State, (Place, Place)),
        (t, mark): (usize, usize),
        state: &State,
        at: i64,
    ) {
        let partners = self.partners();
        let columns = partners.iter().filter(|p| p.0 == t).flat_map(|p| &p.2).map(|p| Some(p.here));
        for column in [None].into_iter().chain(columns).collect::<BTreeSet<Option<usize>>>() {
            let Some((_, family)) = self.relatives(state, old, column, &partners) else { continue };
            let Some(head) = self.placed((t, mark), &self.space.tables[t].rows[family[0].1 as usize].clone(), at) else {
                continue;
            };
            for last in &family[1..] {
                let b = family[1..].iter().filter(|one| *one != last).fold(with(a, head), |b, one| with(&b, *one));
                let c = with(&b, *last);
                if [a, &b, &c].into_iter().all(|state| self.space.kept(state)) {
                    let like = self.space.nearest(&b, *last);
                    let first = self.space.add(a.clone(), start, Step::Change { from: old, to: newest }, FAR);
                    let second = self.space.add(b, first, Step::Together, FAR);
                    let third = self.space.add(c, second, Step::Arrive { row: *last, like }, FAR);
                    self.pairs.push((second, third));
                }
            }
        }
    }

    /// The same row from another moment.
    fn placed(&mut self, (t, mark): (usize, usize), row: &Row, at: i64) -> Option<Place> {
        let table = &mut self.space.tables[t];
        let column = &mut table.columns[mark];
        let value = if class(&column.kind) == Class::Date { day_text(at.div_euclid(DAY)) } else { time_text(at) };
        // a place is a small number
        let room = column.pool.len() < 250 || column.pool.contains(&Some(value.clone()));
        let mut row = row.clone();
        row[mark] = room.then(|| column.place(value))?;
        Some((t as u8, table.row(row)))
    }

    /// The same row with keys that nobody has yet, what belongs to it, and whether it can come alone.
    fn apart_from(&mut self, state: &State, (t, mark): (usize, usize), like: Place) -> (Row, State, bool) {
        let mut kin = self.space.tables[t].rows[like.1 as usize].clone();
        for c in self.space.keys(t).into_iter().filter(|c| *c != mark) {
            kin[c] = self.space.fresh(state, t, c).unwrap_or(kin[c]);
        }
        let alone = with(state, (like.0, self.space.tables[t].row(kin.clone())));
        let alone = self.space.kept(&alone);
        let partners = self.partners();
        match self.relatives(state, like, None, &partners) {
            Some((_, mut new)) if new.len() > 1 => (self.space.tables[t].rows[new.remove(0).1 as usize].clone(), new, alone),
            _ => (kin, vec![], true),
        }
    }

    /// What can happen in the other tables then, and after that to a row that has found another partner than those before it.
    fn beside(&mut self, from: u32, t: usize) {
        let (state, mut luck) = (self.space.states[from as usize].clone(), Luck(11));
        let elsewhere = |one: &Move| match one {
            Move::First(other) => *other as usize != t,
            Move::Arrive { like: row, .. } | Move::Gone(row) | Move::Change(row, ..) => row.0 as usize != t,
            Move::Follow { .. } => false,
        };
        let mut few = |space: &mut Space, state: &State, most: usize, fits: &dyn Fn(&Move) -> bool| {
            let (mut moves, mut next) = (space.happens(state), vec![]);
            moves.retain(fits);
            while !moves.is_empty() && next.len() < most {
                next.extend(space.make(state, moves.swap_remove(luck.pick(moves.len()))));
            }
            next
        };
        for (state, step) in few(&mut self.space, &state, 120, &elsewhere) {
            let to = self.space.add(state.clone(), from, step, FAR);
            self.pairs.push((from, to));
            let Step::Arrive { row: new, like: Some(like) } = step else { continue };
            let table = &self.space.tables[new.0 as usize];
            let [a, b] = [new, like].map(|row| &table.rows[row.1 as usize]);
            if !(0..a.len()).any(|c| table.columns[c].shared && a[c] != b[c]) {
                continue;
            }
            let own = |one: &Move| matches!(one, Move::Gone(row) | Move::Change(row, ..) if *row == new);
            for (state, step) in few(&mut self.space, &state, 12, &own) {
                let last = self.space.add(state, to, step, FAR);
                self.pairs.push((to, last));
            }
        }
    }
}
