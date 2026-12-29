//! Why is a claim not true everywhere? A failure that happens only where some rule about the data is broken would be gone if somebody
//! promised that rule. But the reason may be something else that only came along with it. So the data is mended until the promise is kept,
//! nothing else is touched, and what goes wrong then still needs another reason.
use crate::check::{About, Claim, Verdict};
use crate::engine::Res;
use crate::lab::Lab;
use crate::needs::{Broken, Guess, Need, has};
use crate::project::Promise;
use crate::space::{Luck, Move, Pair, Place, Row, Rule, Space, State, Step, Table, compares, with, without};
use crate::sql::Sql;
use crate::values::{further, moment};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

/// A claim, the states in which it is not true, and what would have prevented all of them.
struct Doubt {
    about: About,
    bad: Vec<(u32, Broken)>, // the clearest first
    few: usize,              // so many of them have few rows
    good: Vec<Broken>,
    never: Vec<Guess>,                    // promises that only this claim asks for
    needs: Result<Vec<Need>, Vec<usize>>, // or the failures in which every promise is kept that somebody could make
    tried: bool,                          // these promises have stood their trial
    vain: bool,                           // or no data were found that keep all of them
}

impl Lab<'_> {
    /// Judges claims. The time is for the trials that a promise has to stand.
    pub fn judge(&mut self, all: Vec<About>, time: Duration) -> Res<Vec<(About, Res<Claim>)>> {
        let mut doubts: Vec<(About, Res<Doubt>)> = all.into_iter().map(|about| (about.clone(), self.doubt(about))).collect();
        let (usual, until, mut luck) = (self.guesses.len(), self.engine.worked() + time, Luck(7));
        for _ in 0..6 {
            let (from, mut tries) = (self.space.states.len(), vec![]);
            let open = doubts.iter_mut().filter_map(|d| d.1.as_mut().ok()).filter(|d| !d.tried && d.needs.is_ok());
            for doubt in open {
                if self.engine.worked() > until {
                    break;
                }
                self.guesses.append(&mut doubt.never);
                tries.extend(self.mend(doubt, &mut luck));
                doubt.never = self.guesses.split_off(usual);
                doubt.tried = true;
            }
            if self.space.states.len() == from {
                break;
            }
            self.more(from)?;
            // whoever cannot keep a promise with any other value was not asked for values
            let kept = |g: usize| tries.iter().any(|(of, world)| *of == g && !has(&self.broken(*world), g));
            let vain: Vec<usize> = (0..usual).filter(|g| tries.iter().any(|t| t.0 == *g) && !kept(*g)).collect();
            vain.iter().for_each(|g| self.guesses[*g].trust = 0.0);
            // what was found for one claim can say something about the others as well
            for doubt in doubts.iter_mut().filter_map(|d| d.1.as_mut().ok()) {
                let Ok(needs) = &doubt.needs else { continue };
                self.since = from;
                let still = self.wrong(&doubt.about);
                self.since = 0;
                self.guesses.append(&mut doubt.never);
                let chosen = self.chosen(needs);
                let still: Vec<(u32, Broken)> = still?.into_iter().map(|w| (w, self.broken(w))).collect();
                if chosen.iter().any(|g| vain.contains(g)) || still.iter().any(|b| !chosen.iter().any(|g| has(&b.1, *g))) {
                    doubt.bad.extend(still);
                    self.weigh(doubt);
                }
                doubt.never = self.guesses.split_off(usual);
            }
        }
        let mut claims = vec![];
        for (about, doubt) in doubts {
            let claim = doubt.and_then(|mut doubt| {
                self.guesses.append(&mut doubt.never);
                let about = doubt.about.clone();
                let verdict = self.reason(doubt);
                self.guesses.truncate(usual);
                let verdict = verdict?;
                let about = match &verdict {
                    Verdict::Needs(_, story) | Verdict::Broken(story) => self.shown(&about, story.world),
                    _ => about,
                };
                Ok(Claim { about, verdict, old: false })
            });
            claims.push((about, claim));
        }
        Ok(claims)
    }

    fn doubt(&mut self, mut about: About) -> Res<Doubt> {
        let model = self.table(self.model);
        let mut mute = HashSet::new();
        let bad = match &about {
            About::Test(t) => {
                let asked = self.outcome(*t, &[])?;
                if !asked.halts.is_empty() {
                    self.halted.push((*t, asked.halts.len(), asked.said));
                    mute = asked.halts;
                }
                asked.fails
            }
            About::Once(..) => {
                let (sums, worlds) = self.repeated(self.model, &model)?;
                about = About::Once(Box::new(sums));
                worlds
            }
            About::Equal(other) => {
                let (mut differ, mut unknown) = self.unequal(*other, None)?;
                let (until, mut first) = (self.engine.worked() + self.second * 2, 0);
                while differ.is_empty() && self.engine.worked() < until {
                    let from = self.space.states.len();
                    if !self.follow(*other, first).unwrap_or(false) {
                        break;
                    }
                    self.since = from;
                    let found = self.unequal(*other, None);
                    self.since = 0;
                    let (apart, more) = found?;
                    (differ, first) = (apart, from);
                    unknown.extend(more);
                }
                if differ.is_empty() && !unknown.is_empty() {
                    let n = unknown.len();
                    return Err(format!(
                        "in {n} database{} the order of the rows decides, and there are too many orders to try them all",
                        if n == 1 { "" } else { "s" }
                    ));
                }
                mute = unknown.into_iter().collect();
                differ
            }
            _ => self.wrong(&about)?,
        };
        // dbt itself says so when a test always fails
        let limit = matches!(&about, About::Test(t) if self.project.tests[*t].promise.is_none()) && !self.inputs.is_empty();
        let few = |w: &u32| !self.space.crowded(*w) && !mute.contains(w);
        if limit && bad.len() > 1 && bad.iter().filter(|w| few(w)).count() == self.fine().filter(few).count() {
            return Err("it fails in every small database, so it says something about larger ones".into());
        }
        self.guess();
        let usual = self.guesses.len();
        let failing: HashSet<u32> = bad.iter().copied().collect();
        let good: Vec<u32> = self.fine().filter(|w| !failing.contains(w) && !mute.contains(w)).collect();
        let good: Vec<u32> = good.iter().copied().step_by(good.len().div_ceil(3000).max(1)).collect();
        if !bad.is_empty() {
            self.never(&bad, &good);
        }
        let mut doubt = Doubt {
            about,
            bad: bad.into_iter().map(|w| (w, self.broken(w))).collect(),
            few: 0,
            good: good.into_iter().map(|w| self.broken(w)).collect(),
            never: vec![],
            needs: Ok(vec![]),
            tried: false,
            vain: false,
        };
        self.weigh(&mut doubt);
        doubt.never = self.guesses.split_off(usual);
        Ok(doubt)
    }

    /// Which promises would have prevented the failures?
    fn weigh(&self, doubt: &mut Doubt) {
        // the clearest example is near and breaks as little as possible, and shows all sums that the claim is about
        let once = matches!(doubt.about, About::Once(_));
        doubt.bad.sort_by_cached_key(|(w, broken)| {
            let (many, depth) = (self.space.crowded(*w), self.space.depth[*w as usize]);
            let sums = self.twice.get(w).filter(|_| once).map_or(0, Vec::len);
            let size = self.space.states[*w as usize].len();
            (many, Reverse(sums), depth, broken.iter().map(|b| b.count_ones()).sum::<u32>(), size, *w)
        });
        // many rows break nearly every promise, so what is to blame is asked where there are a few
        doubt.few = doubt.bad.iter().filter(|b| !self.space.crowded(b.0)).count();
        (doubt.tried, doubt.vain) = (false, false);
        let bad: Vec<Broken> = doubt.bad[..doubt.few].iter().map(|b| b.1).collect();
        let order = matches!(doubt.about, About::Order);
        doubt.needs = self.cover(&bad, &doubt.good, &|guess| !order || self.settles(guess));
        if let (About::Test(t), Ok(needs)) = (&doubt.about, &mut doubt.needs) {
            self.closer(*t, needs, &bad, &doubt.good);
        }
    }

    /// If another promise would do as well, and it asks of a table what the test asks of the model, that is the one to name.
    fn closer(&self, test: usize, needs: &mut [Need], bad: &[Broken], good: &[Broken]) {
        let Some(asked) = &self.project.tests[test].promise else { return };
        for i in 0..needs.len() {
            if self.passes(self.model, asked, &needs[i]) {
                continue;
            }
            let others = self.chosen(&[&needs[..i], &needs[i + 1..]].concat());
            let left: Vec<&Broken> = bad.iter().filter(|b| !others.iter().any(|g| has(b, *g))).collect();
            let enough = |g: &usize| self.guesses[*g].trust > 0.0 && left.iter().all(|b| has(b, *g));
            let worth = self.worth(&self.chosen(needs), bad, good);
            let sane = |g: &usize| {
                let all = [&others[..], &[*g]].concat();
                self.worth(&all, bad, good) >= worth && !self.absurd(&all)
            };
            let all = (0..self.guesses.len()).filter(enough).filter(sane);
            let named = all.map(|g| self.named(self.guesses[g].table, &self.guesses[g].rule));
            if let Some(same) = named.into_iter().find(|need| self.passes(self.model, asked, need)) {
                needs[i] = same;
            }
        }
    }

    /// Adds states in which these promises are kept, each made from one in which the claim is not true. Only the engine can say whether a
    /// promise about an expression is kept there, so the states that were made for it are returned.
    fn mend(&mut self, doubt: &mut Doubt, luck: &mut Luck) -> Vec<(usize, u32)> {
        let chosen = doubt.needs.as_ref().map_or(vec![], |needs| self.chosen(needs));
        let mut tries = vec![];
        for first in &chosen {
            let hits: Vec<u32> = doubt.bad[..doubt.few].iter().filter(|b| has(&b.1, *first)).map(|b| b.0).collect();
            // the clearest ones, and some by lot
            let lots = if hits.len() > 2 { 5 } else { 0 };
            let some: BTreeSet<u32> =
                hits.iter().copied().take(2).chain((0..lots).map(|_| hits[luck.pick(hits.len())])).collect();
            let mut stood = false;
            for world in some {
                let mut ends = vec![world];
                for g in [first].into_iter().chain(chosen.iter().filter(|g| *g != first)) {
                    let (kept, broken): (Vec<u32>, Vec<u32>) = ends.into_iter().partition(|w| !has(&self.broken(*w), *g));
                    ends = kept;
                    for world in broken {
                        let state = self.space.states[world as usize].clone();
                        let mut ways = self.ways(&state, *g);
                        // what keeps one promise had better not break another one
                        let whole = |lab: &Self, way: &Vec<(State, Step)>| lab.flaws(&way[way.len() - 1].0, &chosen) == 0;
                        if !ways.iter().any(|way| whole(self, way)) {
                            let more = self.all_ways(&state, *g);
                            ways.extend(more.into_iter().filter(|way| whole(self, way)).take(2));
                        }
                        for way in ways {
                            let mut last = world;
                            for (state, step) in way {
                                last = self.space.add(state, last, step, self.space.further(last));
                            }
                            ends.push(last);
                        }
                    }
                    if g == first && self.guesses[*g].worlds.is_some() {
                        tries.extend(ends.iter().map(|world| (*g, *world)));
                    }
                    ends.sort_by_key(|world| self.flaws(&self.space.states[*world as usize], &chosen));
                    ends.truncate(3);
                }
                stood |= ends.first().is_some_and(|world| self.flaws(&self.space.states[*world as usize], &chosen) == 0);
            }
            doubt.vain |= !stood;
        }
        tries
    }

    /// How many of these promises a state breaks, as far as nobody has to ask the engine.
    fn flaws(&self, state: &State, all: &[usize]) -> usize {
        let told = all.iter().map(|g| &self.guesses[*g]).filter(|guess| guess.worlds.is_none());
        told.filter(|guess| self.space.breaks(state, guess.table, &guess.rule)).count()
    }

    /// How a state can be changed so that it keeps a promise, step by step.
    pub fn ways(&mut self, state: &State, guess: usize) -> Vec<Vec<(State, Step)>> {
        let (table, rule) = (self.guesses[guess].table, self.guesses[guess].rule.clone());
        let named = |table: usize, all: &[usize]| {
            let places = all.iter().flat_map(|i| self.columns_in(&self.conditions[*i]));
            places.filter(|c| c.0 == table).map(|c| c.1).collect::<BTreeSet<usize>>().into_iter().collect::<Vec<usize>>()
        };
        let columns = |all: &[usize]| named(table, all);
        match &rule {
            Rule::Distinct(what) | Rule::Apart { what, .. } => {
                let columns = columns(what);
                let rows: Vec<u32> = Space::rows(state, table).collect();
                let mut ways: Vec<_> = columns.iter().filter_map(|c| self.space.spread(state, table, *c)).collect();
                let places = rows.iter().rev().take(3).flat_map(|row| columns.iter().map(move |c| (*row, *c)));
                ways.extend(places.filter_map(|(row, c)| Some(vec![self.space.renewed(state, (table as u8, row), c)?])));
                ways
            }
            Rule::Listed { what, .. } | Rule::Gives { what, .. } | Rule::Short(what) => {
                let columns = columns(&[*what]);
                self.space.usual(state, table, &columns).into_iter().collect()
            }
            Rule::Joined { on, other, once } => {
                let (here, there) = (columns(on), named(*other, on));
                let mut ways: Vec<_> = self.space.usual(state, table, &here).into_iter().collect();
                if self.space.tables.get(*other).is_some() {
                    ways.extend(self.space.usual(state, *other, &there));
                    // or one of the two that were found gets another value
                    let rows =
                        Space::rows(state, *other).filter(|_| once.is_some()).collect::<Vec<u32>>().into_iter().rev().take(3);
                    for (row, c) in rows.flat_map(|row| there.iter().map(move |c| (row, *c))) {
                        ways.extend(self.space.others(state, (*other as u8, row), c).into_iter().map(|one| vec![one]));
                    }
                }
                ways
            }
            rule => self.space.mended(state, table, rule),
        }
    }

    /// The same, and the last step of each way with every other value that keeps the promise.
    pub fn all_ways(&mut self, state: &State, guess: usize) -> Vec<Vec<(State, Step)>> {
        let (table, rule) = (self.guesses[guess].table, self.guesses[guess].rule.clone());
        let mut all = self.ways(state, guess);
        let columns = match rule {
            Rule::Compared(column, _, Ok(other)) => vec![column, other],
            Rule::NotNull(column) | Rule::Known(column, _) | Rule::Never(column, _) | Rule::Compared(column, ..) => vec![column],
            Rule::Unique(ref key, _) => key.clone(),
            Rule::Fixed(ref by, column) => [by.as_slice(), &[column]].concat(),
            _ => vec![],
        };
        for way in all.clone() {
            let [first @ .., (_, Step::Change { from, .. })] = way.as_slice() else { continue };
            for column in &columns {
                let others = self.space.others(first.last().map_or(state, |one| &one.0), *from, *column);
                let kept = others.into_iter().filter(|one| !self.space.breaks(&one.0, table, &rule));
                all.extend(kept.map(|one| [first, &[one]].concat()));
            }
        }
        all
    }

    /// If a claim is not true although every promise is kept that somebody could make, the model is wrong.
    fn reason(&mut self, doubt: Doubt) -> Res<Verdict> {
        let Doubt { about, bad, few, good, mut needs, tried, vain, .. } = doubt;
        let (about, tried) = (&about, tried && !vain);
        if bad.is_empty() {
            return Ok(Verdict::Holds);
        }
        if let Ok(found) = &needs {
            let chosen = self.chosen(found);
            let left: Vec<usize> = (few..bad.len()).filter(|i| !chosen.iter().any(|g| has(&bad[*i].1, *g))).collect();
            if !left.is_empty() {
                needs = Err(left);
            }
        }
        let bad: Vec<u32> = bad.into_iter().map(|b| b.0).collect();
        if let About::Test(t) = about {
            let watches = match (&self.project.tests[*t].promise, &needs) {
                (Some(asked), Ok(needs)) => {
                    let mut all = true;
                    for need in needs {
                        let same = self.passes(self.model, asked, need) && self.watched(need, &good);
                        all = all && (same || self.cleaned(asked, need, about)?);
                    }
                    all
                }
                // a test in SQL of its own asks for a limit if nothing else that breaks the limit makes it fail
                (None, Ok(needs)) if needs.len() == 1 && matches!(needs[0].1, Promise::Compared { .. }) => {
                    let guess = self.guesses.iter().position(|g| self.named(g.table, &g.rule) == needs[0]).unwrap();
                    !good.iter().any(|b| has(b, guess))
                }
                _ => false,
            };
            if watches {
                return Ok(Verdict::Watches(needs.unwrap_or_default()));
            }
            // A table that the model reads may fail the same test. What looks at one row at a time then asks nothing of the model. A model before
            // this one is no excuse if it is computed as well: it may be the one that is wrong.
            if let Some(node) = self.blamed(*t, &bad)?.filter(|node| self.inputs.contains(node)) {
                let need = vec![(node, Promise::Passes)];
                if Sql::new(&self.project.tests[*t].sql).row_by_row() {
                    return Ok(Verdict::Watches(need));
                } else if needs.is_err() {
                    let story = self.story(&bad, about, &need)?;
                    return Ok(Verdict::Needs(need, story));
                }
            }
        }
        // nobody knows what is meant where no known promise is asked for, and a long list is no answer
        let vague = !matches!(about, About::Test(t) if self.project.tests[*t].promise.is_some());
        match needs {
            Ok(needs) if vague && (needs.len() > 3 || !tried) => Ok(Verdict::Broken(self.story(&bad, about, &[])?)),
            // it may be the data, but no promise has stood its trial
            Ok(_) if !tried => Ok(Verdict::Needs(vec![], self.story(&bad, about, &[])?)),
            Ok(needs) => {
                let story = self.story(&bad, about, &needs)?;
                Ok(Verdict::Needs(needs, story))
            }
            Err(left) => Ok(Verdict::Broken(self.story(&left.iter().map(|i| bad[*i]).collect::<Vec<_>>(), about, &[])?)),
        }
    }
}

