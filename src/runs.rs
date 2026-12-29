//! Incremental models: a table that is right today, something that happens to the data, and the next run. Is the table then what a
//! full refresh would give? If that is so from every state and for everything that happens, it stays so for any number of runs.
use crate::engine::Res;
use crate::lab::{Lab, Mode, Seen, W, numbers};
use crate::needs::{Broken, Need, has};
use crate::origin::{Col, FIXED, Note, Noted, OWN, Origin, Term, column_name};
use crate::project::Again;
use crate::space::{FAR, Luck, Place, Rule, Space, State, Step};
use crate::sql::{Clock, Sql, quote};
use crate::story::Grid;
use crate::tree::Tree;
use crate::values::{Class, class, moment, written};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// What a later run of a model sends to the engine.
struct Rerun<'a> {
    model: usize,
    again: &'a Again,
    sql: String,
    swapped: String,      // the same with the parts of each `union all` the other way round
    columns: Vec<String>, // of the model, but for those that only say when a run was
    all: String,          // all of them, as dbt lists them
    more: String,         // how to leave out those that only the later SQL has
}

impl Rerun<'_> {
    fn text(&self, mode: Mode) -> &str {
        if mode == Mode::Turned { &self.swapped } else { &self.sql }
    }
}

/// What happens between two runs. `Newer`, `Same` and `Late` compare a row with what the last run has seen, by the column that the model
/// filters on; `Undated` has nothing in that column. A table without such a column, beside others that have one, has `Behind` and `Beside`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Event {
    Nothing,
    Day, // goes by
    First,
    Newer,
    Version, // of something in a snapshot: it starts, and the one before it ends
    Same,
    Late,
    Undated,
    Changed,
    Silent,
    Ended, // a version in a snapshot, and no other one starts
    Behind,
    Beside,
    Gone,
}

impl Event {
    /// Nobody can say that it never happens, so every model has to cope with it.
    pub fn sure(self) -> bool {
        self <= Event::Version
    }
}

/// Something that happens, and the table in which it does.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct What {
    pub event: Event,
    pub table: u8,
}

/// Between a run that saw state `a` and one that sees state `b`.
#[derive(Clone, Copy)]
struct Gap {
    a: u32,
    b: u32,
    what: What,
    second: Option<(u32, What)>, // if two things happened: the state between them, and the other one
    delay: f64,
}

impl Gap {
    fn idle(a: u32, event: Event) -> Gap {
        Gap { a, b: a, what: What { event, table: 0 }, second: None, delay: 0.0 }
    }

    /// One of them by lot; if there is any, one that has to work in any case.
    fn pick(all: &[Gap], sure: bool, luck: &mut Luck) -> Gap {
        let some: Vec<&Gap> = all.iter().filter(|gap| sure && gap.what.event.sure()).collect();
        if some.is_empty() { all[luck.pick(all.len())] } else { *some[luck.pick(some.len())] }
    }

    fn kind(&self) -> (Option<What>, What) {
        self.second.map_or((None, self.what), |(_, second)| (Some(second.max(self.what)), second.min(self.what)))
    }
}

/// The gaps after which the table is not what a full refresh gives, with what DuckDB says if the run stops; and those that nobody knows
/// anything about, because the run stops in one that was tried together with them.
#[derive(Default)]
struct Harm {
    found: HashMap<u32, Option<String>>,
    lost: HashSet<u32>,
}

/// Why does something do harm that has to work in any case?
enum Excuse {
    Needs(Vec<Need>), // it would not if somebody promised that
    None(Vec<Gap>),   // for no reason in the data: here every promise is kept that somebody could make
    Unknown,
}

pub struct Fate {
    pub what: What,
    pub second: Option<What>,
    pub then: Option<Event>, // what it was for an earlier version that went by another column, if that one did not mind any of these
    pub tried: usize,
    pub bad: usize,
    pub needs: Vec<Need>,          // what somebody would have to promise, so that it does no harm
    pub vague: bool,               // it may be the data, but no promise has stood its trial
    pub loss: Option<Loss>,        // the simplest example, if the table can be wrong afterwards
    pub safe: Option<(f64, bool)>, // so many seconds late, or between two new rows, do no harm; and whether that is so for exactly as many
    pub old: Option<bool>,         // did it do harm before a change as well, for the same reasons?
    pub was: Option<(f64, bool)>,  // and up to when a late row did none
    pub more: bool,                // it did before as well, but in fewer cases
}

impl Fate {
    pub fn late(&self) -> bool {
        self.what.event == Event::Late && self.second.is_none()
    }

    /// Two rows that are both new.
    pub fn spread(&self) -> bool {
        self.what.event == Event::Newer && self.second == Some(self.what)
    }
}

/// Two runs and what they leave behind, for somebody who wants to do the same with dbt.
pub struct Replay {
    pub before: Vec<Grid>,
    pub after: Vec<Grid>,
    pub event: Event,
    pub days: [&'static str; 2],
    pub table: Grid,
    pub right: Grid,
}

/// The table after the next run, and what it should be.
pub struct Loss {
    pub before: Vec<Grid>,
    pub after: Vec<Grid>,
    pub events: Vec<String>,
    pub days: Option<Clock>,  // if a day goes by between the two runs
    pub said: Option<String>, // by DuckDB, if the run stops
    pub table: Grid,
    pub other: Option<Grid>, // the same if the rows lie in the opposite order, and that makes a difference
    pub right: Grid,
    pub many: bool,  // it takes many rows
    pub batch: bool, // that arrive at once
}

pub struct Runs {
    pub tables: Vec<Read>,
    pub days: bool,                  // the SQL reads the clock, so there is a day between two runs
    pub stamps: Vec<(String, bool)>, // columns that only say when the run was, so nobody compares them; and whether the next run reads them
    pub trusted: Vec<String>,        // incremental models before this one: what they contain here is what a full refresh gives
    pub tried: usize,
    pub fates: Vec<Fate>,
    pub stops: Option<String>, // what DuckDB says if the next run stops although nothing has happened
}

/// How a later run finds what is new in a table: by a column that it compares with what the model's own table has, or with the clock.
pub struct Read {
    pub name: String,
    pub mark: Option<String>,
    pub clock: bool,
    pub was: Option<String>,   // the column that an earlier version went by
    pub versions: bool,        // it is a snapshot
    pub least: Option<String>, // first rows are those after this one: with `coalesce(max(day), '2020-01-01')`, nothing before that day counts
}

/// A column that decides which rows of a table a later run reads.
#[derive(Clone)]
pub struct Cursor {
    pub table: usize,
    pub column: usize,
    pub clock: bool,
    pub also: Vec<usize>,    // the other dates in `greatest(updated_at, loaded_at)`
    pub with: Option<usize>, // the column whose newest value it is compared with, if that is another one of the same table
    own: Option<Tree>,       // what it is compared with, if that is made of nothing but the model's own table
    least: Option<String>,   // and what that is as long as the table is empty
}

/// What the last run has seen: the rows, and the newest date in each table. With `days`, it was a day before the next one.
struct Past {
    state: State,
    newest: Vec<Option<f64>>,
    days: bool,
}

impl Lab<'_> {
    /// When the two runs are, in seconds.
    fn noons(&self) -> [f64; 2] {
        let Clock { yesterday, today } = self.when.clock;
        [yesterday, today].map(|day| moment(&format!("{day} 12:00:00")).unwrap())
    }

