//! Ordinary days: the small databases from which a check starts. There is a row in each table, every test on the way passes, the model
//! returns something, and its own tests pass, too. Such a day is drawn by lot, and mended value by value where that is not enough.
use crate::engine::Res;
use crate::lab::{Cause, Lab, Seen, Stop, W};
use crate::origin::Col;
use crate::space::{Luck, Space, State, Table};
use crate::sql::quote;
use crate::values::{Class, SHAPES, Strict, class, garbage, pool};
use std::collections::{HashMap, HashSet};

/// What is wrong with a day, the worst first.
#[derive(Clone)]
struct Flaws {
    stops: bool,
    empty: usize, // the model returns nothing, and so far it is from there to a row; 1 if only the one that it is compared with returns some
    way: Vec<usize>, // tests on the way that fail
    idle: bool,   // the model returns what it returns without any data
    own: usize,   // so many tests of the model fail
}

impl Flaws {
    fn rank(&self) -> (bool, usize, usize, bool, usize) {
        (self.stops, self.empty, self.way.len(), self.idle, self.own)
    }

    fn passes(&self) -> bool {
        !self.stops && self.way.is_empty() && self.empty < 2
    }
}

#[derive(Clone)]
struct Day {
    state: State,
    flaws: Flaws,
    told: u128,                             // the columns of the result in which there is something, and not only 0
    odd: (usize, usize, usize, u32, usize), // fields without a value, rows, models on the way that return none, columns of the result in which there is nothing, values that are not the usual ones
}

/// Columns that have to be equal are one family, and get one value.
struct Families {
    of: Vec<Vec<usize>>,      // of each column of each table
    values: Vec<Vec<String>>, // that the columns of a family can have, the usual one first
}