impl Space {
    /// Ways to make a table keep a promise by changing values, one for each column that the promise is about.
    fn mended(&mut self, state: &State, table: usize, rule: &Rule) -> Vec<Vec<(State, Step)>> {
        // of a table that never has two rows, all but the first are gone
        if matches!(rule, Rule::Unique(key, _) if key.is_empty()) {
            let (mut now, mut steps) = (state.clone(), vec![]);
            for row in Space::rows(state, table).skip(1).map(|row| (table as u8, row)) {
                now = without(&now, row);
                steps.push((now.clone(), Step::Gone { row }));
            }
            return if steps.iter().all(|step| self.kept(&step.0)) { vec![steps] } else { vec![] };
        }
        let columns = match rule {
            Rule::Compared(c, _, Ok(other)) => vec![*c, *other],
            Rule::NotNull(c) | Rule::Known(c, _) | Rule::Never(c, _) | Rule::Compared(c, ..) => vec![*c],
            Rule::Related(pairs, _) => vec![pairs[0].here],
            Rule::Unique(key, _) => key.clone(),
            Rule::Fixed(by, c) => [&[*c], by.as_slice()].concat(),
            Rule::Filled => return self.make(state, Move::First(table as u8)).into_iter().map(|one| vec![one]).collect(),
            _ => vec![],
        };
        let mut ways = vec![];
        for column in columns {
            let (mut steps, mut now): (Vec<(State, Step)>, State) = (vec![], state.clone());
            while self.breaks(&now, table, rule) && steps.len() < 4 {
                let Some((row, new)) = self.remedy(&now, table, rule, column) else { break };
                let Some(some) = self.received(&now, (table as u8, row), new) else { break };
                now = some[some.len() - 1].0.clone();
                steps.extend(some);
            }
            if !steps.is_empty() && !self.breaks(&now, table, rule) {
                ways.push(steps);
            }
        }
        if let Rule::Related(pairs, other) = rule {
            ways.extend([false, true].into_iter().filter_map(|both| self.found(state, table, rule, pairs, *other, both)));
        }
        ways
    }