    /// Checks what later runs do. With an earlier version of the model, that one goes through the same runs.
    pub fn runs(&mut self, again: &Again, before: Option<(usize, &Again)>, limit: usize) -> Res<Runs> {
        if let Some(why) = &self.vague {
            return Err(why.clone());
        }
        let run = self.rerun(self.model, again)?;
        let before = before.map(|(model, again)| self.rerun(model, again)).transpose()?;
        self.guess();
        self.take(again);
        self.fall_back();
        let days = self.days(&run)?;
        let tables = self.space.tables.iter().enumerate().map(|(t, table)| Read {
            name: self.project.nodes[table.node].name.clone(),
            mark: table.mark.map(|c| table.columns[c].name.clone()),
            clock: self.cursors.iter().any(|c| c.table == t && c.clock),
            was: table.was.map(|c| table.columns[c].name.clone()),
            versions: table.times().is_some(),
            least: self.cursors.iter().find(|c| c.table == t).and_then(|c| c.least.clone()),
        });
        let tables = tables.collect();
        let all = self.columns(&self.table(self.model))?.into_iter().map(|c| c.0).enumerate();
        let stamps = all.filter(|(_, c)| !run.columns.contains(c)).map(|(i, c)| (c, self.origin.reread(i))).collect();
        let others = self.inputs.iter().chain(&self.views).filter(|n| **n != self.model && Some(**n) != self.other);
        let others = others.map(|n| &self.project.nodes[*n]);
        let trusted = others.filter(|n| n.again.is_some()).map(|n| n.name.clone()).collect();
        let mut runs = Runs { tables, days, stamps, trusted, tried: 0, fates: vec![], stops: None };
        // where the order of the rows decides, a full refresh has no right result that a table could be compared with
        let shaky = self.unsteady(self.model)?;
        let steady: Vec<u32> = self.fine().filter(|w| !shaky.contains(w)).collect();
        if steady.is_empty() {
            return Err("the order of the rows decides what a full refresh gives".into());
        }

        // first of all, nothing happens, or nothing but that a day goes by
        let mut parts: Vec<(Vec<Gap>, Harm, bool)> = vec![];
        let idle: Vec<Gap> = steady.iter().map(|a| Gap::idle(*a, Event::Nothing)).collect();
        if let Some(Some(said)) = self.harm(&run, &idle[..1], false)?.found.remove(&0) {
            return Ok(Runs { stops: Some(said), tried: 1, ..runs });
        }
        let bad = self.harm(&run, &idle, false)?;
        let mut broken: HashSet<u32> = bad.found.keys().chain(&bad.lost).map(|i| idle[*i as usize].a).collect();
        parts.push((idle, bad, false));
        if days {
            // the last run cannot have seen what is newer than itself
            let gone = self.earlier()?;
            let last = self.noons()[0];
            let known = |a: &&u32| !gone.contains(a) && self.known(&self.space.states[**a as usize], last);
            let idle: Vec<Gap> = steady.iter().filter(known).map(|a| Gap::idle(*a, Event::Day)).collect();
            let known: HashSet<u32> = idle.iter().map(|gap| gap.a).collect();
            broken.extend(steady.iter().filter(|a| !known.contains(a)));
            let bad = self.harm(&run, &idle, true)?;
            broken.extend(bad.found.keys().chain(&bad.lost).map(|i| idle[*i as usize].a));
            parts.push((idle, bad, false));
        }

        // everything that can happen after an ordinary day, and then as many other days as there is room for, by lot. Where the table is wrong
        // anyway, nothing else is to blame.
        let mut luck = Luck(4);
        let good: HashSet<u32> = steady.iter().copied().filter(|a| !broken.contains(a)).collect();
        let steady: HashSet<u32> = steady.into_iter().collect();
        let mut starts: Vec<(u8, u64, u32)> = good
            .iter()
            .filter(|a| self.space.depth[**a as usize] < FAR)
            .map(|a| (self.space.depth[*a as usize].min(2), 0, *a))
            .collect();
        starts.sort_unstable();
        starts.iter_mut().for_each(|s| s.1 = (luck.next() * 1e9) as u64);
        starts.sort_unstable();
        let mut gaps = self.apart(&good, &steady, days);
        gaps.extend(self.firsts(&good, &steady, days, limit / 20));
        for (depth, _, a) in starts.iter().take(limit / 4) {
            let past = self.past(&self.space.states[*a as usize], days);
            gaps.extend(self.steps(&past, *a, &steady, (*depth > 0).then_some((24, &mut luck))));
            if gaps.len() >= limit {
                break;
            }
        }
        // what takes many rows is another question than what one row does
        let crowd = |gap: &Gap| gap.what.event != Event::First && self.crowded(gap);
        let (crowds, gaps): (Vec<Gap>, Vec<Gap>) = gaps.into_iter().partition(crowd);
        let bad = self.harm(&run, &gaps, days)?;

        // two things that do no harm alone can do it together
        let harmful: HashSet<What> = bad.found.keys().map(|w| gaps[*w as usize].what).collect();
        let harmless = |gap: &Gap| !harmful.contains(&gap.what);
        let mut pairs: Vec<Gap> = self.distant(&good, &steady, days).into_iter().filter(harmless).collect();
        for (_, _, a) in starts.iter().take(400) {
            let past = self.past(&self.space.states[*a as usize], days);
            let first: Vec<Gap> = self.steps(&past, *a, &steady, None).into_iter().filter(harmless).collect();
            for n in 0..first.len().min(12) {
                let first = Gap::pick(&first, n % 2 == 0, &mut luck);
                let next: Vec<Gap> = self.steps(&past, first.b, &steady, None).into_iter().filter(harmless).collect();
                for n in 0..next.len().min(12) {
                    let then = Gap::pick(&next, n % 2 == 0, &mut luck);
                    pairs.push(self.both(first, then));
                }
            }
            if pairs.len() >= limit / 2 {
                break;
            }
        }
        let worse = self.harm(&run, &pairs, days)?;
        let many = self.harm(&run, &crowds, days)?;
        parts.extend([(gaps, bad, false), (pairs, worse, false), (crowds, many, true)]);

        let luck = before.as_ref().map(|before| self.unsteady(before.model)).transpose()?.unwrap_or_default();
        let rows = format!("select distinct {W} as w from {}", self.table(self.model));
        let rows: HashSet<u32> = self.worlds(&rows)?.into_iter().collect();
        for (gaps, bad, many) in &parts {
            let early = days && gaps.first().is_some_and(|gap| gap.what.event != Event::Nothing);
            let mut old = before.as_ref().and_then(|before| self.harm(before, gaps, early).ok());
            // where the order of the rows decided, nobody knows what was right
            let known = |i: &u32| [gaps[*i as usize].a, gaps[*i as usize].b].iter().all(|w| !luck.contains(w));
            old.iter_mut().for_each(|old| old.found.retain(|i, _| known(i)));
            let lost = |i: &u32| bad.lost.contains(i) || old.as_ref().is_some_and(|old| old.lost.contains(i));
            let was: Option<HashSet<u32>> = old.as_ref().map(|old| old.found.keys().copied().collect());
            // to a version that went by another column it may have been something else, and that is told apart if it never did any harm there
            let then = if was.is_some() { self.as_before(gaps, days) } else { vec![None; gaps.len()] };
            let mut minded: HashMap<_, (usize, usize, usize)> = HashMap::new();
            for i in (0..gaps.len() as u32).filter(|i| !lost(i) && then[*i as usize].is_some()) {
                let (tried, old, new) = minded.entry((gaps[i as usize].kind(), then[i as usize])).or_default();
                *tried += 1;
                *old += usize::from(was.as_ref().is_some_and(|was| was.contains(&i)));
                *new += usize::from(bad.found.contains_key(&i));
            }
            let mut kinds: BTreeMap<(Option<What>, What, Option<Event>), Vec<u32>> = BTreeMap::new();
            for i in (0..gaps.len() as u32).filter(|i| !lost(i)) {
                let (kind, then) = (gaps[i as usize].kind(), then[i as usize]);
                let then = then
                    .filter(|_| minded.get(&(kind, then)).is_some_and(|(tried, old, new)| *tried >= 5 && *old == 0 && *new > 0));
                kinds.entry((kind.0, kind.1, then)).or_default().push(i);
            }
            runs.tried += kinds.values().map(Vec::len).sum::<usize>();
            for ((second, what, then), all) in kinds {
                let (bad, good): (Vec<u32>, Vec<u32>) = all.into_iter().partition(|i| bad.found.contains_key(i));
                // a table without rows before and after survives everything, and that says nothing
                let some = |i: &u32| rows.contains(&gaps[*i as usize].a) || rows.contains(&gaps[*i as usize].b);
                let idle = [Event::Nothing, Event::Day].contains(&what.event);
                // of the pairs with one event in common, the first one says enough
                let both = [Some(what), second];
                let told = |f: &Fate| {
                    f.old != Some(true) && f.second.is_some() && [Some(f.what), f.second].iter().any(|w| both.contains(w))
                };
                // many rows are worth a word if they do what one or two do not
                let known = |f: &Fate| f.loss.is_some() && f.what == what && f.second.is_none_or(|then| then == what);
                if second.is_some() && runs.fates.iter().any(told) || *many && (bad.is_empty() || runs.fates.iter().any(known)) {
                    continue;
                }
                if !bad.is_empty() || second.is_none() && (idle || good.iter().any(some)) {
                    runs.fates.push(self.fate(&run, gaps, (what, second, then), [&bad, &good], was.as_ref(), early)?);
                }
            }
        }
        Ok(runs)
    }