impl Lab<'_> {
    /// The most ordinary day, and then those that have values which the others do not have.
    pub fn ordinary(&mut self) -> Res<Vec<State>> {
        // what stops the run by itself would spoil nearly every day that has many columns
        let usual = self.draw(&self.families(), false, 1);
        let mut said = HashMap::new();
        self.evaluate(&usual, &mut said)?;
        if said.is_empty() {
            self.sift(&usual, self.second * 4)?;
        }
        let families = self.families();
        let (mut days, mut said) = self.search(&families, false)?;
        if !days.first().is_some_and(|d| d.flaws.passes()) {
            // some models look for what is odd: a table without rows, a row without a partner, an empty field
            let (more, words) = self.search(&families, true)?;
            days.extend(more);
            said = said.or(words);
        }
        days.sort_by_key(|d| (d.flaws.rank(), d.odd));
        if days.first().is_some_and(|d| d.flaws.stops || d.flaws.empty > 1) {
            // or for many rows at once, as `having count(*) >= 6` does
            let few: Vec<State> = days.iter().take(50).map(|d| d.state.clone()).collect();
            let many = self.swollen(&few);
            days.extend(self.judge_days(&families, many, &mut HashSet::new())?.0);
            days.sort_by_key(|d| (d.flaws.rank(), d.odd));
        }
        while let Some(best) = days.first().filter(|d| !d.flaws.stops && !d.flaws.way.is_empty()) {
            let name = |t: &usize| self.project.tests[*t].name.clone();
            if let Some(t) =
                best.flaws.way.iter().find(|t| self.project.tests[**t].reads.iter().all(|r| self.always.contains_key(r)))
            {
                return Err(format!("dbt never gets this far, because {} always fails", name(t)));
            }
            // no small database passes this test, so it says something about larger ones
            let gone = best.flaws.way.clone();
            self.ignored.extend(gone.iter().map(|t| (*t, None)));
            days.iter_mut().for_each(|d| d.flaws.way.retain(|t| !gone.contains(t)));
            days.sort_by_key(|d| (d.flaws.rank(), d.odd));
        }
        if !days.first().is_some_and(|d| d.flaws.passes()) {
            let stops = days.first().is_some_and(|d| d.flaws.stops);
            let said = said.filter(|_| stops).map(|said| format!("the run stops on ordinary data: {said}"));
            return Err(said.unwrap_or_else(|| "no data was found for which the model returns anything".into()));
        }
        let best = self.plain(&families, days.remove(0))?;
        days.insert(0, best.clone());
        let (mut starts, mut covered): (Vec<State>, HashSet<(u8, usize, u8)>) = (vec![], HashSet::new());
        let mut told = 0;
        days.retain(|d| d.flaws.passes() && d.flaws.rank() == best.flaws.rank());
        // whatever happens to a tax that is 0 is not seen, so the first ones are those with something new in the result
        for (day, seen) in days.iter().map(|d| (d, true)).chain(days.iter().map(|d| (d, false))) {
            let cells = |(t, r): &(u8, u32)| {
                self.space.tables[*t as usize].rows[*r as usize].iter().enumerate().map(|(c, v)| (*t, c, *v)).collect::<Vec<_>>()
            };
            let cells: Vec<(u8, usize, u8)> = day.state.iter().flat_map(cells).collect();
            let more = if seen { day.told & !told != 0 } else { cells.iter().any(|c| !covered.contains(c)) };
            if starts.is_empty() || more && starts.len() < 12 {
                covered.extend(cells);
                told |= day.told;
                starts.push(day.state.clone());
            }
        }
        self.guarded(&starts[0])?;
        Ok(starts)
    }

    /// A text that is no number, or no day, stops the run, as it should. But where the SQL keeps some of them away, it means to keep them all.
    fn guarded(&mut self, usual: &State) -> Res<()> {
        let unfit = std::mem::take(&mut self.values.unfit);
        // where the most ordinary text stops the run, nothing keeps texts away on purpose
        let plain = |(col, texts): (&Col, &Vec<String>)| texts.iter().find(|text| *text == "a").map(|text| (*col, text.clone()));
        let plain: Vec<(Col, String)> = unfit.iter().filter_map(plain).collect();
        self.instead(usual, &plain)?;
        let kept: Vec<Col> =
            plain.iter().zip(&self.seen).filter(|(_, seen)| **seen == Seen::Fine).map(|(one, _)| one.0).collect();
        for col in kept {
            let texts: Vec<(Col, String)> = unfit[&col].iter().take(60).map(|text| (col, text.clone())).collect();
            let said = self.instead(usual, &texts)?;
            let stops: Vec<usize> = (0..texts.len()).filter(|w| said.get(w).is_some_and(|said| garbage(said))).collect();
            if let Some(first) = stops.first() {
                let cause =
                    Cause::Values(self.space.title(self.project, col), stops.iter().map(|w| texts[*w].1.clone()).collect());
                self.stops.push(Stop { cause, said: said[first].clone() });
                self.values.strict.retain(|s| s.column != col);
            }
        }
        Ok(())
    }

    /// Runs the models on a usual day in which one text is another one each time, and says where that stops them. Nobody gets these texts later.
    fn instead(&mut self, usual: &State, texts: &[(Col, String)]) -> Res<HashMap<usize, String>> {
        let size = |lab: &Lab, col: Col| lab.space.tables[col.0].columns[col.1].pool.len() as u8;
        let before: Vec<u8> = texts.iter().map(|one| size(self, one.0)).collect();
        let states: Vec<State> = texts.iter().map(|one| self.with(usual, std::slice::from_ref(one))).collect();
        for (one, before) in texts.iter().zip(before) {
            let new = before..size(self, one.0);
            self.space.tables[one.0.0].columns[one.0.1].barred.extend(new);
        }
        let mut said = HashMap::new();
        self.evaluate(&states, &mut said)?;
        Ok(said)
    }

    /// DuckDB casts on its own, as in a union or where a text is compared with a number, and only a run of the models shows it. As long as the
    /// most ordinary day stops at a text, that column gets others, which fit. Returns whether values were tried, so that the tables have to be made again.
    pub fn suit(&mut self, tables: impl Fn(&mut Lab) -> Vec<Table>) -> Res<bool> {
        let mut touched = false;
        for _ in 0..40 {
            let usual = self.draw(&self.families(), false, 1).remove(0);
            let mut said = HashMap::new();
            self.evaluate(std::slice::from_ref(&usual), &mut said)?;
            let Some(first) = said.remove(&0).filter(|said| garbage(said)) else { break };
            // every text gets a name of its own, so that DuckDB says which one it does not like
            let name = |root: Col| format!("qz{}qz{}qz", root.0, root.1);
            let texts: Vec<Col> = self
                .space
                .tables
                .iter()
                .enumerate()
                .flat_map(|(t, table)| (0..table.columns.len()).map(move |c| (t, c)))
                .filter(|c| {
                    let column = &self.space.tables[c.0].columns[c.1];
                    class(&column.kind) == Class::Text && column.pool[0].is_some()
                })
                .collect();
            let value = |lab: &Lab, c: &Col| {
                usual.iter().find(|p| p.0 as usize == c.0).and_then(|p| lab.space.tables[c.0].text(p.1, c.1).map(str::to_string))
            };
            let quoted = |said: &str, v: &str| said.contains(&format!("'{v}'")) || said.contains(&format!("\"{v}\""));
            let mut odd: Vec<Col> =
                texts.iter().copied().filter(|c| value(self, c).is_some_and(|v| quoted(&first, &v))).collect();
            if odd.is_empty() {
                odd = texts.iter().copied().filter(|c| value(self, c).is_some_and(|v| v.len() == 1)).collect();
            }
            let named: Vec<(Col, String)> = odd.iter().map(|c| (*c, name(self.values.root(*c)))).collect();
            touched = true;
            let named = self.with(&usual, &named);
            self.evaluate(&[named], &mut said)?;
            let Some(second) = said.remove(&0).map(|s| s.to_ascii_lowercase()) else { break };
            let guilty: Vec<Col> = odd.into_iter().filter(|c| second.contains(&name(self.values.root(*c)))).collect();
            let Some(one) = guilty.first() else { break };
            let shapes: Vec<&str> = SHAPES[1..].iter().copied().chain(["[a, b]", "[1, 2]", "{}", "true"]).collect();
            let states: Vec<State> = shapes
                .iter()
                .map(|s| self.with(&usual, &guilty.iter().map(|c| (*c, s.to_string())).collect::<Vec<_>>()))
                .collect();
            self.evaluate(&states, &mut said)?;
            let fits: Vec<&str> = shapes
                .iter()
                .enumerate()
                .filter(|(w, s)| self.seen[*w] != Seen::Not && !said.get(w).is_some_and(|said| quoted(said, s)))
                .map(|s| *s.1)
                .collect();
            let class = [("2.5", Class::Float), ("1", Class::Int), (SHAPES[4], Class::Time), (SHAPES[3], Class::Date)]
                .into_iter()
                .find(|(shape, _)| fits.contains(shape));
            let mut new: Vec<String> = class.map_or(vec![], |(_, class)| pool(class, "", &[], &self.when));
            fits.iter().for_each(|v| {
                if !new.iter().any(|n| n == v) {
                    new.push(v.to_string())
                }
            });
            self.values.strict.push(Strict { column: *one, value: value(self, one).unwrap_or_default(), said: first });
            for c in guilty {
                self.values.pools.insert(c, new.clone());
            }
            let links = std::mem::take(&mut self.space.links);
            self.space = Space::new(tables(self), links);
        }
        Ok(touched)
    }

    /// The same day with other values in some columns.
    fn with(&mut self, state: &State, new: &[(Col, String)]) -> State {
        let row = |(t, row): &(u8, u32)| {
            let table = &mut self.space.tables[*t as usize];
            let mut cells = table.rows[*row as usize].clone();
            for ((_, c), value) in new.iter().filter(|n| n.0.0 == *t as usize) {
                let pool = &mut table.columns[*c].pool;
                let place = pool.iter().position(|v| v.as_ref() == Some(value)).unwrap_or(pool.len());
                if place == pool.len() {
                    pool.push(Some(value.clone()));
                }
                cells[*c] = place as u8;
            }
            (*t, table.row(cells))
        };
        state.iter().map(row).collect()
    }

    fn families(&self) -> Families {
        let mut roots: Vec<Col> = vec![];
        let mut family = |c: Col| {
            let root = self.values.twin(c);
            roots.iter().position(|r| *r == root).unwrap_or_else(|| {
                roots.push(root);
                roots.len() - 1
            })
        };
        let of: Vec<Vec<usize>> = self
            .space
            .tables
            .iter()
            .enumerate()
            .map(|(t, table)| (0..table.columns.len()).map(|c| family((t, c))).collect())
            .collect();
        let mut values: Vec<Vec<String>> = vec![vec![]; roots.len()];
        for (table, of) in self.space.tables.iter().zip(&of) {
            for (column, f) in table.columns.iter().zip(of) {
                // what is no number that anybody has seen is on no ordinary day
                column.fit().filter(|v| !["inf", "nan"].contains(&v.as_str())).for_each(|v| {
                    if !values[*f].contains(v) {
                        values[*f].push(v.clone())
                    }
                });
            }
        }
        Families { of, values }
    }

    /// Draws days, and mends the best ones as long as that helps. Returns them with what DuckDB says about those at which it stops.
    fn search(&mut self, families: &Families, odd: bool) -> Res<(Vec<Day>, Option<String>)> {
        let mut found: HashSet<State> = HashSet::new();
        let drawn = self.draw(families, odd, 6000);
        let (mut days, said) = self.judge_days(families, drawn, &mut found)?;
        for _ in 0..12 {
            days.sort_by_key(|d| (d.flaws.rank(), d.odd));
            let Some(best) = days.first().map(|d| d.flaws.rank()).filter(|rank| *rank != (false, 0, 0, false, 0)) else { break };
            let near: Vec<State> = days.iter().take(3).map(|d| d.state.clone()).collect();
            let near: Vec<State> = near.iter().flat_map(|s| self.mended(families, s)).collect();
            let (more, _) = self.judge_days(families, near, &mut found)?;
            let better = more.iter().any(|d| d.flaws.rank() < best);
            days.extend(more);
            if !better {
                break;
            }
        }
        days.sort_by_key(|d| (d.flaws.rank(), d.odd));
        Ok((days, said))
    }

    /// The first one has the usual value in every column.
    fn draw(&mut self, families: &Families, odd: bool, rounds: usize) -> Vec<State> {
        let (mut luck, mut states) = (Luck(2), vec![]);
        for round in 0..rounds {
            let mut state: State = vec![];
            let empty: Vec<bool> = families.of.iter().map(|_| odd && luck.next() < 0.2).collect();
            for row in 0..if round < 4000 { 1 } else { 1 + round % 3 } {
                let usual = |v: &Vec<String>| row.min(v.len().max(1) - 1);
                let mut pick = || -> Vec<usize> {
                    families
                        .values
                        .iter()
                        .map(|v| if round == 0 || v.len() < 2 || luck.next() < 0.6 { usual(v) } else { luck.pick(v.len()) })
                        .collect()
                };
                let common = pick();
                let apart: Vec<Option<Vec<usize>>> =
                    (0..families.of.len()).map(|t| (odd && (round + t) % 3 == 0).then(&mut pick)).collect();
                // what an expression makes of a column, its partner has to be
                let mut made: HashMap<usize, String> = HashMap::new();
                for link in &self.values.links {
                    let (t, c) = link.from;
                    let family = families.of[t][c];
                    let value = families.values[family].get(apart[t].as_ref().unwrap_or(&common)[family]);
                    if let Some(gives) = value.and_then(|v| link.gives.get(v)).filter(|_| round == 0 || luck.next() < 0.8) {
                        made.extend(link.to.iter().map(|(t, c)| (families.of[*t][*c], gives.clone())));
                    }
                }
                for t in (0..families.of.len()).filter(|t| !empty[*t]) {
                    let pick = apart[t].as_ref().unwrap_or(&common);
                    let (mut cells, mut there): (Vec<u8>, HashSet<usize>) = Default::default();
                    for (column, family) in self.space.tables[t].columns.iter().zip(&families.of[t]) {
                        let usual = column.pool[0].is_none();
                        let none = column
                            .pool
                            .iter()
                            .position(Option::is_none)
                            .filter(|_| if usual { round == 0 || luck.next() < 0.6 } else { odd && luck.next() < 0.2 });
                        let values = &families.values[*family];
                        // two columns of one row need not be equal because something compares them
                        let alone = !there.insert(*family) && round > 0 && luck.next() < 0.3;
                        let other = alone.then(|| values.get(luck.pick(values.len().max(1)))).flatten();
                        let wanted = other.or_else(|| made.get(family)).or_else(|| values.get(pick[*family]));
                        let place = |v: Option<&String>| {
                            (0..column.pool.len()).find(|i| column.pool[*i].as_ref() == v && !column.barred.contains(&(*i as u8)))
                        };
                        let first = || (0..column.pool.len()).find(|i| !column.barred.contains(&(*i as u8)));
                        cells.push(none.or_else(|| place(wanted)).or_else(first).unwrap_or(0) as u8);
                    }
                    state.push((t as u8, self.space.tables[t].row(cells)));
                }
            }
            state.sort_unstable();
            states.push(state);
        }
        states
    }

    /// The days that differ from this one in one value, wherever that value is, or in one row.
    fn mended(&mut self, families: &Families, state: &State) -> Vec<State> {
        let near = self.space.moves(state);
        let each = near.len().div_ceil(1000).max(1);
        let mut found: Vec<State> =
            near.into_iter().step_by(each).filter_map(|one| Some(self.space.make(state, one)?.0)).collect();
        for (family, values) in families.values.iter().enumerate().filter(|(_, v)| v.len() > 1) {
            found.extend(values.iter().map(|value| self.put(families, state, family, value)));
        }
        found
    }

    /// The same day with this value wherever the family is.
    fn put(&mut self, families: &Families, state: &State, family: usize, value: &String) -> State {
        let mut new: State = vec![];
        for (t, row) in state {
            let table = &mut self.space.tables[*t as usize];
            let mut cells = table.rows[*row as usize].clone();
            for (c, _) in families.of[*t as usize].iter().enumerate().filter(|(_, f)| **f == family) {
                if let Some(v) = table.columns[c].pool.iter().position(|v| v.as_ref() == Some(value)) {
                    cells[c] = v as u8;
                }
            }
            new.push((*t, table.row(cells)));
        }
        new.sort_unstable();
        new
    }

    /// The same day with the usual value wherever that does no harm: what happens later is told from there.
    fn plain(&mut self, families: &Families, mut day: Day) -> Res<Day> {
        for _ in 0..5 {
            let mut back: Vec<(usize, State)> = vec![];
            for (family, values) in families.values.iter().enumerate().filter(|(_, v)| v.len() > 1) {
                back.push((family, self.put(families, &day.state, family, &values[0])));
            }
            back.retain(|b| b.1 != day.state);
            let harmless = |d: &Day| d.flaws.rank() <= day.flaws.rank() && d.odd < day.odd;
            let (alone, _) = self.judge_days(families, back.iter().map(|b| b.1.clone()).collect(), &mut HashSet::new())?;
            back.retain(|b| alone.iter().any(|d| d.state == b.1 && harmless(d)));
            // as many of them together as still pass
            let (mut state, mut together) = (day.state.clone(), vec![]);
            for (family, _) in &back {
                state = self.put(families, &state, *family, &families.values[*family][0]);
                together.push(state.clone());
            }
            let (together, _) = self.judge_days(families, together, &mut HashSet::new())?;
            let Some(best) = together.into_iter().filter(harmless).min_by_key(|d| d.odd) else { break };
            day = best;
        }
        Ok(day)
    }

    /// Runs the models and the tests on days that were not there yet.
    fn judge_days(
        &mut self,
        families: &Families,
        states: Vec<State>,
        found: &mut HashSet<State>,
    ) -> Res<(Vec<Day>, Option<String>)> {
        let mut states: Vec<State> = states.into_iter().filter(|s| self.space.kept(s) && found.insert(s.clone())).collect();
        if states.is_empty() {
            return Ok((vec![], None));
        }
        // beside them, a day without any data
        let last = states.len();
        states.push(vec![]);
        let mut said = HashMap::new();
        self.evaluate(&states, &mut said)?;
        states.pop();
        said.remove(&last);
        let way = self.stopping();
        let full = self.filled(self.model, last)?;
        let other = self.other.map_or(Ok(HashSet::new()), |node| self.filled(node, last))?;
        let idle: HashSet<u32> =
            if self.inputs.is_empty() { HashSet::new() } else { self.like(&self.table(self.model), last)?.into_iter().collect() };
        let far = if full.is_empty() && other.is_empty() { self.reach(last + 1)? } else { vec![0; last] };
        let empty = |w: u32| {
            if full.contains(&w) {
                0
            } else if other.contains(&w) {
                1
            } else {
                100_000 - far[w as usize]
            }
        };
        let own = self
            .project
            .tests
            .iter()
            .enumerate()
            .filter(|(_, t)| t.error && t.node == Some(self.model) && t.reads.iter().all(|r| self.inside(*r)));
        let mut fails = vec![0; last + 1];
        for t in own.map(|t| t.0).collect::<Vec<_>>() {
            let asked = self.outcome(t, &[]).unwrap_or_default();
            asked.halts.into_iter().chain(asked.fails).for_each(|w| fails[w as usize] += 1);
        }
        let fine: HashSet<u32> = self.fine().collect();
        let others: Vec<usize> = self.lifted().filter(|v| *v != self.model).collect();
        let mut quiet = vec![others.len(); last + 1];
        if !others.is_empty() {
            let rows = others.iter().map(|v| format!("select distinct {W} as w from {}", self.table(*v))).collect::<Vec<_>>();
            for w in self.worlds(&rows.join(" union all "))? {
                quiet[w as usize] -= 1;
            }
        }
        let (told, columns) = self.shows(last)?;
        let flaws = |w: u32| Flaws {
            stops: !fine.contains(&w),
            way: way.iter().filter(|(_, worlds)| worlds.contains(&w)).map(|t| t.0).collect(),
            empty: empty(w),
            idle: idle.contains(&w),
            own: fails[w as usize],
        };
        let days = states
            .into_iter()
            .enumerate()
            .map(|(w, state)| {
                let (none, rows, rare) = self.oddity(families, &state);
                let odd = (none, rows, quiet[w], columns - told[w].count_ones(), rare);
                Day { flaws: flaws(w as u32), told: told[w], odd, state }
            })
            .collect();
        Ok((days, said.into_iter().min().map(|(_, said)| said)))
    }

    /// In which columns of the result is there something on each of these days, and how many could there be?
    fn shows(&mut self, days: usize) -> Res<(Vec<u128>, u32)> {
        let table = self.table(self.model);
        let columns: Vec<(String, String)> = self.columns(&table)?.into_iter().take(128).collect();
        let some = columns.iter().map(|(name, kind)| match class(kind) {
            Class::Float => format!("bool_or(isfinite({0}) and {0} <> 0)", quote(name)),
            Class::Int => format!("bool_or({} <> 0)", quote(name)),
            _ => format!("count({}) > 0", quote(name)),
        });
        let some: Vec<String> = some.map(|some| format!("if({some}, '1', '0')")).collect();
        let mut told = vec![0; days];
        if !some.is_empty() {
            for row in self.engine.ask(&format!("select {W} as w, {} as told from {table} group by all", some.join(" || ")))? {
                let (Some(w), Some(all)) = (row["w"].as_u64(), row["told"].as_str()) else { continue };
                if let Some(told) = told.get_mut(w as usize) {
                    *told = u128::from_str_radix(all, 2).unwrap_or_default();
                }
            }
        }
        Ok((told, columns.len() as u32))
    }

    /// On which of these days does a model return something?
    fn filled(&mut self, node: usize, days: usize) -> Res<HashSet<u32>> {
        // a model that reads no data may well be empty for ever
        let all = if self.inputs.is_empty() {
            "sin.worlds".to_string()
        } else {
            format!("(select {W} as w from {})", self.table(node))
        };
        Ok(self.worlds(&format!("select distinct w from {all}"))?.into_iter().filter(|w| (*w as usize) < days).collect())
    }

    fn oddity(&self, families: &Families, state: &State) -> (usize, usize, usize) {
        let missing = (0..self.space.tables.len()).filter(|t| !state.iter().any(|p| p.0 as usize == *t)).count();
        let (mut none, mut rare): (usize, HashSet<(usize, &str)>) = (missing, HashSet::new());
        for (t, row) in state {
            let table = &self.space.tables[*t as usize];
            for (c, family) in families.of[*t as usize].iter().enumerate() {
                match table.text(*row, c) {
                    None => none += usize::from(table.columns[c].pool[0].is_some()),
                    Some(value) if families.values[*family][0] != value => drop(rare.insert((*family, value))),
                    _ => {}
                }
            }
        }
        (none, state.len(), rare.len())
    }
}