    /// Or the rows arrive that others look for, `both` with a value that neither table had.
    fn found(
        &mut self,
        state: &State,
        table: usize,
        rule: &Rule,
        pairs: &[Pair],
        other: usize,
        both: bool,
    ) -> Option<Vec<(State, Step)>> {
        let (mut steps, mut now): (Vec<(State, Step)>, State) = (vec![], state.clone());
        while self.breaks(&now, table, rule) {
            let like = Space::rows(&now, other).next().filter(|_| steps.len() < 4)?;
            let partners: Vec<Place> = now.iter().filter(|p| p.0 as usize != table).copied().collect();
            let lonely = |row: &u32| self.breaks(&with(&partners, (table as u8, *row)), table, rule);
            let mut row = Space::rows(&now, table).find(lonely)?;
            if both {
                let mut new = self.tables[table].rows[row as usize].clone();
                for p in pairs {
                    new[p.here] = self.novel(&now, table, p.here)?;
                }
                steps.push(self.exchange(&now, (table as u8, row), new)?);
                let (state, Step::Change { to, .. }) = steps.last().unwrap() else { unreachable!() };
                (now, row) = (state.clone(), to.1);
            }
            let partner = self.partner(&now, (table, row), pairs, (other, like))?;
            now = with(&now, partner);
            if !self.kept(&now) {
                return None;
            }
            steps.push((now.clone(), Step::Arrive { row: partner, like: Some((other as u8, like)) }));
        }
        Some(steps)
    }