    fn rerun<'a>(&mut self, model: usize, again: &'a Again) -> Res<Rerun<'a>> {
        let table = self.columns(&self.table(model))?;
        let sql = Sql::new(again.sql.trim().trim_end_matches(';')).stop_clock(self.when.clock.today);
        let mut given = |sql: &str| {
            let later = self.inner(sql, Mode::Plain, |n| (self.table(n), "0".into()));
            self.columns(&format!("(select _sin_q.* from ({later}\n) _sin_q)")).ok()
        };
        // SQL that DuckDB does not take at all stops the run, and that is told there
        let later = given(&sql);
        let swapped = Sql::new(&sql).swapped().filter(|other| given(other) == later).unwrap_or(sql.clone());
        let later = later.unwrap_or(table.clone());
        let only = |a: &[(String, String)], b: &[(String, String)]| -> Vec<String> {
            a.iter().filter(|c| !b.iter().any(|d| d.0 == c.0)).map(|c| quote(&c.0)).collect()
        };
        let (more, less) = (only(&later, &table), only(&table, &later));
        let kinds = again.others == "fail" && later != table;
        if again.others != "ignore" && (kinds || !more.is_empty() || !less.is_empty()) {
            let what = if more.is_empty() && less.is_empty() { "types" } else { "columns" };
            return Err(format!(
                "a later run gives other {what} than the first, and what on_schema_change: {} does then is not supported yet",
                again.others
            ));
        }
        let all: Vec<String> = table.iter().map(|c| quote(&c.0)).collect();
        let more = if more.is_empty() { String::new() } else { format!("exclude ({})", more.join(", ")) };
        // the same day can also stand in the SQL itself, and then it is no clock
        let written = |v: &usize| self.project.nodes[*v].sql.as_ref().is_ok_and(|sql| Clock::named(sql));
        let written = Clock::named(&again.sql) || self.views.iter().any(written);
        let columns = table.into_iter().map(|c| c.0).filter(|c| written || !self.origin.stamp(model, c)).collect();
        Ok(Rerun { model, again, sql, swapped, columns, all: all.join(", "), more })
    }

    /// Does it matter to the next run that a day has gone by?
    fn days(&mut self, run: &Rerun) -> Res<bool> {
        let sql = Sql::new(&run.again.sql);
        let Clock { yesterday, today } = self.when.clock;
        if !self.clocked() && sql.stop_clock(yesterday) == sql.stop_clock(today) {
            return Ok(false);
        }
        let gone = self.earlier()?;
        let other = self.differing(&self.table_in(run.model, Mode::Early), &self.table(run.model), Some(&run.columns))?;
        Ok(self.cursors.iter().any(|c| c.clock) || other.iter().any(|w| !gone.contains(w)))
    }

    /// What one kind of event does, with the clearest example and the promises that would prevent it.
    fn fate(
        &mut self,
        run: &Rerun,
        gaps: &[Gap],
        (what, second, then): (What, Option<What>, Option<Event>),
        [bad, good]: [&[u32]; 2],
        old: Option<&HashSet<u32>>,
        early: bool,
    ) -> Res<Fate> {
        let tried = bad.len() + good.len();
        let delays = |all: &[u32]| all.iter().map(|i| gaps[*i as usize].delay).collect::<Vec<f64>>();
        let (needs, vague) = (vec![], false);
        let mut fate = Fate {
            what,
            second,
            then,
            tried,
            bad: bad.len(),
            needs,
            vague,
            loss: None,
            safe: None,
            old: None,
            was: None,
            more: false,
        };
        // up to when a late row does no harm, or how far apart two new ones may be, if that was found to the second, or to the day where
        // there are only days
        let table = &self.space.tables[what.table as usize];
        let whole = !early && table.mark.is_some_and(|c| class(&table.columns[c].kind) == Class::Date);
        let limit = |bad: Vec<f64>, good: Vec<f64>| {
            let first = bad.into_iter().min_by(f64::total_cmp).unwrap_or(f64::MAX);
            let last = good.into_iter().filter(|d| *d < first).max_by(f64::total_cmp);
            last.filter(|last| first - last <= if whole { 86_400.0 } else { 2.0 } && first >= 60.0).map(|last| match first {
                first if first % 60.0 == 0.0 && !whole => (first, false),
                _ => (last, true),
            })
        };
        let timed = fate.late() || fate.spread();
        if timed {
            fate.safe = limit(delays(bad), delays(good));
        }
        let broken = |i: &u32| self.broken_by(&gaps[*i as usize]);
        // what a change adds is told, and not what was so before
        let sure = [Some(what), second].into_iter().flatten().all(|w| w.event.sure());
        let mut fresh: Vec<u32> = vec![];
        if let Some(old) = old {
            fresh.extend(bad.iter().filter(|i| !old.contains(i)));
            let (was, not): (Vec<u32>, Vec<u32>) = bad.iter().chain(good).partition(|i| old.contains(i));
            if timed {
                fate.was = limit(delays(&was), delays(&not));
            }
            let few = |all: &[u32]| all.iter().step_by(all.len().div_ceil(3000).max(1)).map(broken).collect::<Vec<Broken>>();
            let same = match (fate.safe, fate.was) {
                _ if fresh.is_empty() || was.is_empty() => fresh.is_empty(),
                (Some(now), Some(was)) => now.0 >= was.0,
                (None, Some(_)) => false,
                _ if sure => self.same_reasons(&few(&was), &few(&not), &few(&fresh)),
                _ => was.len() * 2 >= bad.len(),
            };
            fate.old = Some(!was.is_empty() && same);
            fate.more = !was.is_empty() && !same;
        }
        let bad = if fresh.is_empty() || fate.old == Some(true) { bad } else { &fresh };
        if bad.is_empty() {
            return Ok(fate);
        }
        // what has to work in any case is wrong only if every promise is kept that somebody could make
        let mut shown: Vec<Gap> = bad.iter().map(|i| gaps[*i as usize]).collect();
        if sure && what.event != Event::First && fate.safe.is_none() {
            let some = good.iter().step_by(good.len().div_ceil(3000).max(1)).map(|i| gaps[*i as usize]).collect();
            match self.excuse(run, &shown, some, early)? {
                Excuse::Needs(needs) => fate.needs = needs,
                Excuse::None(left) => {
                    if timed {
                        fate.safe = limit(left.iter().map(|gap| gap.delay).collect(), delays(good));
                    }
                    shown = left;
                }
                Excuse::Unknown => fate.vague = true,
            }
        }
        let clear = |gap: &Gap| {
            let broken = self.broken_by(gap).iter().map(|b| b.count_ones()).sum::<u32>();
            (self.space.depth[gap.a as usize], broken, gap.delay as i64, gap.a, gap.b)
        };
        shown.sort_by_cached_key(clear);
        // what goes wrong in one order of the rows only is the second choice
        let (mut best, mut tries) = (None, shown.into_iter().take(30));
        while let Some(gap) = tries.next() {
            let mut ends = vec![];
            for mode in [Mode::Plain, Mode::Turned] {
                let said = self.replay(run, gap, mode, early)?;
                let mut table = self.result(self.model, "sin.one", gap.b)?;
                table.keep(&run.columns);
                ends.push((said, table));
            }
            let [(plain, a), (turned, b)] = [ends.remove(0), ends.remove(0)];
            let sure = plain.is_some() == turned.is_some() && a.without(&b).is_empty() && b.without(&a).is_empty();
            let one = match (plain, turned) {
                (Some(said), _) => (gap, said, a, (!sure).then_some(b)),
                (None, Some(said)) => (gap, said, b, Some(a)),
                _ => continue,
            };
            if sure {
                best = Some(one);
                break;
            }
            if best.is_none() {
                best = Some(one);
                tries = tries.collect::<Vec<Gap>>().into_iter().take(4);
            }
        }
        let Some((gap, said, mut table, mut other)) = best else {
            return Err("what goes wrong among many runs does not go wrong in one alone".into());
        };
        self.alone(gap.b, Mode::Plain)?;
        let mut right = self.result(self.model, &self.single(self.model), gap.b)?;
        right.keep(&run.columns);
        let focus = self.focus(
            right.unlike(&table).into_iter().chain(run.again.key.iter().map(|k| k.to_ascii_lowercase())).collect(),
            &fate.needs,
            &[gap.a, gap.b],
        );
        let way: Vec<u32> = [Some(gap.a), gap.second.map(|s| s.0), Some(gap.b)].into_iter().flatten().collect();
        let mut events: Vec<String> = vec![];
        for pair in way.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|w| &self.space.states[w as usize]);
            match what.event {
                Event::Day => events.push("a day goes by".into()),
                _ => events.extend(self.steps_between(a, b).into_iter().map(|step| self.told(step, &focus))),
            }
        }
        let mut before = self.grids(gap.a);
        let (many, batch) = (self.crowded(&gap), self.batch(&gap));
        let mut tables = vec![&mut table, &mut right];
        tables.extend(other.as_mut());
        focus.on(&mut tables, &mut before);
        let days = early.then_some(self.when.clock);
        let after = self.grids(gap.b);
        fate.loss = Some(Loss { before, after, events, days, said, table, other, right, many, batch });
        Ok(fate)
    }

    /// Are there many rows after it, or did it bring more than one? A version that ends and the next one that starts are one thing, and so is
    /// what belongs together.
    fn crowded(&self, gap: &Gap) -> bool {
        self.space.crowded(gap.b) || self.batch(gap)
    }

    fn batch(&self, gap: &Gap) -> bool {
        let [a, b] = [gap.a, gap.b].map(|w| &self.space.states[w as usize]);
        let (gone, new) = Space::difference(a, b);
        gap.second.is_none() && gone.is_empty() && new.len() > 1 && self.family(a, b).is_none()
    }

    /// The promises that are not kept before or after it.
    fn broken_by(&self, gap: &Gap) -> Broken {
        let (a, b) = (self.broken(gap.a), self.broken(gap.b));
        std::array::from_fn(|k| a[k] | b[k])
    }

    /// What would have prevented the harm that was done in the `bad` gaps, and not in the `good` ones? Every promise stands a trial: the rows
    /// are changed until it is kept, and if the table is wrong all the same, it is not enough.
    fn excuse(&mut self, run: &Rerun, bad: &[Gap], mut good: Vec<Gap>, early: bool) -> Res<Excuse> {
        let (mut bad, mut luck, until) = (bad.to_vec(), Luck(8), self.engine.worked() + self.second * 2);
        let usual = self.guesses.iter().map(|g| g.trust).collect::<Vec<f64>>();
        let (mut answer, mut vain) = (Excuse::Unknown, false);
        for _ in 0..8 {
            let broken = |lab: &Lab, gaps: &[Gap]| gaps.iter().map(|gap| lab.broken_by(gap)).collect::<Vec<Broken>>();
            let harm = broken(self, &bad);
            let needs = match self.cover(&harm, &broken(self, &good), &|_| true) {
                Ok(needs) => needs,
                Err(left) if !vain => {
                    answer = Excuse::None(left.into_iter().map(|i| bad[i]).collect());
                    break;
                }
                Err(_) => break,
            };
            if self.engine.worked() > until {
                break;
            }
            let chosen = self.chosen(&needs);
            let tries = self.repaired(&bad, &harm, &chosen, &mut luck, early)?;
            let harm = self.harm(run, &tries, early)?;
            let known = tries.iter().enumerate().filter(|(i, _)| !harm.lost.contains(&(*i as u32)));
            let (worse, better): (Vec<_>, Vec<_>) = known.partition(|(i, _)| harm.found.contains_key(&(*i as u32)));
            let [worse, better] = [worse, better].map(|all| all.into_iter().map(|(_, gap)| *gap).collect::<Vec<Gap>>());
            let [ill, well] = [&worse, &better].map(|gaps| broken(self, gaps));
            let refuted = ill.iter().any(|b| !chosen.iter().any(|g| has(b, *g)));
            // a promise that cannot be kept where the same thing happens has not stood its trial
            let kept = |g: &&usize| ill.iter().chain(&well).any(|b| !has(b, **g));
            let mut lost: Vec<usize> = chosen.iter().filter(|g| !kept(g)).copied().collect();
            // nor have several that nothing keeps at once: they only say that it cannot happen
            let all = |b: &Broken| !chosen.iter().any(|g| has(b, *g));
            if lost.is_empty() && !ill.iter().chain(&well).any(all) && !broken(self, &good).iter().any(all) {
                lost.extend(chosen.last());
            }
            bad.extend(worse);
            good.extend(better);
            if !refuted && lost.is_empty() {
                answer = Excuse::Needs(needs);
                break;
            }
            vain |= !lost.is_empty();
            lost.into_iter().for_each(|g| self.guesses[g].trust = 0.0);
        }
        self.guesses.iter_mut().zip(usual).for_each(|(guess, trust)| guess.trust = trust);
        Ok(answer)
    }

    /// Some of these gaps with other values in the rows, so that they keep the promises that were chosen.
    fn repaired(&mut self, bad: &[Gap], harm: &[Broken], chosen: &[usize], luck: &mut Luck, early: bool) -> Res<Vec<Gap>> {
        let from = self.space.states.len();
        let mut tries = vec![];
        for first in chosen {
            let hits: Vec<Gap> = bad.iter().zip(harm).filter(|(_, b)| has(b, *first)).map(|(gap, _)| *gap).collect();
            let lots = if hits.len() > 2 { 6 } else { 0 };
            let some: Vec<Gap> = hits.iter().copied().take(2).chain((0..lots).map(|_| hits[luck.pick(hits.len())])).collect();
            for gap in some {
                let way = [Some(gap.a), gap.second.map(|s| s.0), Some(gap.b)].into_iter().flatten();
                let mut ends: Vec<Vec<State>> = vec![way.map(|w| self.space.states[w as usize].clone()).collect()];
                for g in [first].into_iter().chain(chosen.iter().filter(|g| *g != first)) {
                    let mut next = vec![];
                    for states in ends {
                        // the last state has all the rows, and what is changed there is changed in the ones before as well
                        let ways = self.all_ways(&states.last().unwrap().clone(), *g);
                        let ways = ways.iter().map(|way| states.iter().map(|state| changed(state, way)).collect());
                        let mut ways: Vec<Vec<State>> = ways.collect();
                        if ways.is_empty() {
                            ways.push(states);
                        }
                        // values after which something else happens say nothing about it
                        ways.sort_by_cached_key(|states| !self.alike(&gap, states, early));
                        next.extend(ways.into_iter().take(4));
                    }
                    next.truncate(6);
                    ends = next;
                }
                ends.retain(|states| states.iter().all(|state| self.space.kept(state)));
                for states in ends {
                    let depth = self.space.depth[gap.a as usize].min(FAR - 2) + 1;
                    let ids: Vec<u32> =
                        states.into_iter().map(|state| self.space.add(state, gap.a, Step::Start, depth)).collect();
                    tries.push((gap, ids));
                }
            }
        }
        if self.space.states.len() > from {
            self.more(from)?;
        }
        self.since = from;
        let shaky = self.unsteady(self.model);
        self.since = 0;
        let (shaky, usual) = (shaky?, self.unsteady(self.model)?);
        let gone = if early { self.earlier()? } else { HashSet::new() };
        let sound = |w: &u32| self.seen[*w as usize] == Seen::Fine && !shaky.contains(w) && !usual.contains(w);
        let mut gaps = vec![];
        for (gap, ids) in tries.into_iter().filter(|(_, ids)| ids.iter().all(sound)) {
            let (a, b) = (ids[0], *ids.last().unwrap());
            if early && (gone.contains(&a) || !self.known(&self.space.states[a as usize], self.noons()[0])) {
                continue;
            }
            let states: Vec<State> = ids.iter().map(|w| self.space.states[*w as usize].clone()).collect();
            if self.alike(&gap, &states, early) {
                gaps.push(Gap { a, b, second: gap.second.map(|(_, what)| (ids[1], what)), ..gap });
            }
        }
        Ok(gaps)
    }

    /// Does the same thing happen between these states?
    fn alike(&self, gap: &Gap, states: &[State], days: bool) -> bool {
        let past = self.past(&states[0], days);
        let event = |two: &[State]| match gap.second {
            None => self.happened(&past, &two[1]),
            Some(_) => self.event(&past, self.space.between(&two[0], &two[1])),
        };
        let events = states.windows(2).map(|two| event(two).map(|(what, _)| what));
        [Event::Nothing, Event::Day].contains(&gap.what.event)
            || events.eq([Some(gap.what), gap.second.map(|s| s.1)].into_iter().flatten().map(Some))
    }

    /// What these gaps were for a version that went by other columns.
    fn as_before(&mut self, gaps: &[Gap], days: bool) -> Vec<Option<Event>> {
        let turn = |lab: &mut Self| {
            std::mem::swap(&mut lab.cursors, &mut lab.then);
            let tables = lab.space.tables.iter_mut().filter(|t| t.was.is_some());
            tables.for_each(|t| std::mem::swap(&mut t.mark, &mut t.was));
        };
        turn(self);
        let one = |gap: &Gap| {
            self.space.tables[gap.what.table as usize].was.filter(|_| gap.second.is_none())?;
            let past = self.past(&self.space.states[gap.a as usize], days);
            Some(self.happened(&past, &self.space.states[gap.b as usize])?.0.event)
        };
        let all = gaps.iter().map(one).collect();
        turn(self);
        all
    }

    /// Some of the runs, drawn by lot, as many of each kind as there are.
    pub fn replays(&mut self, again: &Again, limit: usize) -> Res<Vec<Replay>> {
        if self.vague.is_some() {
            return Ok(vec![]);
        }
        let run = self.rerun(self.model, again)?;
        self.take(again);
        self.fall_back();
        let days = self.days(&run)?;
        let shaky = self.unsteady(self.model)?;
        let gone = if days { self.earlier()? } else { HashSet::new() };
        let steady: HashSet<u32> = self.fine().filter(|w| !shaky.contains(w)).collect();
        let known = |a: &u32| !days || !gone.contains(a) && self.known(&self.space.states[*a as usize], self.noons()[0]);
        let mut starts: Vec<u32> = steady.iter().copied().filter(known).collect();
        starts.sort_unstable();
        let (mut luck, mut kinds) = (Luck(6), BTreeMap::<Event, Vec<Gap>>::new());
        let few = self.apart(&starts.iter().copied().collect(), &steady, days).into_iter().filter(|gap| !self.crowded(gap));
        few.for_each(|gap| kinds.entry(gap.what.event).or_default().push(gap));
        for _ in 0..if starts.is_empty() { 0 } else { limit * 4 } {
            let a = starts[luck.pick(starts.len())];
            let past = self.past(&self.space.states[a as usize], days);
            let idle = [Some(Event::Nothing), days.then_some(Event::Day)].into_iter().flatten().map(|event| Gap::idle(a, event));
            idle.chain(self.steps(&past, a, &steady, None)).for_each(|gap| kinds.entry(gap.what.event).or_default().push(gap));
        }
        let mut gaps: Vec<Gap> = vec![];
        for all in kinds.values().cycle().take(limit * kinds.len()) {
            let gap = all[luck.pick(all.len())];
            // where the order of the rows can matter, nobody knows which one dbt takes
            if gaps.len() < limit && (shaky.is_empty() || self.settled(gap.a)? && self.settled(gap.b)?) {
                gaps.push(gap);
            }
        }
        let mut found = vec![];
        for early in [false, true] {
            let gaps: Vec<Gap> = gaps.iter().copied().filter(|gap| early == (days && gap.what.event != Event::Nothing)).collect();
            // a run that stops leaves nothing that could be compared
            let Ok(()) = self.rerun_all(&run, &gaps, early) else { continue };
            // which of two rows with one key a merge takes depends on their order, so dbt may do something else there
            let luck = self.different("sin.after", "sin.other")?;
            for (i, gap) in gaps.iter().enumerate().filter(|(i, _)| !luck.contains(&(*i as u32))) {
                found.push(Replay {
                    before: self.grids(gap.a),
                    after: self.grids(gap.b),
                    event: gap.what.event,
                    days: [if early { self.when.clock.yesterday } else { self.when.clock.today }, self.when.clock.today],
                    table: self.rows(self.model, "sin.after", i as u32, u32::MAX as usize)?,
                    right: self.rows(self.model, "sin.right", i as u32, u32::MAX as usize)?,
                });
            }
        }
        Ok(found)
    }

    fn past(&self, state: &State, days: bool) -> Past {
        let state = state.clone();
        let newest = |t: usize| {
            let mark = self.space.tables[t].mark?;
            Space::rows(&state, t).filter_map(|row| self.time(t, mark, row)).map(|time| time.0).max_by(f64::total_cmp)
        };
        let newest = (0..self.space.tables.len()).map(newest).collect();
        Past { state, newest, days }
    }

    /// Everything that can happen to a state before the next run, if nobody promised that it never does, or so much of it by lot.
    fn steps(&mut self, past: &Past, from: u32, steady: &HashSet<u32>, mut some: Option<(usize, &mut Luck)>) -> Vec<Gap> {
        let before = self.space.states[from as usize].clone();
        let (mut gaps, mut moves) = (vec![], self.space.happens(&before));
        moves.reverse();
        while !moves.is_empty() && some.as_ref().is_none_or(|(most, _)| gaps.len() < *most) {
            let at = some.as_mut().map_or(moves.len() - 1, |(_, luck)| luck.pick(moves.len()));
            let there = self.space.there(&before, moves.swap_remove(at));
            let Some((b, step)) = there.filter(|(b, _)| steady.contains(b)) else { continue };
            if let Some((what, delay)) = self.event(past, step).filter(|(what, delay)| self.possible(*what, *delay)) {
                gaps.push(Gap { a: from, b, what, second: None, delay });
            }
        }
        gaps
    }

    /// The same for the states that were made in pairs.
    fn apart(&self, good: &HashSet<u32>, steady: &HashSet<u32>, days: bool) -> Vec<Gap> {
        let one = |(a, b): &(u32, u32)| {
            let past = Some(a)
                .filter(|a| good.contains(a) && steady.contains(b))
                .map(|a| self.past(&self.space.states[*a as usize], days))?;
            let after = &self.space.states[*b as usize];
            let (what, delay) = self.happened(&past, after).filter(|(what, delay)| self.possible(*what, *delay))?;
            Some(Gap { a: *a, b: *b, what, second: None, delay })
        };
        self.pairs.iter().filter_map(one).collect()
    }

    /// Two things that happen between two runs. Of two new rows it is known how far apart they are.
    fn both(&self, first: Gap, then: Gap) -> Gap {
        let time = |gap: &Gap| {
            let [a, b] = [gap.a, gap.b].map(|w| &self.space.states[w as usize]);
            let row = Space::difference(a, b).1.into_iter().find(|row| row.0 == gap.what.table)?;
            self.time(row.0 as usize, self.space.tables[row.0 as usize].mark?, row.1).map(|time| time.0)
        };
        let new = first.what.event == Event::Newer && first.what == then.what;
        let apart = time(&first).zip(time(&then)).filter(|_| new).map(|(a, b)| (a - b).abs());
        Gap { b: then.b, second: Some((first.b, then.what)), delay: apart.unwrap_or(first.delay.max(then.delay)), ..first }
    }

    /// Two rows that are both new, further and further apart.
    fn distant(&self, good: &HashSet<u32>, steady: &HashSet<u32>, days: bool) -> Vec<Gap> {
        let two = |[a, b, c]: &[u32; 3]| {
            let past = Some(a)
                .filter(|a| good.contains(a) && [b, c].iter().all(|w| steady.contains(w)))
                .map(|a| self.past(&self.space.states[*a as usize], days))?;
            let one = |a: u32, b: u32| {
                let past = Past { state: self.space.states[a as usize].clone(), newest: past.newest.clone(), ..past };
                let after = &self.space.states[b as usize];
                let (what, delay) = self.happened(&past, after).filter(|(what, delay)| self.possible(*what, *delay))?;
                Some(Gap { a, b, what, second: None, delay })
            };
            Some(self.both(one(*a, *b)?, one(*b, *c)?))
        };
        self.ahead.iter().filter_map(two).collect()
    }

    /// What the difference between two states is for the next run. If many rows arrive at once, it is what the one of them is that is the
    /// furthest from being new, among those that the run goes by.
    fn happened(&self, past: &Past, after: &State) -> Option<(What, f64)> {
        let ((gone, new), heads) = (Space::difference(&past.state, after), self.heads());
        let read = |rows: State| rows.into_iter().filter(|row| heads.contains(&(row.0 as usize))).collect::<State>();
        match (gone.len(), new.len()) {
            (0, 2..) => {
                let one = |row: Place| self.event(past, Step::Arrive { row, like: None });
                let events: Option<Vec<(What, f64)>> = read(new).into_iter().map(one).collect();
                events?.into_iter().max_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
            }
            (2.., 0) => self.event(past, Step::Gone { row: *read(gone).first()? }),
            _ => self.event(past, self.space.between(&past.state, after)),
        }
    }

    /// Nobody promised that this never happens to a table.
    fn possible(&self, what: What, delay: f64) -> bool {
        let node = &self.project.nodes[self.space.tables[what.table as usize].node];
        let names: &[&str] = match what.event {
            Event::Nothing | Event::Day | Event::Newer => &[],
            Event::First => &["first"],
            Event::Same => &["same"],
            Event::Late => &["late"],
            Event::Undated => &["undated"],
            Event::Behind => &["behind"],
            Event::Changed | Event::Beside | Event::Version => &["change"],
            Event::Silent => &["change", "silent"],
            Event::Gone | Event::Ended => &["delete"],
        };
        let never = names.iter().any(|n| node.never.iter().any(|v| v == n));
        !(never || what.event == Event::Late && node.late.is_some_and(|l| delay > l))
    }

    /// The first rows of a table can be any rows, and many at once. If a later run goes by the clock, they are late rows like others.
    fn firsts(&self, good: &HashSet<u32>, steady: &HashSet<u32>, days: bool, limit: usize) -> Vec<Gap> {
        let marked: Vec<usize> = self.cursors.iter().filter(|c| !c.clock).map(|c| c.table).collect();
        let tables = if self.cursors.is_empty() { vec![self.main()] } else { marked };
        let mut all: Vec<u32> = steady.iter().copied().collect();
        all.sort_unstable();
        let mut gaps = vec![];
        for t in tables.into_iter().filter(|t| *t < self.space.tables.len()) {
            let what = What { event: Event::First, table: t as u8 };
            let dated = |p: &Place| {
                self.space.tables[t].mark.is_none_or(|mark| self.time(t, mark, p.1).is_some_and(|time| self.counts(t, time.0)))
            };
            let first = |b: &u32| {
                let state = &self.space.states[*b as usize];
                let (rows, rest): (State, State) = state.iter().partition(|p| p.0 as usize == t);
                let a = self.space.find(&rest).filter(|a| good.contains(a))?;
                let there = !rows.is_empty() && rows.iter().all(dated) && (!days || self.known(state, self.noons()[1]));
                there.then_some(Gap { a, b: *b, what, second: None, delay: 0.0 })
            };
            if self.possible(what, 0.0) {
                gaps.extend(all.iter().filter_map(first).take(limit));
            }
        }
        gaps
    }

    /// Runs a model again in every gap and looks where its table is not what a full refresh gives, in one order of the rows or in the other.
    fn harm(&mut self, run: &Rerun, gaps: &[Gap], early: bool) -> Res<Harm> {
        const FEW: usize = 500;
        let mut harm = Harm::default();
        let mut kinds: BTreeMap<_, Vec<u32>> = BTreeMap::new();
        (0..gaps.len() as u32).for_each(|i| kinds.entry(gaps[i as usize].kind()).or_default().push(i));
        // all of them at once, unless the run stops somewhere; then a few of one kind at a time, until it is known where
        let mut parts: Vec<Vec<u32>> = vec![(0..gaps.len() as u32).collect()];
        while let Some(all) = parts.pop().filter(|all| !all.is_empty()) {
            let these: Vec<Gap> = all.iter().map(|i| gaps[*i as usize]).collect();
            match self.rerun_all(run, &these, early) {
                Ok(()) => {
                    for after in ["sin.after", "sin.other"] {
                        let bad = self.differing(after, "sin.right", Some(&run.columns))?;
                        harm.found.extend(bad.into_iter().map(|i| (all[i as usize], None)));
                    }
                }
                Err(said) if all.len() == 1 => drop(harm.found.insert(all[0], Some(said))),
                Err(_) if all.len() > FEW => {
                    parts.extend(kinds.values().rev().flat_map(|kind| kind.rchunks(FEW)).map(<[u32]>::to_vec))
                }
                Err(_) => {
                    let kind = gaps[all[0] as usize].kind();
                    let known = harm.found.iter().filter(|(i, said)| said.is_some() && gaps[**i as usize].kind() == kind).count();
                    if known < 5 {
                        let (a, b) = all.split_at(all.len() / 2);
                        parts.extend([b.to_vec(), a.to_vec()]);
                    } else {
                        harm.lost.extend(all);
                    }
                }
            }
        }
        Ok(harm)
    }

    /// The second run in each of these gaps. Afterwards, `sin.after` has the tables, `sin.other` those for the opposite order of the rows, and
    /// `sin.right` what they should be. If several new rows match one row, a merge takes any of them. In `sin.other` it is the last one.
    fn rerun_all(&mut self, run: &Rerun, gaps: &[Gap], early: bool) -> Res<()> {
        let list = |of: fn(&Gap) -> u32| numbers(&gaps.iter().map(|g| of(g).to_string()).collect::<Vec<_>>().join(","), "int");
        let state = |s: &str, mode: Mode| {
            format!(
                "select _sin.w as {W}, _sin_t.* exclude ({W}) from sin.gaps _sin join {} _sin_t on _sin_t.{W} = _sin.{s}",
                self.table_in(run.model, mode)
            )
        };
        let then = if early { Mode::Early } else { Mode::Plain };
        let mut work = format!(
            "create or replace table sin.gaps as select unnest(range({}))::int as w, {} as a, {} as b;
             create or replace table sin.right as {};\n",
            gaps.len(),
            list(|g| g.a),
            list(|g| g.b),
            state("b", Mode::Plain),
        );
        let once = match (run.again.strategy.as_str(), run.again.key.as_slice()) {
            ("merge", key @ [_, ..]) => {
                let on: String = key.iter().map(|k| format!(" and _sin_b.{k} = _sin_a.{k}")).collect();
                let same = |table: &str| format!("exists (select 1 from {table} _sin_b where _sin_b.{W} = _sin_a.{W}{on}");
                format!(
                    "delete from sin.new _sin_a where {}) and {} and _sin_b.rowid > _sin_a.rowid);",
                    same("sin.other"),
                    same("sin.new")
                )
            }
            _ => String::new(),
        };
        let sorted = if run.again.strategy == "merge" { " order by _sin.w" } else { "" };
        for (mode, after) in [(Mode::Plain, "sin.after"), (Mode::Turned, "sin.other")] {
            // the later SQL reads the tables as they are now, and the model's own table as the last run left it
            let new = self.inner(run.text(mode), Mode::Plain, |n| {
                if n == run.model { (self.table_in(n, then), "_sin.a".into()) } else { (self.table_in(n, mode), "_sin.b".into()) }
            });
            work += &format!(
                "create or replace table sin.new as select _sin.w as {W}, _sin_q.* {} from sin.gaps _sin, lateral ({new}\n) _sin_q;
                 create or replace table {after} as {}{sorted};
                 {}{}\n",
                run.more,
                state("a", then),
                if after == "sin.other" { &once } else { "" },
                put(run, after, "sin.new", true),
            );
        }
        self.engine.ask(&work).map(drop)
    }

    /// The same two runs alone, with the statements that dbt sends. Is the table wrong here as well? It is left in `sin.one`. If the run
    /// stops, the table stays as it was, and there is what DuckDB says.
    fn replay(&mut self, run: &Rerun, gap: Gap, mode: Mode, early: bool) -> Res<Option<Option<String>>> {
        let then = if early { Mode::Early } else { Mode::Plain };
        self.alone(gap.a, then)?;
        let first = format!(
            "create or replace table sin.one as select {}::int as {W}, * exclude ({W}) from {}",
            gap.b,
            self.single_in(self.model, then)
        );
        self.engine.ask(&first)?;
        self.alone(gap.b, mode)?;
        let new = self.inner(run.text(mode), Mode::Plain, |n| {
            (if n == self.model { "sin.one".to_string() } else { self.single_in(n, mode) }, gap.b.to_string())
        });
        let second = self.engine.ask(&format!(
            "create or replace table sin.one_new as select {}::int as {W}, _sin_q.* {} from ({new}\n) _sin_q;\n{}",
            gap.b,
            run.more,
            put(run, "sin.one", "sin.one_new", false)
        ));
        self.alone(gap.b, Mode::Plain)?;
        if let Err(said) = second {
            self.alone(gap.a, then)?;
            self.engine.ask(&first)?;
            self.alone(gap.b, Mode::Plain)?;
            return Ok(Some(Some(said)));
        }
        Ok((!self.differing("sin.one", &self.single(self.model), Some(&run.columns))?.is_empty()).then_some(None))
    }

    /// The columns that decide which rows a later run reads, one for each table of which it does not read all of them. None, if it goes by the
    /// key.
    pub fn find_cursors(&self, model: usize) -> Res<Vec<Cursor>> {
        let (first, last) = self.origin.later.get(&model).map_or((0, 0), |later| (later.start, later.end));
        fn compared(noted: &Noted) -> Option<(&Term, &'static str, &Term)> {
            if let Note::Compared { left, sign, right } = &noted.note { Some((left, *sign, right)) } else { None }
        }
        let before = self.origin.notes[..if first < last { self.origin.whole } else { 0 }].iter().filter_map(compared);
        let known: HashSet<(&[Tree], &str, &[Tree])> = before.map(|(a, sign, b)| (&a.sql[..], sign, &b.sql[..])).collect();
        let new = self.origin.notes[first..last].iter().filter_map(compared);
        let new: Vec<(&Term, &str, &Term)> =
            new.filter(|(a, sign, b)| !known.contains(&(&a.sql[..], *sign, &b.sql[..]))).collect();
        let own = |t: &Term| t.from.iter().any(|c| c.0 == OWN);
        // the table can say when the last run was, as in `max(loaded_at)`, and that is the clock again
        let stamped = |t: &Term| t.from.iter().any(|c| c.0 == OWN && self.origin.stamped(model, c.1));
        let (mut found, mut lost): (Vec<Cursor>, bool) = (vec![], false);
        // it is compared with {{ this }}, with the clock, or with the newest row of its own table, or only so many of the newest are read
        for way in 0..3 {
            for (left, sign, right) in new.iter().copied() {
                for (side, other) in [(left, right), (right, left)] {
                    // `date_diff('day', day, (select max(day) from {{ this }})) <= 3` has both on one side
                    let both = way == 0 && own(side) && other.from.is_empty() && side.from.iter().any(|c| c.0 < FIXED);
                    let meant = match way {
                        0 => (own(other) || both) && !["=", "<>"].contains(&sign),
                        1 => other.ticks(),
                        _ if other.from.is_empty() => side.ranks(),
                        _ => other.gathered() && !side.gathered() && !side.from.is_disjoint(&other.from),
                    };
                    if own(side) && !both || side.ticks() || side.from.is_empty() || !meant {
                        continue;
                    }
                    let (columns, clock) = (self.dated(side), way == 1 || stamped(other) || both && stamped(side));
                    lost |= columns.is_empty() && way < 2;
                    let theirs = side.from.iter().chain(&other.from).filter(|c| c.0 == OWN);
                    let theirs: Vec<Col> = theirs.flat_map(|c| self.origin.copies(model, c.1)).copied().collect();
                    for (table, all) in columns {
                        let Some((column, also)) = all.split_first() else { continue };
                        let with = theirs.iter().find(|c| c.0 == table && !all.contains(&c.1)).map(|c| c.1);
                        match found.iter_mut().find(|c| c.table == table) {
                            Some(known) => known.clock |= clock,
                            None => {
                                let alone = !both && !other.from.is_empty() && other.from.iter().all(|c| c.0 == OWN);
                                let own = other.sql.first().filter(|_| alone).cloned();
                                found.push(Cursor { table, column: *column, clock, also: also.to_vec(), with, own, least: None });
                            }
                        }
                    }
                }
            }
        }
        if lost && found.is_empty() {
            return Err("it is not clear which column decides what a later run reads".into());
        }
        if found.is_empty()
            && !self.origin.notes[first..last].iter().filter_map(compared).any(|(a, _, b)| own(a) || own(b))
            && new.iter().any(|(a, _, b)| a.from.is_empty() != b.from.is_empty())
        {
            return Err(
                "its later SQL does not read {{ this }}: it has a value that dbt looked up when it compiled the model".into()
            );
        }
        Ok(found)
    }

    /// Asks DuckDB what the cursors are compared with as long as the model's own table is empty. Nothing, if that depends on the day.
    fn fall_back(&mut self) {
        let Ok(columns) = self.columns(&self.table(self.model)) else { return };
        let columns = columns.iter().enumerate().map(|(c, (_, kind))| format!("null::{kind} as {}", column_name((OWN, c))));
        let columns = columns.collect::<Vec<_>>().join(", ");
        for i in 0..self.cursors.len() {
            let Some(own) = &self.cursors[i].own else { continue };
            let Some(Some(sql)) = written(self.engine, &[own]).pop().filter(|sql| !sql.as_deref().is_some_and(Clock::named))
            else {
                continue;
            };
            let rows = self.engine.ask(&format!("select ({sql})::varchar as v from (select {columns})"));
            self.cursors[i].least = rows.ok().and_then(|rows| Some(rows.first()?["v"].as_str()?.to_string()));
        }
    }

    /// Does the SQL take a row of this moment for new as long as the model's own table is empty?
    fn counts(&self, table: usize, moment: f64) -> bool {
        let least = self.cursors.iter().find(|c| c.table == table).and_then(|c| c.least.as_deref());
        least.and_then(crate::values::moment).is_none_or(|least| moment > least)
    }

    /// The columns of the input tables that an expression is made of, if they are something that can be earlier or later. For each table the
    /// best one comes first, and then others that can also be its value.
    fn dated(&self, term: &Term) -> Vec<(usize, Vec<usize>)> {
        let rank = |c: &&(usize, usize)| {
            let column = self.space.tables.get(c.0).map(|t| &t.columns[c.1])?;
            let ordered = column.pool.iter().flatten().all(|v| moment(v).is_some());
            Some(match class(&column.kind) {
                Class::Float | Class::Bool => return None,
                Class::Date | Class::Time => 0,
                _ if ordered => 1,
                _ => return None,
            })
        };
        let first = |columns: &BTreeSet<(usize, usize)>| {
            let mut best: BTreeMap<usize, Vec<(i32, usize)>> = BTreeMap::new();
            for (t, c, rank) in columns.iter().filter_map(|c| Some((c.0, c.1, rank(&c)?))) {
                best.entry(t).or_default().push((rank, c));
            }
            let alike = |mut all: Vec<(i32, usize)>| {
                all.sort_unstable();
                all.iter().filter(|one| one.0 == all[0].0).map(|one| one.1).collect::<Vec<_>>()
            };
            best.into_iter().map(|(t, all)| (t, alike(all))).collect::<Vec<_>>()
        };
        let copied = first(&term.copy);
        if copied.is_empty() {
            first(&term.from).into_iter().take(1).map(|(t, all)| (t, all[..1].to_vec())).collect()
        } else {
            copied
        }
    }

    /// The table that the rows of the model come from, if a later run reads all tables as a whole: that of the key.
    pub fn main(&self) -> usize {
        let again = self.project.nodes[self.model].again.as_ref().and_then(|a| a.as_ref().ok());
        let from = |key: &String| self.origin.column(self.model, &key.to_ascii_lowercase())?.from.first().map(|c| c.0);
        again.into_iter().flat_map(Again::rows).find_map(from).filter(|t| *t < self.space.tables.len()).unwrap_or(0)
    }

    /// The moment that a row is from, or the first and the last one of its day.
    fn time(&self, table: usize, column: usize, row: u32) -> Option<(f64, f64)> {
        let at = self.space.tables[table].moment(row, column)?;
        let day = class(&self.space.tables[table].columns[column].kind) == Class::Date;
        Some((at, if day { at + 86_399.0 } else { at }))
    }

    /// Does the column say something that the clock says as well?
    fn timed(&self, table: usize, column: usize) -> bool {
        let column = &self.space.tables[table].columns[column];
        matches!(class(&column.kind), Class::Date | Class::Time)
    }

    /// Can all of these rows have been there at this moment? What has a date is from that time.
    fn known(&self, state: &State, moment: f64) -> bool {
        state.iter().all(|(t, row)| {
            let t = *t as usize;
            let mark = self.space.tables[t].mark.filter(|mark| self.timed(t, *mark));
            mark.and_then(|mark| self.time(t, mark, *row)).is_none_or(|time| time.0 <= moment)
        })
    }

    /// What a step is for the next run, and how late a row is. Nothing for what cannot happen between two runs: a snapshot only ever gets
    /// new versions, and nothing is from tomorrow.
    fn event(&self, past: &Past, step: Step) -> Option<(What, f64)> {
        let (t, row) = match step {
            Step::Start | Step::Crowd { .. } | Step::Together | Step::Alike { .. } => return None,
            Step::Gone { row } | Step::Arrive { row, .. } | Step::Follow { row, .. } | Step::Change { to: row, .. } => {
                (row.0 as usize, row.1)
            }
        };
        let table = &self.space.tables[t];
        let what = |event: Event| Some((What { event, table: t as u8 }, 0.0));
        let empty = Space::rows(&past.state, t).next().is_none();
        let (days, [last, now]) = (past.days, self.noons());
        let late = |time: (f64, f64), newest: Option<f64>, timed: bool| {
            if days && timed { last - time.1 } else { newest.map_or(-1.0, |newest| newest - time.0) }
        };
        if let Some([from, to]) = table.times() {
            let newest = Space::rows(&past.state, t)
                .flat_map(|row| [from, to].map(|c| self.time(t, c, row)))
                .flatten()
                .map(|time| time.0)
                .max_by(f64::total_cmp);
            // what a snapshot does, it does later than all that is there
            let new = |column: usize| {
                self.time(t, column, row).is_some_and(|time| {
                    late(time, newest, true) < 0.0 && !(days && time.0 > now) && newest.is_none_or(|n| time.0 > n)
                })
            };
            let open = table.open(row, to);
            let marked = table.mark.filter(|mark| *mark != from && *mark != to);
            let marked =
                marked.is_none_or(|mark| self.time(t, mark, row).is_some_and(|time| past.newest[t].is_none_or(|n| time.0 > n)));
            return match step {
                Step::Arrive { .. } if empty => what(Event::First),
                Step::Arrive { .. } if open && marked && new(from) => what(Event::Newer),
                Step::Follow { .. } if open && marked && new(from) => what(Event::Version),
                // it starts when the source says, and the version of another thing may have started later
                Step::Arrive { .. } | Step::Follow { .. } if open && self.space.dated(t) => {
                    let time = self.time(t, from, row).filter(|time| !days || time.0 <= now)?;
                    match late(time, newest, true) {
                        _ if newest == Some(time.0) => what(Event::Same),
                        delay if delay > 0.0 => Some((What { event: Event::Late, table: t as u8 }, delay)),
                        _ => None,
                    }
                }
                Step::Change { from: old, .. } if !open && new(to) => {
                    let (a, b) = (&table.rows[old.1 as usize], &table.rows[row as usize]);
                    let same = (0..a.len()).all(|c| (c == to) != (a[c] == b[c]));
                    if same { what(Event::Ended) } else { None }
                }
                _ => None,
            };
        }
        match (step, table.mark) {
            (Step::Gone { .. }, _) => what(Event::Gone),
            // another row took its place
            (Step::Change { from, to }, _) if self.identity(from, to) => what(Event::Gone),
            (_, None) => {
                let main = self.cursors.is_empty() && t == self.main();
                what(match step {
                    Step::Change { .. } => {
                        if main {
                            Event::Changed
                        } else {
                            Event::Beside
                        }
                    }
                    _ if !main => Event::Behind,
                    _ if empty => Event::First,
                    _ => Event::Newer,
                })
            }
            (_, Some(mark)) => {
                let Some(time) = self.time(t, mark, row) else { return what(Event::Undated) };
                let (timed, newest) = (self.timed(t, mark), past.newest[t]);
                if days && timed && time.0 > now {
                    return None;
                }
                let cursor = self.cursors.iter().find(|c| c.table == t);
                // of two dates, the later one or the first one may count, so the row is only newer for certain if it is in both
                let (mut delay, mut newer) = (late(time, newest, timed), newest.is_none_or(|n| time.0 > n));
                for also in cursor.into_iter().flat_map(|c| &c.also) {
                    let Some(time) = self.time(t, *also, row) else { continue };
                    let all = Space::rows(&past.state, t).filter_map(|row| self.time(t, *also, row)).map(|time| time.0);
                    let newest = all.max_by(f64::total_cmp);
                    delay = delay.max(late(time, newest, timed));
                    newer &= newest.is_none_or(|n| time.0 > n);
                }
                match step {
                    Step::Change { .. } if delay <= 0.0 && newer => what(Event::Changed),
                    Step::Change { .. } => what(Event::Silent),
                    _ if empty && !cursor.is_some_and(|c| c.clock) => {
                        if self.counts(t, time.0) {
                            what(Event::First)
                        } else {
                            None
                        }
                    }
                    _ if delay > 0.0 => Some((What { event: Event::Late, table: t as u8 }, delay)),
                    _ if newer => what(Event::Newer),
                    _ => what(Event::Same),
                }
            }
        }
    }

    /// Did the key of a row change? If nobody says what the key of a table is, the model does that takes its rows as they are.
    fn identity(&self, from: Place, to: Place) -> bool {
        let table = &self.space.tables[from.0 as usize];
        let differs = |c: &usize| table.rows[from.1 as usize][*c] != table.rows[to.1 as usize][*c];
        let keys: Vec<&Vec<usize>> =
            table.rules.iter().filter_map(|r| if let Rule::Unique(key, _) = r { Some(key) } else { None }).collect();
        // whoever still has one of its keys is the same
        if keys.is_empty() {
            self.taken[from.0 as usize].iter().any(differs)
        } else {
            keys.iter().all(|key| key.iter().any(differs))
        }
    }

    /// The columns of each table that the model copies into its own key, if it does not add up the rows that agree in them.
    pub fn take(&mut self, again: &Again) {
        let terms = key_of(&self.origin, self.model, again);
        let copied: Vec<(usize, usize)> = terms.iter().flatten().flat_map(|term| term.copy.iter().copied()).collect();
        let grouped = |c: &(usize, usize)| {
            self.origin.active().any(
                |n| matches!(&n.note, Note::Keys(terms, many) if many.contains(&c.0) && terms.iter().any(|t| t.from.contains(c))),
            )
        };
        let whole = terms.iter().all(|term| term.is_some_and(|term| !term.copy.is_empty())) && !copied.iter().any(grouped);
        let one = copied.iter().all(|c| c.0 == copied[0].0);
        self.key = terms.into_iter().flatten().filter(|_| whole && one).cloned().collect();
        self.taken = (0..self.space.tables.len())
            .map(|t| copied.iter().filter(|c| c.0 == t && !grouped(c)).map(|c| c.1).collect())
            .collect();
    }
}

