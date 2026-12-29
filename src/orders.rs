//! Where the order of the rows decides, a model has more than one result, and nobody knows which one comes out. Two versions differ there only
//! if no order gives them the same.
use crate::engine::Res;
use crate::lab::{Lab, Mixed, Mode, W, digest, numbers};
use crate::space::Space;
use crate::sql::quote;
use std::collections::HashSet;

/// At first, so many orders are drawn by lot for all states at once, and then so many more for those that are left.
const ROUNDS: [usize; 2] = [4, 16];
/// All orders of a state are tried after that if there are no more than this. If there are, its rows are sorted by each column, and so many
/// other orders are drawn.
const ALL: usize = 720;
const SOME: usize = 24;
/// So many values are as much as the engine should have to hold.
const MANY: usize = 6_000_000;
/// In so many states the rows are shuffled so many times to see whether the order matters, if it does not where the last ones come first.
const SHUFFLED: (usize, usize) = (2000, 2);

/// How the rows of a table are read for other orders: from where, with which further columns, joined to what, and by what they are sorted.
type Lay = (String, Vec<String>, String, String);

impl Lab<'_> {
    /// Of the states in which another model does not give the same, those in which it gives something else whatever the order of the rows is,
    /// and those of which nobody knows, as there are too many orders. Where the order is known to matter, it is `luck` which result comes out.
    pub fn apart_always(
        &mut self,
        worlds: &[u32],
        luck: &HashSet<u32>,
        other: usize,
        only: Option<&[String]>,
    ) -> Res<(Vec<u32>, Vec<u32>)> {
        let mut left = worlds.to_vec();
        for (round, most) in ROUNDS.into_iter().enumerate() {
            if left.is_empty() {
                return Ok((left, vec![]));
            }
            if !self.mixed.get(round).is_some_and(|m| m.other == other && left.iter().all(|w| m.worlds.contains(w))) {
                self.mixed.truncate(round);
                let orders = (MANY / left.len() / self.weight).clamp(1, most);
                self.shuffle(round, &left, orders)?;
                self.keep(round, other)?;
                self.mixed.push(Mixed { other, worlds: left.iter().copied().collect(), every: HashSet::new() });
            }
            let same = self.meet(round, only)?;
            left.retain(|w| !same.contains(w));
        }
        if left.is_empty() {
            return Ok((left, vec![]));
        }
        let round = ROUNDS.len();
        if self.mixed.get(round).is_none_or(|m| m.other != other) {
            self.mixed.truncate(round);
            // where the order did not matter so far, some of the states are enough
            let size = |w: &u32| (self.space.states[*w as usize].len(), *w);
            let (mut some, mut steady): (Vec<u32>, Vec<u32>) = left.iter().partition(|w| luck.contains(w));
            [&mut some, &mut steady].into_iter().for_each(|all| all.sort_unstable_by_key(size));
            some.extend(steady.into_iter().take(50));
            let (columns, mut room) = (self.sorters().len(), MANY / self.weight);
            some.retain(|w| {
                let turns = self.turns(*w, true, columns);
                let fits = turns <= room;
                room -= if fits { turns } else { 0 };
                fits
            });
            let every = some.iter().copied().filter(|w| self.orders(*w).is_some()).collect();
            // what is too much for the engine is too much the next time as well
            if self.permute(round, &some, true).and_then(|()| self.keep(round, other)).is_err() {
                some.clear();
            }
            self.mixed.push(Mixed { other, worlds: some.into_iter().collect(), every });
        }
        if self.mixed[round].worlds.is_empty() {
            return Err("there are too many orders".into());
        }
        let same = self.meet(round, only)?;
        let tried = &self.mixed[round];
        let steady = |w: &u32| !luck.contains(w);
        // if the order mattered after all in every single one of those, it may do so in the others
        let shown: Vec<&u32> = left.iter().filter(|w| steady(w) && tried.worlds.contains(w)).collect();
        let doubtful = !shown.is_empty() && shown.iter().all(|w| same.contains(w));
        left.retain(|w| !same.contains(w));
        Ok(left.into_iter().partition(|w| tried.every.contains(w) || steady(w) && !doubtful))
    }

    /// The number of orders in which the rows of a state can lie, unless there are too many.
    fn orders(&self, world: u32) -> Option<usize> {
        let few = |n: usize| Some(n).filter(|n| *n <= ALL);
        (0..self.inputs.len())
            .map(|t| Space::rows(&self.space.states[world as usize], t).count())
            .try_fold(1, |all, n| few(all * (1..=n).try_fold(1, |ways, i| few(ways * i))?))
    }

    /// In so many orders `permute` computes a state. If the tables between the models are `loose`, each order comes more than once, unless it
    /// is one of many, and each of them for both orders of the parts of a `union all`.
    fn turns(&self, world: u32, loose: bool, columns: usize) -> usize {
        let times = if loose && self.lifted().any(|v| self.loose(v)) { SOME } else { 1 };
        let both = if self.swapped.is_empty() { 1 } else { 2 };
        both * self.orders(world).map_or(2 * columns + SOME, |n| n * times.div_ceil(n))
    }

    /// The columns by which the rows are sorted where there are too many orders.
    fn sorters(&self) -> Vec<(usize, usize)> {
        (0..self.inputs.len())
            .flat_map(|t| (0..self.space.tables[t].columns.len()).map(move |c| (t, c)))
            .filter(|(t, c)| self.space.tables[*t].columns[*c].live)
            .take(20)
            .collect()
    }

    /// Computes all models for other orders of the rows. The number of the order takes the place of that of the state, and `lots` says which
    /// ones there are.
    /// Tables that a model reads from another one are shuffled as well if they are `loose`.
    fn lay(&mut self, name: usize, lots: &str, swap: &str, loose: bool, each: impl Fn(&Lab, usize) -> Lay) -> Res<()> {
        let mut sql = format!(
            "create or replace table sin.orders_{name} as select (row_number() over ())::int - 1 as w, *, {swap} as swap from ({lots});\n"
        );
        for (t, n) in self.inputs.iter().enumerate() {
            let (rows, more, join, by) = each(self, t);
            sql += &format!(
                "create or replace table {} as select o.w as {W}, r.* exclude ({W}, {}) from sin.orders_{name} o join {rows} r on r.{W} = o.state {join} order by o.w, {by};\n",
                self.table_in(*n, Mode::Mixed),
                more.join(", ")
            );
        }
        for v in self.lifted() {
            let lift = |sql: &str, lots: &str| self.lift(sql, Mode::Mixed, lots, 0, i32::MAX as usize);
            let part = |sql: &str, swap: u8| lift(sql, &format!("(from sin.orders_{name} where swap = {swap})"));
            let lots = || format!("order by _sin.w, {}", lot("_sin_q", "_sin.k", name));
            let by = self.order.get(&v).cloned().unwrap_or_else(|| if loose && self.loose(v) { lots() } else { String::new() });
            let all = match self.swapped.get(&v) {
                Some(other) => format!("({} {by}) union all ({} {by})", part(&self.sql[&v], 0), part(other, 1)),
                None => format!("{} {by}", lift(&self.sql[&v], &format!("sin.orders_{name}"))),
            };
            sql += &format!("create or replace table {} as {all};\n", self.table_in(v, Mode::Mixed));
        }
        self.engine.ask(&sql).map(drop)
    }

    /// The same orders by lot for all of these states.
    fn shuffle(&mut self, name: usize, worlds: &[u32], orders: usize) -> Res<()> {
        let list = worlds.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let lots = format!("select state, unnest(range({orders})) as k from (select {} as state)", numbers(&list, "int"));
        self.lay(name, &lots, "k % 2", true, |lab, t| {
            let rows = format!(
                "(select *, rowid as _sin_n from {} where {W} in (select state from sin.orders_{name}))",
                lab.table(lab.inputs[t])
            );
            (rows, vec!["_sin_n".into()], String::new(), lot("r._sin_n", "o.k", name))
        })
    }

    /// Every order of the rows of these states, or some if there are too many.
    fn permute(&mut self, name: usize, worlds: &[u32], loose: bool) -> Res<()> {
        let columns = self.sorters();
        // for each table: how many rows, in how many orders, and after how many numbers the next one comes
        let mut lists: Vec<Vec<usize>> = vec![vec![]; 3 + 3 * self.inputs.len()];
        for w in worlds {
            let every = self.orders(*w);
            lists[0].push(*w as usize);
            lists[1].push(self.turns(*w, loose, columns.len()));
            lists[2].push(every.is_some() as usize);
            let mut before = 1;
            for t in 0..self.inputs.len() {
                let rows = Space::rows(&self.space.states[*w as usize], t).count();
                let ways = if every.is_some() { (1..=rows).product() } else { 1 };
                [rows, ways, before].into_iter().enumerate().for_each(|(i, n)| lists[3 + 3 * t + i].push(n));
                before *= ways;
            }
        }
        let names = (0..self.inputs.len()).flat_map(|t| ["n", "ways", "before"].map(|name| format!("{name}{t}")));
        let names = ["state", "orders", "every"].map(String::from).into_iter().chain(names);
        let lists = lists.iter().zip(names).map(|(list, name)| {
            format!("{} as {name}", numbers(&list.iter().map(usize::to_string).collect::<Vec<_>>().join(","), "int"))
        });
        let lots = format!("select *, unnest(range(orders)) as k from (select {})", lists.collect::<Vec<_>>().join(", "));
        self.permutations()?;
        self.lay(name, &lots, "k * 2 // orders", loose, |lab, t| {
            let own: Vec<(usize, usize)> =
                columns.iter().enumerate().filter(|(_, c)| c.0 == t).map(|(i, c)| (i, c.1)).collect();
            let (mut more, mut cells, mut cases) = (vec!["_sin_n".to_string()], String::new(), String::new());
            for (i, c) in own {
                let column = quote(&lab.space.tables[t].columns[c].name);
                cells += &format!(", row_number() over (partition by {W} order by {column} nulls last, rowid) as _sin_n{i}");
                cases += &format!(" when o.k = {} then r._sin_n{i} when o.k = {} then -r._sin_n{i}", 2 * i, 2 * i + 1);
                more.push(format!("_sin_n{i}"));
            }
            let rows = format!(
                "(select *, row_number() over (partition by {W} order by rowid) as _sin_n{cells} from {} where {W} in (select state from sin.orders_{name}))",
                lab.table(lab.inputs[t])
            );
            let join = format!(
                "left join sin.permutations p on o.every = 1 and p.n = o.n{t} and p.k = (o.k // o.before{t}) % o.ways{t} and p.row = r._sin_n"
            );
            let by = format!(
                "case when o.every = 1 then p.place{cases} when o.k < {} then r._sin_n else {} end",
                2 * columns.len(),
                lot("r._sin_n", "o.k", name)
            );
            (rows, more, join, by)
        })
    }

    /// The orders in which so many rows can lie: in the `k`th one, a `row` is at that `place`.
    fn permutations(&mut self) -> Res<()> {
        if self.engine.ask("select 1 from sin.permutations limit 1").is_ok() {
            return Ok(());
        }
        let mut lists: [Vec<String>; 4] = Default::default();
        for n in 1..=6 {
            for k in 0..(1..=n).product::<usize>() {
                let (mut number, mut left) = (k, (1..=n).collect::<Vec<usize>>());
                for place in 0..n {
                    let row = left.remove(number % left.len());
                    number /= left.len() + 1;
                    [n, k, row, place].into_iter().zip(&mut lists).for_each(|(value, list)| list.push(value.to_string()));
                }
            }
        }
        let [n, k, row, place] = lists.map(|list| numbers(&list.join(","), "int"));
        let sql = format!("create table sin.permutations as select {n} as n, {k} as k, {row} as row, {place} as place");
        self.engine.ask(&sql).map(drop)
    }

    /// What was computed last for this model and another one stays for a while.
    fn keep(&mut self, name: usize, other: usize) -> Res<()> {
        let mut sql = String::new();
        for (of, node) in [("ours", self.model), ("theirs", other)] {
            sql += &if self.always.contains_key(&node) {
                format!(
                    "create or replace table sin.{of}_{name} as select o.w as {W}, a.* from sin.orders_{name} o, sin.always{node} a;\n"
                )
            } else {
                let table = self.table_in(node, Mode::Mixed);
                format!("drop table if exists sin.{of}_{name}; alter table {table} rename to {of}_{name};\n")
            };
        }
        let others = self.inputs.iter().copied().chain(self.lifted()).filter(|n| *n != self.model && *n != other);
        sql += &others.map(|n| format!("drop table if exists {};\n", self.table_in(n, Mode::Mixed))).collect::<String>();
        self.engine.ask(&sql).map(drop)
    }

    /// The states in which both give the same, each for an order of its own.
    fn meet(&mut self, name: usize, only: Option<&[String]>) -> Res<HashSet<u32>> {
        let [ours, theirs] = ["ours", "theirs"].map(|of| format!("sin.{of}_{name}"));
        let row = self.row(&ours, &theirs, only)?;
        let results = |table: &str| {
            let digest = digest(table, &row);
            format!(
                "(select distinct state, coalesce(n, 0) as n, coalesce(h, 0) as h from sin.orders_{name} o left join {digest} d on d.{W} = o.w)"
            )
        };
        let same = format!("select distinct state as w from {} join {} using (state, n, h)", results(&ours), results(&theirs));
        Ok(self.worlds(&same)?.into_iter().collect())
    }

    /// The states in which a model gives something else when the rows are shuffled: the order can matter although the opposite one gives the
    /// same, as it does for the second one of three rows.
    pub fn shuffled(&mut self, node: usize) -> Res<HashSet<u32>> {
        let (most, orders) = SHUFFLED;
        let three = |w: &u32| (0..self.inputs.len()).any(|t| Space::rows(&self.space.states[*w as usize], t).nth(2).is_some());
        let few = |all: Vec<u32>| all.iter().copied().step_by(all.len().div_ceil(most / 2).max(1)).collect::<Vec<u32>>();
        let (crowds, others) = self.fine().filter(three).partition(|w| self.space.crowded(*w));
        let some = [few(crowds), few(others)].concat();
        if some.is_empty() || self.shuffle(LOOSE, &some, orders).is_err() {
            return Ok(HashSet::new());
        }
        let (plain, mixed) = (self.table(node), self.table_in(node, Mode::Mixed));
        let row = self.row(&plain, &mixed, None)?;
        let sql = format!(
            "select distinct state as w from sin.orders_{LOOSE} o left join {} a on a.{W} = o.w left join {} b on b.{W} = o.state where a.n is distinct from b.n or a.h is distinct from b.h",
            digest(&mixed, &row),
            digest(&plain, &row)
        );
        Ok(self.worlds(&sql)?.into_iter().collect())
    }

    /// Evaluates a state alone, with its rows as they were when they were shuffled for this time.
    pub fn alone_shuffled(&mut self, world: u32, time: usize) -> Res<()> {
        let lay = |n: &usize| {
            let by = lot("rowid", &time.to_string(), LOOSE);
            format!(
                "create or replace table {} as from {} where {W} = {world} order by {by};\n",
                self.table_in(*n, Mode::Mixed),
                self.table(*n)
            )
        };
        let sql: String = self.inputs.iter().map(lay).collect();
        self.engine.ask(&sql)?;
        let text = if time % 2 == 1 { Mode::Turned } else { Mode::Plain };
        self.alone_by(world, Mode::Mixed, text, &format!("order by {}", lot("_sin_q", &time.to_string(), LOOSE)))
    }

    /// Does the model give the same for every order of the rows of a state, or for many of them if there are too many?
    pub fn settled(&mut self, world: u32) -> Res<bool> {
        self.permute(LOOSE, &[world], true)?;
        let mixed = self.table_in(self.model, Mode::Mixed);
        let row = self.row(&mixed, &mixed, None)?;
        let sql = format!(
            "select 1 as w from (select distinct n, h from sin.orders_{LOOSE} o left join {} d on d.{W} = o.w) having count(*) > 1",
            digest(&mixed, &row)
        );
        Ok(self.worlds(&sql)?.is_empty())
    }

    /// Does a model give for one of the orders in which the rows of a state can lie what it gives alone? Yes as well if there are too many.
    pub fn any_order(&mut self, world: u32, node: usize) -> Res<bool> {
        if self.always.contains_key(&node) || self.orders(world).is_none() {
            return Ok(true);
        }
        for loose in [false, true] {
            self.permute(LOOSE, &[world], loose)?;
            let (alone, mixed) = (self.single(node), self.table_in(node, Mode::Mixed));
            let row = self.row(&alone, &mixed, None)?;
            let sql = format!(
                "select 1 as w from sin.orders_{LOOSE} o left join {} a on a.{W} = o.w left join {} b on true where a.n is not distinct from b.n and a.h is not distinct from b.h limit 1",
                digest(&mixed, &row),
                digest(&alone, &row)
            );
            if !self.worlds(&sql)?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The name of orders that nobody keeps.
const LOOSE: usize = 9;

/// A number by lot, as SQL.
fn lot(row: &str, time: &str, salt: usize) -> String {
    format!("(hash({row}, {time}::bigint, {salt}) >> 2)::bigint")
}