    /// The row that this one looks for in another table, like one that is there.
    fn partner(&mut self, state: &State, (table, row): (usize, u32), pairs: &[Pair], like: (usize, u32)) -> Option<Place> {
        let other = like.0;
        let mut new = self.tables[other].rows[like.1 as usize].clone();
        self.keys(other).into_iter().for_each(|c| new[c] = self.novel(state, other, c).unwrap_or(new[c]));
        for p in pairs {
            let here = self.tables[table].text(row, p.here)?;
            let wanted = p.by.map_or(Some(here), |l| self.links[l].get(here).map(String::as_str))?;
            new[p.there] = self.tables[other].columns[p.there].pool.iter().position(|v| v.as_deref() == Some(wanted))? as u8;
        }
        Some((other as u8, self.tables[other].row(new)))
    }

    /// A row becomes another one. If that one looks for a partner that has to be there, the partner arrives first.
    fn received(&mut self, state: &State, from: Place, new: Row) -> Option<Vec<(State, Step)>> {
        if let Some(step) = self.exchange(state, from, new.clone()) {
            return Some(vec![step]);
        }
        let table = from.0 as usize;
        let row = self.tables[table].row(new.clone());
        let changed = with(&without(state, from), (from.0, row));
        let rules: Vec<Rule> =
            self.tables[table].rules.iter().filter(|rule| self.breaks(&changed, table, rule)).cloned().collect();
        let (mut now, mut steps) = (state.clone(), vec![]);
        for rule in rules {
            let Rule::Related(pairs, other) = rule else { return None };
            let like = Space::rows(&now, other).next()?;
            let partner = self.partner(&now, (table, row), &pairs, (other, like))?;
            now = with(&now, partner);
            steps.push((now.clone(), Step::Arrive { row: partner, like: Some((other as u8, like)) }));
        }
        let kept = steps.iter().all(|step| self.kept(&step.0));
        steps.push(self.exchange(&now, from, new).filter(|_| kept)?);
        Some(steps)
    }