/// What the columns are made of by which a later run finds its rows again.
pub fn key_of<'a>(origin: &'a Origin, model: usize, again: &Again) -> Vec<Option<&'a Term>> {
    let keys = again.rows().iter().flat_map(|key| key.split(',')).map(|key| key.trim().trim_matches('"').to_ascii_lowercase());
    keys.map(|key| origin.column(model, &key)).collect()
}

/// The same steps in a state that may not have all the rows.
fn changed(state: &State, way: &[(State, Step)]) -> State {
    let mut rows = state.clone();
    for (_, step) in way {
        match step {
            Step::Change { from, to } => rows.iter_mut().find(|row| *row == from).into_iter().for_each(|row| *row = *to),
            Step::Arrive { row, .. } => rows.push(*row),
            Step::Gone { row } => rows.iter().position(|one| one == row).into_iter().for_each(|i| {
                rows.remove(i);
            }),
            _ => {}
        }
    }
    rows.sort_unstable();
    rows
}

/// What dbt does with the new rows. With `worlds`, each world has its own.
fn put(run: &Rerun, table: &str, new: &str, worlds: bool) -> String {
    let again = run.again;
    let world = |a: &str, b: &str| if worlds { format!(" and {a}.{W} = {b}.{W}") } else { String::new() };
    let mut insert = format!("insert into {table} ({W}, {all}) select {W}, {all} from {new};", all = run.all);
    // when ClickHouse merges the parts of the table, only the last one of these rows stays, and one that came later goes before others
    if let Some([by, order]) = &again.last {
        let [by, order] = [by, order].map(|list| if list.is_empty() { String::new() } else { format!("{list}, ") });
        insert += &format!(
            " create or replace table {table} as select * from {table} qualify row_number() over (partition by {by}{W} order by {order}rowid desc) = 1;"
        );
    }
    // `not in` is not true of NULL, so the default strategy of dbt-clickhouse does not take over an old row without a key
    if let ("legacy", [key]) = (again.strategy.as_str(), again.key.as_slice()) {
        insert = format!("delete from {table} where ({key}) is null; {insert}");
    }
    match (again.strategy.as_str(), again.key.as_slice()) {
        ("append", _) | ("delete+insert", []) => insert,
        ("merge", key) => {
            let on: Vec<String> = key.iter().map(|k| format!("(DBT_INTERNAL_SOURCE.{k} = DBT_INTERNAL_DEST.{k})")).collect();
            // to update texts here and there in a long table takes DuckDB a hundred times as long as to do it from the first row to the last
            let new = if worlds { format!("(from {new} order by {W}, rowid)") } else { new.to_string() };
            format!(
                "merge into {table} as DBT_INTERNAL_DEST using {new} as DBT_INTERNAL_SOURCE on {}{} when matched then update by name when not matched then insert by name;",
                if on.is_empty() { "false".to_string() } else { on.join(" and ") },
                world("DBT_INTERNAL_SOURCE", "DBT_INTERNAL_DEST")
            )
        }
        (_, key) if again.list => {
            let on: Vec<String> = key.iter().map(|k| format!("DBT_INTERNAL_SOURCE.{k} = DBT_INCREMENTAL_TARGET.{k}")).collect();
            let world = world("DBT_INTERNAL_SOURCE", "DBT_INCREMENTAL_TARGET");
            format!(
                "delete from {table} as DBT_INCREMENTAL_TARGET where exists (select 1 from {new} as DBT_INTERNAL_SOURCE where {}{world}); {insert}",
                on.join(" and ")
            )
        }
        (_, key) => {
            let world = world("_sin_new", "_sin_old");
            format!(
                "delete from {table} as _sin_old where ({key}) in (select ({key}) from {new} as _sin_new where true{world}); {insert}",
                key = key[0]
            )
        }
    }
}