    /// A row that breaks a promise, alone or with another one, and what it could be instead.
    fn remedy(&mut self, state: &State, table: usize, rule: &Rule, column: usize) -> Option<(u32, Row)> {
        let (own, others): (Vec<Place>, Vec<Place>) = state.iter().partition(|p| p.0 as usize == table);
        let breaks = |rows: &[Place]| {
            let mut some = [rows, others.as_slice()].concat();
            some.sort_unstable();
            self.breaks(&some, table, rule)
        };
        let with = |t: &Table, row: u32, value: u8| {
            let mut new = t.rows[row as usize].clone();
            new[column] = value;
            (row, new)
        };
        if matches!(rule, Rule::Unique(..) | Rule::Fixed(..)) {
            let pairs = (0..own.len()).flat_map(|i| (0..i).map(move |j| (j, i)));
            let (one, other) = pairs.map(|(j, i)| (own[j], own[i])).find(|(a, b)| breaks(&[*a, *b]))?;
            let same = matches!(rule, Rule::Fixed(_, c) if *c == column);
            let value = if same { self.tables[table].rows[one.1 as usize][column] } else { self.novel(state, table, column)? };
            return Some(with(&self.tables[table], other.1, value));
        }
        let t = &self.tables[table];
        let row = own.iter().find(|p| breaks(&[**p]))?.1;
        let values = (0..t.columns[column].usual() as u8).filter(|v| !t.columns[column].barred.contains(v));
        if let Rule::Related(pairs, other) = rule {
            // the same as in the first row of the other table
            let partner = Space::rows(state, *other).next()?;
            let mut new = t.rows[row as usize].clone();
            for p in pairs {
                let wanted = self.tables[*other].text(partner, p.there)?;
                let gives = |v: &String| p.by.map_or(Some(v), |l| self.links[l].get(v)).is_some_and(|v| v == wanted);
                new[p.here] = t.columns[p.here].pool.iter().position(|v| v.as_ref().is_some_and(gives))? as u8;
            }
            return Some((row, new));
        }
        let fits = |v: &u8| {
            let text = t.columns[column].pool[*v as usize].as_deref();
            match rule {
                Rule::NotNull(_) => text.is_some(),
                Rule::Known(_, known) => text.is_some_and(|v| known.iter().any(|k| k == v)),
                Rule::Never(_, never) => text.is_some_and(|v| !never.iter().any(|k| k == v)),
                Rule::Compared(c, sign, other) => {
                    let (a, b) = match other {
                        Ok(other) if *other == column => (t.text(row, *c), text),
                        Ok(other) => (text, t.text(row, *other)),
                        Err(value) => (text, Some(value.as_str())),
                    };
                    a.and_then(moment).zip(b.and_then(moment)).is_some_and(|(a, b)| compares(a, sign, b))
                }
                _ => false,
            }
        };
        values.into_iter().find(fits).map(|v| with(t, row, v))
    }

    /// One column of a row gets a value that no row has yet.
    fn renewed(&mut self, state: &State, (table, row): Place, column: usize) -> Option<(State, Step)> {
        let mut new = self.tables[table as usize].rows[row as usize].clone();
        new[column] = self.novel(state, table as usize, column)?;
        self.exchange(state, (table, row), new)
    }

    /// One column of every row but the first gets a value of its own, each further away than the one before.
    fn spread(&mut self, state: &State, table: usize, column: usize) -> Option<Vec<(State, Step)>> {
        let rows: Vec<u32> = Space::rows(state, table).collect();
        let (mut now, mut steps) = (state.clone(), vec![]);
        for (i, row) in rows.iter().enumerate().skip(1) {
            let base = self.tables[table].text(rows[0], column)?.to_string();
            let c = &mut self.tables[table].columns[column];
            let value = further(&base, &c.kind, i).filter(|_| c.free && c.pool.len() < 255)?;
            let place = c.place(value);
            let mut new = self.tables[table].rows[*row as usize].clone();
            new[column] = place;
            let step = self.exchange(&now, (table as u8, *row), new)?;
            now = step.0.clone();
            steps.push(step);
        }
        (!steps.is_empty()).then_some(steps)
    }

    /// One column of a row gets any other value.
    fn others(&mut self, state: &State, (table, row): Place, column: usize) -> Vec<(State, Step)> {
        let c = &self.tables[table as usize].columns[column];
        let values: Vec<u8> = (0..c.usual() as u8).filter(|v| !c.barred.contains(v)).collect();
        let old = self.tables[table as usize].rows[row as usize].clone();
        let new = values.into_iter().filter(|v| *v != old[column]).map(|v| {
            let mut new = old.clone();
            new[column] = v;
            new
        });
        new.collect::<Vec<Row>>().into_iter().filter_map(|new| self.exchange(state, (table, row), new)).collect()
    }

    /// These columns get the values of the first day, which keeps every promise.
    fn usual(&mut self, state: &State, table: usize, columns: &[usize]) -> Option<Vec<(State, Step)>> {
        let first = Space::rows(&self.states[0], table).next()?;
        let usual = self.tables[table].rows[first as usize].clone();
        let (mut now, mut steps) = (state.clone(), vec![]);
        for row in Space::rows(state, table).collect::<Vec<u32>>() {
            let old = &self.tables[table].rows[row as usize];
            let mut new = old.clone();
            columns.iter().for_each(|c| new[*c] = usual[*c]);
            if new != *old {
                let step = self.exchange(&now, (table as u8, row), new)?;
                now = step.0.clone();
                steps.push(step);
            }
        }
        (!steps.is_empty()).then_some(steps)
    }

    pub fn exchange(&mut self, state: &State, from: Place, new: Row) -> Option<(State, Step)> {
        let to = (from.0, self.tables[from.0 as usize].row(new));
        let next = with(&without(state, from), to);
        self.kept(&next).then_some((next, Step::Change { from, to }))
    }
}
