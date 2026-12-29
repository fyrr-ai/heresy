//! What a check says: which promises hold in every state, and what it takes to break the others.
use crate::branches::Place;
use crate::engine::{Engine, Res};
use crate::lab::{Cause, Lab, Mode, Options, Stop, W, cut};
use crate::mutate::Mutant;
use crate::needs::{Broken, Need};
use crate::origin::{FIXED, Share, Sum};
use crate::project::{Project, Promise};
use crate::runs::{Fate, Read, Replay, Runs, What};
use crate::space::{Luck, Space};
use crate::sql::{quote, text};
use crate::story::{Grid, Story};
use crate::values::{Class, alike, ask, class, written};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone)]
pub enum About {
    Test(usize),
    Order,                   // the same rows, in another order, give the same result
    Finite,                  // no number is infinite or none at all, as after a division by zero
    Once(Box<Sums>),         // no sum counts a row twice
    Looked(Doubled),         // some count one for each row that it is joined to
    Several(Doubled),        // some count one in several rows of the result
    Unclear(Vec<String>),    // it is not known what these columns add up
    Equal(usize),            // another model, or this one before a change, gives the same rows
    Columns(Columns),        // and it has the same columns
    Kinds(Vec<[String; 3]>), // but for types that make no difference, as of numbers that are larger
}

/// Which columns only one of two models has, and which ones have another type: the name, what it is now, and what it is in the other one.
#[derive(Clone)]
pub struct Columns {
    pub new: Vec<String>,
    pub gone: Vec<String>,
    pub kinds: Vec<[String; 3]>,
}

impl Columns {
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.new.iter().chain(&self.gone).chain(self.kinds.iter().map(|k| &k[0]))
    }
}

/// What a model adds up after a join.
#[derive(Clone, Default)]
pub struct Sums {
    pub twice: Doubled,
    pub each: Vec<Doubled>,        // the same for each column
    pub also: Vec<String>,         // columns in which it does not happen in the example, but in other databases
    pub looked: Doubled,           // only because many rows look up the same one
    pub several: Doubled,          // once in each of several rows of the result
    pub only: Option<Vec<String>>, // the columns that this is about, if nobody knows what others are made of
    pub unclear: Vec<String>,      // and those others
}

/// The columns in which a sum counts rows more than once, the tables of these rows, and the models that repeat them.
#[derive(Clone, Default)]
pub struct Doubled {
    pub columns: Vec<String>,
    pub tables: BTreeSet<usize>,
    pub at: BTreeSet<usize>, // empty if the model does it all by itself
}

pub enum Verdict {
    Holds,
    Watches(Vec<Need>), // it says something about the data that arrives, the SQL only passes it on
    Needs(Vec<Need>, Story),
    Broken(Story),
    // it fails only for contents that the models before it never gave, in so many databases of the sources; and what they keep to, if that is why
    Unreached(Vec<Need>, usize),
}

pub struct Claim {
    pub about: About,
    pub verdict: Verdict,
    pub old: bool, // it went wrong before the change as well, wherever it does now
}

impl Doubled {
    fn add(&mut self, other: &Doubled) {
        self.columns.extend(other.columns.iter().cloned());
        self.tables.extend(&other.tables);
        self.at.extend(&other.at);
    }
}

impl Verdict {
    pub fn fails(&self) -> bool {
        matches!(self, Verdict::Needs(..) | Verdict::Broken(_))
    }
}

impl Claim {
    fn fails(&self) -> bool {
        self.verdict.fails()
    }
}

pub struct Report {
    pub node: usize,
    pub states: usize, // that went through the SQL
    pub rows: usize,   // in the largest table of them
    pub full: u8,      // every state within this many steps was among them
    pub crowd: usize,  // and up to so many in those that have as many as the SQL counts
    pub stops: Vec<Stop>,
    pub strict: Vec<(String, String, String)>, // a column of texts, one that does not fit, and what DuckDB says about it
    pub claims: Vec<Claim>,
    pub skipped: Vec<(About, String)>,       // what could not be checked, and why
    pub halted: Vec<(usize, usize, String)>, // tests that stop themselves, in how many databases, and what DuckDB says
    pub left: Vec<usize>, // tests on the way to the model that fail in every small database, so they were left out
    pub runs: Option<Res<Runs>>, // of an incremental model
    pub samples: Option<Samples>, // if somebody wants to compute some of it again
    pub unsure: Option<String>, // why the findings could not be traced to the sources
    pub untaken: Vec<Place>, // conditions in the SQL that make no difference in any database
    pub moved: Option<Moved>, // if it was compared with another model, or with an earlier version
    pub since: bool,      // whether it is known what went wrong before a change as well
    before: Option<usize>, // an earlier version that has to go through the same later runs
}

/// How the rows of a model differ from those of another one, or from what it gave before a change.
pub struct Moved {
    pub databases: usize,
    pub loose: usize,                  // so many of them in which one of the two depends on the order of the rows
    pub columns: Vec<String>,          // those whose values differ, and those that only one of the two has
    pub rows: bool,                    // rows are new or gone
    pub mixed: Vec<String>,            // if no single column differs: those whose values stand together in another way
    pub idle: Vec<Mutant>,             // pieces of the change that make no difference anywhere
    pub shown: Option<[Vec<Grid>; 2]>, // what the model reads where they differ, and what the two make of it
    pub surprise: Option<Vec<String>>, // what moves although nobody said that it would
    pub stopped: Vec<usize>,           // tests before the model that fail now where they did not before
    pub beyond: Option<usize>,         // it takes contents to which none of so many databases of the sources led
}

/// Some databases and runs, drawn by lot, with everything that was computed for them.
pub struct Samples {
    pub day: &'static str, // on which everything was computed
    pub databases: Vec<Database>,
    pub runs: Vec<Replay>,
    pub left: Vec<usize>, // the tests on the way that they do not pass
}

/// The contents of the sources, what the model returns, and which of its tests fail.
pub struct Database {
    pub tables: Vec<Grid>,
    pub result: Grid,
    pub fails: Vec<usize>,
}

impl Report {
    fn new(node: usize) -> Report {
        Report {
            node,
            states: 0,
            rows: 0,
            full: 0,
            crowd: 0,
            stops: vec![],
            strict: vec![],
            claims: vec![],
            skipped: vec![],
            halted: vec![],
            left: vec![],
            runs: None,
            samples: None,
            unsure: None,
            untaken: vec![],
            moved: None,
            since: false,
            before: None,
        }
    }

    /// The tests on the way that the databases of a lab do not pass.
    fn without(&mut self, lab: &Lab) {
        for (t, why) in &lab.ignored {
            let known = self.left.contains(t) || self.skipped.iter().any(|s| matches!(&s.0, About::Test(other) if other == t));
            match why {
                _ if known => {}
                Some(why) => self.skipped.push((About::Test(*t), why.clone())),
                None => self.left.push(*t),
            }
        }
    }

    /// Marks what goes wrong in the project before a change as well, and drops where the run stopped there, too.
    pub fn compare(&mut self, project: &Project, before: &Report, old: &Project) {
        let name = |project: &Project, about: &About| match about {
            About::Test(t) => project.tests[*t].name.clone(),
            About::Order => "order".into(),
            About::Finite => "finite".into(),
            About::Once(_) => "once".into(),
            _ => String::new(),
        };
        let failed: HashSet<String> = before.claims.iter().filter(|c| c.fails()).map(|c| name(old, &c.about)).collect();
        self.claims.iter_mut().for_each(|c| c.old = c.fails() && failed.contains(&name(project, &c.about)));
        self.stops.retain(|stop| !before.stops.iter().any(|b| stop.is(project, b, old)));
        self.since = true;
        let (Some(Ok(Runs { tables, fates, .. })), Some(Ok(then))) = (&mut self.runs, &before.runs) else { return };
        let one = |tables: &[Read], what: What| (what.event, tables[what.table as usize].name.clone());
        let many = |fate: &Fate| fate.loss.as_ref().is_some_and(|loss| loss.many);
        let both = |tables: &[Read], f: &Fate| (one(tables, f.what), f.second.map(|what| one(tables, what)), many(f));
        let harmed: HashSet<_> = then.fates.iter().filter(|f| f.loss.is_some()).map(|f| both(&then.tables, f)).collect();
        fates.iter_mut().filter(|f| f.loss.is_some()).for_each(|f| f.old = Some(harmed.contains(&both(tables, f))));
    }
}

impl Stop {
    /// Does the same thing stop another version of the model? Which value DuckDB names then is luck.
    fn is(&self, project: &Project, other: &Stop, theirs: &Project) -> bool {
        let name = |project: &Project, node: usize| project.nodes[node].name.replace(" before", "");
        let gist = |said: &str| said.split(['"', '\'']).step_by(2).collect::<String>().replace(|c: char| c.is_ascii_digit(), "");
        match (&self.cause, &other.cause) {
            (Cause::Values(a, _), Cause::Values(b, _)) => a.replace(" before.", ".") == b.replace(" before.", "."),
            (Cause::Unless(a), Cause::Unless(b)) => name(project, a.0) == name(theirs, b.0) && a.1 == b.1,
            _ => gist(&self.said) == gist(&other.said),
        }
    }
}

/// Checks a model, and compares it with its earlier version, if there is one.
pub fn check(engine: &mut Engine, project: &Project, node: usize, before: Option<usize>, options: &Options) -> Res<Report> {
    let mut report = Report::new(node);
    let reruns = |n: usize| matches!(project.nodes[n].again, Some(Ok(_)));
    report.before = before.filter(|b| reruns(*b) && reruns(node));
    let own: Vec<usize> = (0..project.tests.len()).filter(|t| project.tests[*t].home == Some(node)).collect();
    // what always contains the same is there without making the space any larger
    let known: BTreeSet<usize> = own
        .iter()
        .flat_map(|t| project.tests[*t].reads.iter().copied())
        .filter(|r| *r != node && project.nodes[*r].fixed)
        .collect();
    let roots: Vec<usize> = known.into_iter().chain([node]).collect();
    let (inputs, views) = cut(project, &roots, false);
    let (here, elsewhere): (Vec<usize>, Vec<usize>) =
        own.into_iter().partition(|t| project.tests[*t].reads.iter().all(|r| inputs.contains(r) || views.contains(r)));
    examine(
        engine,
        project,
        &roots,
        here.into_iter().map(About::Test).chain([About::Order, About::Finite, About::Once(Default::default())]).collect(),
        options,
        &mut report,
    )?;
    // a test that reads other models as well needs a world in which all of them are computed
    let mut groups: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
    for t in elsewhere {
        let others = project.tests[t].reads.iter().copied().filter(|r| *r != node);
        groups.entry(others.chain([node]).collect()).or_default().push(t);
    }
    let share = Options { budget: (options.budget / groups.len().max(1) as u32).max(options.second * 2), ..options.clone() };
    for (roots, tests) in groups {
        if let Err(e) = examine(engine, project, &roots, tests.iter().map(|t| About::Test(*t)).collect(), &share, &mut report) {
            report.skipped.extend(tests.iter().map(|t| (About::Test(*t), e.clone())));
        }
    }
    if let Some(before) = before {
        if let Err(e) = examine(engine, project, &[before, node], vec![About::Equal(before)], options, &mut report) {
            report.skipped.push((About::Equal(before), e));
            if report.before.take().is_some() {
                examine(engine, project, &[node], vec![], options, &mut report)?;
            }
        }
        if !report.stops.is_empty() {
            let mut then = Report { before: Some(node), ..Report::new(before) };
            if examine(engine, project, &[before], vec![], options, &mut then).is_ok() {
                report.stops.retain(|stop| !then.stops.iter().any(|b| stop.is(project, b, project)));
            }
        }
        // a test that reads other models as well failed before the change if it did with the earlier versions of all of them
        let (inputs, views) = cut(project, &[before, node], false);
        let mut groups: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
        for (i, claim) in report.claims.iter().enumerate().filter(|c| c.1.fails()) {
            let About::Test(t) = claim.about else { continue };
            let reads = &project.tests[t].reads;
            if !reads.iter().all(|r| inputs.contains(r) || views.contains(r)) {
                let all = reads.iter().copied().filter(|r| *r != node).chain([node]);
                groups.entry(all.flat_map(|r| project.earlier(r).into_iter().chain([r])).collect()).or_default().push(i);
            }
        }
        for (roots, claims) in groups {
            if let Ok(mut lab) = Lab::open(engine, project, &roots, &share, false) {
                for i in claims {
                    report.claims[i].old = lab.stale(&report.claims[i].about, before).unwrap_or(false);
                }
            }
        }
    }
    if options.samples > 0 {
        report.samples = Some(Lab::open(engine, project, &[node], options, true)?.samples(options)?);
    }
    report.since = report.moved.is_some();
    Ok(report)
}

/// Do two models give the same rows on every state?
pub fn same(engine: &mut Engine, project: &Project, node: usize, other: usize, options: &Options) -> Res<Report> {
    let mut report = Report::new(node);
    examine(engine, project, &[other, node], vec![About::Equal(other)], options, &mut report)?;
    report.runs = None;
    Ok(report)
}

/// Judges claims about the last one of the roots. The contents of the models before it are made up first, as far as the tests allow. What
/// fails is tried again with everything computed from the sources: a counterexample counts if real data can lead to it.
fn examine(
    engine: &mut Engine,
    project: &Project,
    roots: &[usize],
    about: Vec<About>,
    options: &Options,
    report: &mut Report,
) -> Res<()> {
    let options = &Options { every: about.iter().any(|a| matches!(a, About::Equal(_))), ..options.clone() };
    let first = report.states == 0;
    let runs = report.runs.is_none() && report.before.is_none_or(|b| roots.contains(&b));
    let mut lab = Lab::open(engine, project, roots, options, false)?;
    let mut claims = vec![];
    let twin = |a: &About| if let About::Equal(other) = a { Some(*other).filter(|n| project.nodes[*n].own) } else { None };
    let twins: Vec<usize> = about.iter().filter_map(twin).collect();
    let mut far = about.iter().any(|a| matches!(a, About::Once(_)));
    let sums = lab.origin.adds_up(lab.model).is_some();
    let about: Vec<About> = about.into_iter().filter(|a| sums || !matches!(a, About::Once(_))).collect();
    for (about, claim) in lab.judge(about, options.budget / 4)? {
        match (claim, about) {
            (Ok(claim), About::Equal(other)) => {
                report.moved = Some(lab.moved(other, &claim.verdict, options)?);
                for claim in report.claims.iter_mut().filter(|c| c.fails()) {
                    claim.old = !project.nodes[other].own && lab.stale(&claim.about, other).unwrap_or(false);
                }
                claims.extend([Some(claim), lab.reshaped(other)?].into_iter().flatten());
            }
            (Ok(claim), _) => claims.push(claim),
            (Err(e), about) => report.skipped.push((about, e)),
        }
    }
    report.halted.append(&mut lab.halted);
    report.without(&lab);
    if first {
        report.states = lab.fine().count();
        for w in lab.fine() {
            let most = (0..lab.inputs.len()).map(|t| Space::rows(&lab.space.states[w as usize], t).count()).max().unwrap_or(0);
            let of = if lab.space.crowded(w) { &mut report.crowd } else { &mut report.rows };
            *of = most.max(*of);
        }
        report.full = lab.full();
        if report.rows > 0 {
            for node in twins.into_iter().chain([lab.model]) {
                report.untaken.extend(lab.untaken(node, options.budget / 8)?);
            }
        }
        report.stops = std::mem::take(&mut lab.stops);
        // a model before this one may well give nothing but numbers
        let raw = lab.values.strict.iter().filter(|s| project.nodes[lab.inputs[s.column.0]].sql.is_err());
        report.strict = raw.map(|s| (lab.space.title(project, s.column), s.value.clone(), s.said.clone())).collect();
    }
    if runs {
        report.runs = later(&mut lab, report.before, options);
    }
    let lost =
        runs && matches!(&report.runs, Some(Ok(runs)) if runs.stops.is_some() || runs.fates.iter().any(|f| f.loss.is_some()));
    let made_up = lab.inputs.iter().any(|n| project.nodes[*n].sql.is_ok());
    drop(lab);
    // what a model adds up may have been repeated by a join long before it
    far &= made_up
        && !claims.iter().any(|c| matches!(c.about, About::Once(_)) && !matches!(c.verdict, Verdict::Holds))
        && Lab::repeats(engine, project, roots);
    if far && !claims.iter().any(|c| matches!(c.about, About::Once(_))) {
        claims.push(Claim { about: About::Once(Default::default()), verdict: Verdict::Holds, old: false });
    }
    let open = |c: &Claim| match &c.verdict {
        Verdict::Needs(..) | Verdict::Broken(_) => !matches!(c.about, About::Columns(..)),
        // it depends on another model, and that one may well give what the promise rules out
        Verdict::Watches(needs) => needs.iter().any(|n| project.nodes[n.0].sql.is_ok()),
        _ => false,
    };
    let traced = claims.iter().any(open) || lost || first && !report.stops.is_empty();
    let open = |c: &Claim| open(c) || far && matches!(c.about, About::Once(_));
    if made_up && (traced || far) {
        match Lab::open(engine, project, roots, options, true) {
            Err(why) => {
                if far {
                    claims.retain(|c| !matches!(c.about, About::Once(_)));
                    report.skipped.push((About::Once(Default::default()), why.clone()));
                }
                report.unsure = traced.then_some(why);
            }
            Ok(mut lab) => {
                report.without(&lab);
                let databases = lab.fine().count();
                let mut unknown = vec![];
                let (which, about): (Vec<usize>, Vec<About>) =
                    claims.iter().enumerate().filter(|(_, c)| open(c)).map(|(i, c)| (i, c.about.clone())).unzip();
                for (i, (_, again)) in which.into_iter().zip(lab.judge(about, options.budget / 4)?) {
                    let claim = &mut claims[i];
                    let again = match again {
                        Ok(again) => again,
                        Err(why) => {
                            unknown.push((i, why));
                            continue;
                        }
                    };
                    claim.about = again.about;
                    claim.verdict = match again.verdict {
                        Verdict::Holds if matches!(claim.verdict, Verdict::Holds) => Verdict::Holds,
                        Verdict::Holds => {
                            let needs = if let Verdict::Needs(needs, _) | Verdict::Watches(needs) = &claim.verdict {
                                needs.clone()
                            } else {
                                vec![]
                            };
                            let kept =
                                needs.iter().all(|need| lab.breaking(need, &claim.about).is_ok_and(|worlds| worlds.is_empty()));
                            // A change that moves something is told, unless there is a reason why the sources should never lead to it. That a value
                            // is not among theirs is none: it may only be one that nobody has thought of.
                            let reason = kept && !needs.is_empty() && !needs.iter().any(|n| matches!(n.1, Promise::Never { .. }));
                            if let (About::Equal(other), Some(moved), false) = (&claim.about, &mut report.moved, reason) {
                                moved.beyond = Some(databases);
                                moved.idle = lab.idle(*other)?;
                                continue;
                            }
                            Verdict::Unreached(if kept { needs } else { vec![] }, databases)
                        }
                        verdict => verdict,
                    };
                    if let About::Equal(other) = claim.about {
                        report.moved = Some(lab.moved(other, &claim.verdict, options)?);
                    }
                }
                for (i, why) in unknown.into_iter().rev() {
                    report.skipped.push((claims.remove(i).about, why));
                }
                if first {
                    report.stops = std::mem::take(&mut lab.stops);
                }
                if lost {
                    report.runs = later(&mut lab, report.before, options);
                }
            }
        }
    }
    for claim in claims {
        let sums = if let About::Once(sums) = &claim.about { (**sums).clone() } else { Sums::default() };
        let (looked, nothing) = (sums.looked, sums.only.is_some_and(|only| only.is_empty()));
        let quiet = (nothing || !looked.columns.is_empty()) && matches!(claim.verdict, Verdict::Holds);
        report.claims.extend((!quiet).then_some(claim));
        let notes = [
            (!looked.columns.is_empty()).then_some(About::Looked(looked)),
            (!sums.several.columns.is_empty()).then_some(About::Several(sums.several)),
            (!sums.unclear.is_empty()).then_some(About::Unclear(sums.unclear)),
        ];
        report.claims.extend(notes.into_iter().flatten().map(|about| Claim { about, verdict: Verdict::Holds, old: false }));
    }
    Ok(())
}

fn later(lab: &mut Lab, before: Option<usize>, options: &Options) -> Option<Res<Runs>> {
    let again = |n: usize| lab.project.nodes[n].again.as_ref();
    let before = before.and_then(|b| Some((b, again(b)?.as_ref().ok()?)));
    Some(again(lab.model)?.as_ref().map_err(String::clone).and_then(|again| lab.runs(again, before, options.states)))
}

fn sorted(worlds: HashSet<u32>) -> Vec<u32> {
    let mut worlds: Vec<u32> = worlds.into_iter().collect();
    worlds.sort_unstable();
    worlds
}

impl Lab<'_> {
    /// The states in which a claim is not true, among those that are asked.
    pub fn wrong(&mut self, about: &About) -> Res<Vec<u32>> {
        let model = self.table(self.model);
        let mut worlds = match about {
            About::Test(t) => self.failing_in(*t, &model)?,
            About::Order => self.unsteady(self.model)?.into_iter().collect(),
            About::Finite => self.infinite(&model)?,
            About::Once(..) => self.repeated(self.model, &model)?.1,
            About::Equal(other) => self.unequal(*other, None)?.0,
            About::Columns(_) | About::Kinds(_) | About::Looked(_) | About::Several(_) | About::Unclear(_) => vec![],
        };
        worlds.retain(|w| *w as usize >= self.since);
        Ok(worlds)
    }

    /// Did it go wrong before the change as well, for the same reasons?
    fn stale(&mut self, about: &About, before: usize) -> Res<bool> {
        let mut others: Vec<(usize, String)> = vec![];
        if let About::Test(t) = about {
            for n in &self.project.tests[*t].reads {
                let then = self.project.earlier(*n);
                if !self.inside(*n) || then.is_some_and(|then| !self.inside(then) || self.always.contains_key(n)) {
                    return Err("nobody has asked the test about the models as they were".into());
                }
                others.extend(then.map(|then| (*n, self.table(then))));
            }
        }
        let mut worlds: Vec<HashSet<u32>> = vec![];
        for (node, others) in [(self.model, vec![]), (before, others)] {
            let table = self.table(node);
            worlds.push(match about {
                About::Test(t) => self.outcome(*t, &others)?.fails.into_iter().collect(),
                About::Order => self.unsteady(node)?,
                About::Finite => self.infinite(&table)?.into_iter().collect(),
                About::Once(_) => self.repeated(node, &table)?.1.into_iter().collect(),
                _ => HashSet::new(),
            });
        }
        let (now, was) = (&worlds[0], &worlds[1]);
        let fresh: Vec<u32> = now.difference(was).copied().collect();
        if now.is_empty() || was.is_empty() || fresh.is_empty() {
            return Ok(!now.is_empty() && !was.is_empty());
        }
        self.guess();
        let good: Vec<Broken> = self.fine().filter(|w| !was.contains(w)).step_by(20).map(|w| self.broken(w)).collect();
        let bad: Vec<Broken> = was.iter().filter(|w| !self.space.crowded(**w)).map(|w| self.broken(*w)).collect();
        Ok(self.same_reasons(&bad, &good, &fresh.iter().map(|w| self.broken(*w)).collect::<Vec<_>>()))
    }

    /// The states in which a table contains `inf` or `nan`.
    fn infinite(&mut self, table: &str) -> Res<Vec<u32>> {
        let odd = self.columns(table)?.into_iter().filter_map(|(name, kind)| match (kind.as_str(), quote(&name)) {
            ("DOUBLE" | "FLOAT", name) => Some(format!("not isfinite({name})")),
            // what is not a text and has a name in JSON is one of these
            (kind, name) if ["DOUBLE", "FLOAT", "JSON"].iter().any(|k| kind.contains(k)) => Some(format!(
                "regexp_matches(regexp_replace(to_json({name})::varchar, '\"([^\"\\\\]|\\\\.)*\"', '', 'g'), 'Infinity|NaN')"
            )),
            _ => None,
        });
        let odd: Vec<String> = odd.collect();
        if odd.is_empty() {
            Ok(vec![])
        } else {
            self.worlds(&format!("select distinct {W} as w from {} where {} order by 1", self.asked_of(table), odd.join(" or ")))
        }
    }

    /// Sums that are more than everything that they are made of: a join repeats some rows, and each of them was added more than once.
    /// Returns the states in which that happens. Where it is the other way round, and many rows look up the same one, as
    /// orders do with a price, somebody may well want to add it up for each of them, so these columns are only named.
    pub fn repeated(&mut self, node: usize, table: &str) -> Res<(Sums, Vec<u32>)> {
        let kinds = self.columns(table)?;
        let number = |name: &String| kinds.iter().any(|(n, kind)| n == name && matches!(class(kind), Class::Int | Class::Float));
        let numbers: Vec<String> = kinds.iter().map(|c| c.0.clone()).filter(number).collect();
        let (sums, unclear) = self.origin.sums(node, &numbers);
        let shares: Vec<(usize, Share)> =
            sums.iter().enumerate().flat_map(|(i, s)| s.1.shares.iter().flatten().map(move |p| (i, p.clone()))).collect();
        let texts = written(self.engine, &shares.iter().map(|s| &s.1.sql).collect::<Vec<_>>());
        let mut found = Sums { unclear, ..Sums::default() };
        if sums.is_empty() || texts.iter().any(Option::is_none) {
            found.only = Some(vec![]);
            found.unclear.extend(sums.into_iter().map(|s| s.0));
            return Ok((found, vec![]));
        }
        // a row that finds nobody may add something as well, as `coalesce(price, 5)` does. If nobody knows how many there are, it cannot be told.
        let nobody = |((_, share), text): (&(usize, Share), &Option<String>)| {
            let gone: String = share.tables.iter().map(|t| format!(" left join {} _sin_{t} on false", self.called(*t))).collect();
            format!(
                "(select {} and coalesce(try(({})::double), 0) <> 0 from (select 1) _sin_o{gone})",
                share.gone,
                text.as_deref().unwrap_or_default()
            )
        };
        let nobody: Vec<String> = shares.iter().zip(&texts).map(nobody).collect();
        let vague: BTreeSet<usize> = ask(self.engine, &nobody)
            .iter()
            .zip(&shares)
            .filter(|(n, _)| n.as_deref() != Some("false"))
            .map(|(_, s)| s.0)
            .collect();
        let (some, known): (Vec<_>, Vec<_>) = sums.iter().enumerate().partition(|(i, _)| vague.contains(i));
        found.unclear.extend(some.into_iter().map(|(_, s)| s.0.clone()));
        if !found.unclear.is_empty() {
            found.only = Some(known.into_iter().map(|(_, s)| s.0.clone()).collect());
        }
        if vague.len() == sums.len() {
            return Ok((found, vec![]));
        }
        // what all rows add up to: those that make it more, and those that make it less
        let (mut from, mut most, mut least) =
            (String::new(), vec!["0".to_string(); sums.len()], vec!["0".to_string(); sums.len()]);
        for (n, tables) in shares.iter().map(|s| &s.1.tables).collect::<BTreeSet<_>>().into_iter().enumerate() {
            let mut cells = String::new();
            for (k, ((i, _), text)) in shares.iter().zip(&texts).enumerate().filter(|(_, (s, _))| s.1.tables == *tables) {
                // what does not fit into a type leaves nothing to compare with
                let one = text.as_deref().unwrap_or_default();
                let one = format!("if(try(({one}) is null) is null, 'inf'::double, coalesce(try(({one})::double), 0))");
                cells += &format!(", sum(greatest({one}, 0)) as a{k}, sum(least({one}, 0)) as b{k}");
                most[*i] += &format!(" + coalesce(a{k}, 0)");
                least[*i] += &format!(" + coalesce(b{k}, 0)");
            }
            let using = format!(" using ({W})");
            // where two tables have a part in it, a row of one of them can also be alone
            let all = |t: usize| {
                if tables.len() > 1 {
                    format!("(select * from {} union all by name select w as {W} from sin.worlds)", self.called(t))
                } else {
                    self.called(t)
                }
            };
            let rows: Vec<String> = tables
                .iter()
                .enumerate()
                .map(|(i, t)| format!("{} _sin_{t}{}", all(*t), if i > 0 { &using } else { "" }))
                .collect();
            from += &format!(" left join (select {W}{cells} from {} group by {W}) _sin_s{n}{using}", rows.join(" join "));
        }
        let ends: String = sums
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let c = format!("try_cast({} as double)", quote(&s.0));
                let all = format!(", sum(greatest({c}, 0)) as e{i}, sum(least({c}, 0)) as g{i}, count({c}) as n{i}");
                format!(", max({c}) as c{i}, min({c}) as d{i}{all}")
            })
            .collect();
        let more = |(i, s): (usize, &(String, Sum))| {
            // the last digits of a double are nobody's fault
            let (most, least) = (&most[i], &least[i]);
            let loose = format!("{} + 1e-9 * ({most} - ({least}))", s.1.loose);
            // `inf` and `nan` are no sums, and every other number is less
            let sums = format!("isfinite(c{i} + d{i} + {most} + {least})");
            format!("coalesce({sums} and (c{i} > {most} + {loose} or d{i} < {least} - ({loose})), false)")
        };
        // no row has more than there is, but all of them together do
        let several = |(i, s): (usize, &(String, Sum))| {
            let (most, least) = (&most[i], &least[i]);
            let loose = format!("{} * n{i} + 1e-9 * ({most} - ({least}))", s.1.loose);
            let sums = format!("isfinite(e{i} + g{i} + {most} + {least})");
            format!("coalesce({sums} and (e{i} > {most} + {loose} or g{i} < {least} - ({loose})), false)")
        };
        let known = |s: &(usize, &(String, Sum))| !vague.contains(&s.0);
        let more: Vec<String> = sums.iter().enumerate().map(|s| if known(&s) { more(s) } else { "false".into() }).collect();
        let several: Vec<String> =
            sums.iter().enumerate().map(|s| if known(&s) && !s.1.1.wide { several(s) } else { "false".into() }).collect();
        let any: Vec<String> = (1..=sums.len()).map(|i| format!("coalesce(bool_or(s[{i}]), false)")).collect();
        let mut rows = self.engine.ask(&format!(
            "with _sin_f as materialized (select {W} as w, [{}] as f, [{}] as s from (select {W}{ends} from {} group by {W}) _sin_q{from})
            select w, f from _sin_f where list_contains(f, true) union all select null, [{}] from _sin_f order by w nulls last",
            more.join(", "),
            several.join(", "),
            self.asked_of(table),
            any.join(", ")
        ))?;
        let several = rows.pop().map(|all| all["f"].clone()).unwrap_or_default();
        let (mut bad, mut twice) = (BTreeSet::new(), HashMap::new());
        for (i, (name, sum)) in sums.into_iter().enumerate() {
            let shares = sum.shares.unwrap_or_default();
            // the tables whose rows are meant to find the same one again and again
            let looks = |s: &Share| {
                let own = s.tables.iter().any(|t| self.belongs(*t, &(&s.before - &s.tables)));
                let before = s.before.iter().filter(|t| !own && !s.after.contains(t));
                before.chain(s.after.iter().filter(|t| self.spreads(**t))).copied().collect::<Vec<usize>>()
            };
            let looks: BTreeSet<usize> = shares.iter().flat_map(looks).collect();
            let few = |w: u32, t: usize| t < FIXED && Space::rows(&self.space.states[w as usize], t).nth(1).is_none();
            let single = |w: &u32| looks.iter().all(|t| few(*w, *t));
            let (worlds, looked): (Vec<u32>, Vec<u32>) =
                rows.iter().filter(|r| r["f"][i] == true).filter_map(|r| r["w"].as_u64()).map(|w| w as u32).partition(single);
            if worlds.len() + looked.len() > 0 || several[i] == true {
                let mut own: Vec<&Share> =
                    shares.iter().filter(|s| worlds.is_empty() || !s.after.is_empty() || s.before.is_empty()).collect();
                if own.is_empty() {
                    own.extend(&shares);
                }
                let mut at: BTreeSet<usize> = own.iter().flat_map(|s| s.at.iter().copied()).collect();
                if at.len() == 1 {
                    at.remove(&node);
                }
                let one = Doubled {
                    columns: vec![name.clone()],
                    tables: own.iter().flat_map(|s| &s.tables).map(|t| self.space.tables[*t].node).collect(),
                    at,
                };
                if worlds.len() + looked.len() == 0 {
                    found.several.add(&one);
                } else if worlds.is_empty() {
                    found.looked.add(&one);
                } else {
                    found.twice.add(&one);
                    found.each.push(one);
                }
                worlds.iter().for_each(|w| twice.entry(*w).or_insert_with(Vec::new).push(name.clone()));
                bad.extend(worlds);
            }
        }
        if node == self.model {
            self.twice.extend(twice);
        }
        Ok((found, bad.into_iter().collect()))
    }

    /// Columns that only one of two models has.
    fn reshaped(&mut self, other: usize) -> Res<Option<Claim>> {
        let (now, before) = (self.columns(&self.table(self.model))?, self.columns(&self.table(other))?);
        let only = |a: &[(String, String)], b: &[(String, String)]| {
            a.iter().filter(|c| !b.iter().any(|d| d.0 == c.0)).map(|c| c.0.clone()).collect::<Vec<_>>()
        };
        let (new, gone) = (only(&now, &before), only(&before, &now));
        let kinds = now.iter().filter_map(|(name, kind)| {
            let (_, was) = before.iter().find(|b| b.0 == *name && b.1 != *kind)?;
            Some([name.clone(), kind.clone(), was.clone()])
        });
        let number = |kind: &str| matches!(class(kind), Class::Int | Class::Float);
        // a column of nothing but NULL has no type yet
        let (like, kinds): (Vec<_>, Vec<_>) = kinds.partition(|[_, now, was]| {
            let same = class(now) == class(was) && class(now) != Class::Other;
            same || number(now) && number(was) || [now, was].iter().any(|kind| *kind == "\"NULL\"")
        });
        if new.is_empty() && gone.is_empty() && kinds.is_empty() {
            return Ok((!like.is_empty()).then_some(Claim { about: About::Kinds(like), verdict: Verdict::Holds, old: false }));
        }
        let world = self.fine().next().unwrap();
        self.alone(world, Mode::Plain)?;
        let about = About::Columns(Columns { new, gone, kinds });
        let story = self.tell(world, &self.single(self.model), Some((other, self.single(other))), &about, &[])?;
        Ok(Some(Claim { about, verdict: Verdict::Broken(story), old: false }))
    }

    /// The states in which another model does not give the same, all in all or in some of the columns. Where the order of the rows decides,
    /// more than one result is possible. Two models differ only if they have none in common. Beside them, the states of which nobody knows.
    pub fn unequal(&mut self, other: usize, only: Option<&[String]>) -> Res<(Vec<u32>, Vec<u32>)> {
        let (ours, theirs) = (self.unsteady(self.model)?, self.unsteady(other)?);
        let table = |lab: &Lab, node: usize, turned: bool| lab.table_in(node, if turned { Mode::Turned } else { Mode::Plain });
        let mut pair = |a: bool, b: bool| -> Res<HashSet<u32>> {
            let (a, b) = (table(self, self.model, a), table(self, other, b));
            Ok(self.differing(&a, &b, only)?.into_iter().collect())
        };
        let plain = pair(false, false)?;
        if plain.is_empty() || ours.is_empty() && theirs.is_empty() {
            return Ok((sorted(plain), vec![]));
        }
        let [with_theirs, with_ours, both] = [pair(false, true)?, pair(true, false)?, pair(true, true)?];
        // where the run stops for the opposite order, there is only one result
        let stops = self.turned.clone().unwrap_or_default();
        let differ = |w: &u32| {
            plain.contains(w) && (stops.contains(w) || [&with_theirs, &with_ours, &both].iter().all(|worlds| worlds.contains(w)))
        };
        let found = sorted(self.fine().filter(differ).collect());
        let luck = ours.union(&theirs).copied().collect();
        // if the run stops for another order, nobody knows what it would give
        Ok(self.apart_always(&found, &luck, other, only).unwrap_or_else(|_| found.into_iter().partition(|w| !luck.contains(w))))
    }

    /// Which columns differ, one by one, where there are as many rows as in the other model.
    fn moved(&mut self, other: usize, verdict: &Verdict, options: &Options) -> Res<Moved> {
        let (now, before) = (self.columns(&self.table(self.model))?, self.columns(&self.table(other))?);
        // what differs in some of the columns differs all in all: the orders of the rows that are tried for that are enough for the others
        self.unequal(other, None)?;
        let uneven: HashSet<u32> = self.unequal(other, Some(&[]))?.0.into_iter().collect();
        let rows = !uneven.is_empty();
        let (only, name) = (options.only.as_ref(), self.project.nodes[self.model].name.clone());
        let meant = |what: &String| only.is_some_and(|only| only.contains(&name) || only.contains(&format!("{name}.{what}")));
        let mut apart =
            |names: &[String]| -> Res<bool> { Ok(self.unequal(other, Some(names))?.0.iter().any(|w| !uneven.contains(w))) };
        let (shared, new): (Vec<String>, Vec<String>) =
            now.iter().map(|c| c.0.clone()).partition(|name| before.iter().any(|b| b.0 == *name));
        let gone = before.iter().map(|b| b.0.clone()).filter(|name| !now.iter().any(|n| n.0 == *name));
        let mut columns = vec![];
        for name in &shared {
            if apart(std::slice::from_ref(name))? {
                columns.push(name.clone());
            }
        }
        columns.extend(new.into_iter().chain(gone));
        // each column can have the values that it had, and still they stand in other rows
        let mut mixed: Vec<String> = shared.iter().filter(|c| !meant(c)).cloned().collect();
        if mixed.iter().any(|c| columns.contains(c)) || rows && !meant(&"rows".into()) || mixed.len() < 2 || !apart(&mixed)? {
            mixed.clear();
        }
        for name in mixed.clone() {
            let rest: Vec<String> = mixed.iter().filter(|c| **c != name).cloned().collect();
            if rest.len() > 1 && apart(&rest)? {
                mixed = rest;
            }
        }
        let surprise = only.map(|_| {
            let all = columns.iter().cloned().chain(rows.then(|| "rows".to_string()));
            all.filter(|what| !meant(what)).chain(mixed.iter().cloned()).collect()
        });
        let idle = self.idle(other)?;
        let shown = match verdict {
            Verdict::Needs(_, story) | Verdict::Broken(story) => {
                let world = story.world;
                self.alone(world, Mode::Plain)?;
                let two = vec![
                    self.result(self.model, &self.single(self.model), world)?,
                    self.result(other, &self.single(other), world)?,
                ];
                Some([self.given(world)?, two])
            }
            _ => None,
        };
        let (ours, theirs) = (self.unsteady(self.model)?, self.unsteady(other)?);
        let loose = self.fine().filter(|w| ours.contains(w) || theirs.contains(w)).count();
        let stopped = self.newly.iter().copied().collect();
        Ok(Moved { databases: self.fine().count(), loose, columns, rows, mixed, idle, shown, surprise, stopped, beyond: None })
    }

    /// The table before the model that fails a test in SQL of its own wherever the model does, if it has the columns for that.
    pub fn blamed(&mut self, test: usize, bad: &[u32]) -> Res<Option<usize>> {
        if self.project.tests[test].promise.is_none() {
            for node in self.views.iter().rev().skip(1).chain(&self.inputs).copied().collect::<Vec<_>>() {
                let fails: HashSet<u32> = self.failing_in(test, &self.table(node)).unwrap_or_default().into_iter().collect();
                if bad.iter().all(|w| fails.contains(w)) {
                    return Ok(Some(node));
                }
            }
        }
        Ok(None)
    }

    /// Does the promise ask of the table what a test asks of a model, about columns that come from there?
    pub fn passes(&self, model: usize, asked: &Promise, (node, need): &Need) -> bool {
        let table = |node: usize| self.space.tables.iter().position(|t| t.node == node);
        let place = |node: usize, column: &str| table(node).and_then(|t| Some((t, self.space.tables[t].column(column)?)));
        let copy = |model: usize, name: &str, node: usize, column: &str| {
            place(node, column).zip(self.origin.column(model, name)).is_some_and(|(c, term)| term.copy.contains(&c))
        };
        match (asked, need) {
            // who adds an amount or takes it away has to say what happens if it is missing
            (Promise::NotNull { column: a }, Promise::NotNull { column: b }) => {
                let term = place(*node, b).zip(self.origin.column(model, a));
                let number =
                    |(t, c): (usize, usize)| matches!(class(&self.space.tables[t].columns[c].kind), Class::Int | Class::Float);
                term.is_some_and(|(c, term)| term.copy.contains(&c) || term.about(&c) && !(number(c) && term.adds()))
            }
            (Promise::Accepted { column: a, values: v }, Promise::Accepted { column: b, values: w }) => {
                copy(model, a, *node, b) && w.iter().all(|w| v.iter().any(|v| alike(v, w)))
            }
            (Promise::Related { columns: a, to: x, fields: f }, Promise::Related { columns: b, to: y, fields: g }) => {
                a.len() == b.len()
                    && a.iter().zip(b).all(|(a, b)| copy(model, a, *node, b))
                    && f.iter().zip(g).all(|(f, g)| x == y && f == g || copy(*x, f, *y, g))
            }
            (Promise::Unique { columns: a, .. }, Promise::Unique { columns: b, .. }) => {
                let plain = |a: &String| self.origin.column(model, a).is_some_and(|term| term.plain() || term.cast().is_some());
                a.len() == b.len() && a.iter().all(plain) && b.iter().all(|b| a.iter().any(|a| copy(model, a, *node, b)))
            }
            _ => false,
        }
    }

    /// One column that is cleaned, as in `lower(status)`: does it fail the same test itself wherever the model does because of it, and does it
    /// ever pass?
    pub fn cleaned(&mut self, asked: &Promise, need: &Need, about: &About) -> Res<bool> {
        let (node, Promise::Gives { columns, .. }) = need else { return Ok(false) };
        let [column] = &columns[..] else { return Ok(false) };
        let same = match asked {
            Promise::NotNull { .. } => Promise::NotNull { column: column.clone() },
            Promise::Accepted { values, .. } => Promise::Accepted { column: column.clone(), values: values.clone() },
            _ => return Ok(false),
        };
        let itself: HashSet<u32> = self.breaking(&(*node, same), about)?.into_iter().collect();
        let empty: HashSet<u32> = self.breaking(&(*node, Promise::Filled), about)?.into_iter().collect();
        Ok(self.breaking(need, about)?.iter().all(|w| itself.contains(w)) && itself.len() + empty.len() < self.fine().count())
    }

    /// The worlds in which a promise about a table is broken.
    fn breaking(&mut self, (node, promise): &Need, about: &About) -> Res<Vec<u32>> {
        let table = self.table(*node);
        let names: Vec<String> = self.columns(&table)?.into_iter().map(|c| c.0).collect();
        let cell = |name: &String| if names.contains(name) { quote(name) } else { format!("({name})") };
        let all = |names: &[String]| names.iter().map(cell).collect::<Vec<_>>();
        let list = |values: &[String]| values.iter().map(|v| text(v)).collect::<Vec<_>>().join(", ");
        let filled = |cells: &[String]| cells.iter().map(|c| format!("{c} is not null")).collect::<Vec<_>>().join(" and ");
        let rows = |wrong: String| format!("select distinct {W} as w from {table} where {wrong}");
        let groups = |cells: &[String], of: &str, wrong: String| {
            format!(
                "select distinct w from (select {W} as w from {table} where {of} group by {W}, {} having {wrong})",
                cells.join(", ")
            )
        };
        let sql = match promise {
            Promise::NotNull { column } => rows(format!("{} is null", cell(column))),
            Promise::Accepted { column, values } => rows(format!("{}::varchar not in ({})", cell(column), list(values))),
            Promise::Never { column, values } => rows(format!("{}::varchar in ({})", cell(column), list(values))),
            Promise::Compared { column, sign, other } => {
                rows(format!("not ({} {sign} {})", cell(column), if names.contains(other) { quote(other) } else { text(other) }))
            }
            Promise::Unique { columns, .. } if columns.is_empty() => {
                format!("select {W} as w from {table} group by {W} having count(*) > 1")
            }
            Promise::Unique { columns, nulls } => {
                groups(&all(columns), &if *nulls { "true".to_string() } else { filled(&all(columns)) }, "count(*) > 1".into())
            }
            Promise::Fixed { by, column } => {
                groups(&all(by), "true", format!("count(distinct {c}) + max(({c} is null)::int) > 1", c = cell(column)))
            }
            Promise::Related { columns, to, fields } => {
                let other = self.table(*to);
                let theirs: Vec<String> = self.columns(&other)?.into_iter().map(|c| c.0).collect();
                let fields =
                    fields.iter().map(|f| if theirs.contains(f) { quote(f) } else { format!("({f})") }).collect::<Vec<_>>();
                let on = (0..columns.len()).map(|i| format!(" and _sin_a._sin_k{i} = _sin_b._sin_k{i}")).collect::<String>();
                let lonely = |kind: &str| {
                    let keys = |cells: &[String]| {
                        cells.iter().enumerate().map(|(i, c)| format!(", {c}{kind} as _sin_k{i}")).collect::<String>()
                    };
                    let partner = format!(
                        "select 1 from (select {W}{} from {other}) _sin_b where _sin_a.{W} = _sin_b.{W}{on}",
                        keys(&fields)
                    );
                    format!(
                        "select distinct {W} as w from (select {W}{} from {table} where {}) _sin_a where not exists ({partner})",
                        keys(&all(columns)),
                        filled(&all(columns))
                    )
                };
                // 1 and 1.0 are the same number, but a text may be none
                return self.worlds(&lonely("")).or_else(|_| self.worlds(&lonely("::varchar")));
            }
            Promise::Filled => format!("select w from sin.worlds where w not in (select {W} from {table})"),
            Promise::Passes => match about {
                About::Test(t) => return self.failing_in(*t, &table),
                _ => return Err("there is no test".into()),
            },
            Promise::Gives { how, values, .. } if values.is_empty() => rows(format!("({how}) is null")),
            Promise::Gives { how, values, .. } => rows(format!("({how}) not in ({})", list(values))),
            Promise::Joined { .. } | Promise::Apart { .. } => return Err("it is not known how to ask for that".into()),
        };
        self.worlds(&sql)
    }

    /// The claim, about the sums that count a row twice in a state. The others do so elsewhere.
    pub fn shown(&self, about: &About, world: u32) -> About {
        let (About::Once(sums), Some(names)) = (about, self.twice.get(&world)) else { return about.clone() };
        let (here, elsewhere): (Vec<&Doubled>, Vec<&Doubled>) = sums.each.iter().partition(|one| names.contains(&one.columns[0]));
        let mut sums = Sums { twice: Doubled::default(), ..(**sums).clone() };
        here.iter().for_each(|one| sums.twice.add(one));
        sums.also = elsewhere.iter().flat_map(|one| one.columns.clone()).collect();
        About::Once(Box::new(sums))
    }

    /// The first of these states in which the same goes wrong when it is evaluated alone. One that gives another table if its rows lie in another
    /// order is the second choice.
    pub fn story(&mut self, worlds: &[u32], about: &About, needs: &[Need]) -> Res<Story> {
        let (mut best, mut left) = (None, 30);
        for world in worlds {
            if left == 0 {
                break;
            }
            left -= 1;
            self.alone(*world, Mode::Plain)?;
            let model = self.single(self.model);
            let mut parts = false;
            let (happens, other) = match about {
                About::Test(t) => (self.fails(*t, *world)?, None),
                About::Order => {
                    // first only the rows, and then the parts of a `union all` as well
                    let (mut differs, mut turned) = (false, String::new());
                    for (time, text) in
                        [None, Some(0), None, Some(1)].into_iter().zip([Mode::Plain, Mode::Plain, Mode::Turned, Mode::Turned])
                    {
                        if differs || text == Mode::Turned && self.swapped.is_empty() && time.is_none() {
                            continue;
                        }
                        let mode = if let Some(time) = time {
                            self.alone_shuffled(*world, time)?;
                            Mode::Mixed
                        } else {
                            self.alone_by(*world, Mode::Turned, text, "")?;
                            Mode::Turned
                        };
                        turned = self.single_in(self.model, mode);
                        differs = !self.different(&model, &turned)?.is_empty();
                        parts = text == Mode::Turned && !self.swapped.is_empty();
                    }
                    (differs, Some((self.model, turned)))
                }
                About::Finite => (!self.infinite(&model)?.is_empty(), None),
                About::Once(_) => (self.repeated(self.model, &model)?.1.contains(world), None),
                About::Equal(node) => {
                    // if both give the same here, one of them gives something else for the opposite order of the rows
                    let (mut one, mut other) = (model.clone(), self.single(*node));
                    if self.different(&one, &other)?.is_empty() {
                        self.alone(*world, Mode::Turned)?;
                        let [ours, theirs] = [self.model, *node].map(|n| self.single_in(n, Mode::Turned));
                        if !self.different(&one, &theirs)?.is_empty() { other = theirs } else { one = ours }
                    }
                    if !self.different(&one, &other)?.is_empty() {
                        return self.tell(*world, &one, Some((*node, other)), about, needs);
                    }
                    (false, None)
                }
                About::Columns(_) | About::Kinds(_) | About::Looked(_) | About::Several(_) | About::Unclear(_) => (false, None),
            };
            if happens {
                let settled = other.is_some();
                let mut story = Story { parts, ..self.tell(*world, &model, other, &self.shown(about, *world), needs)? };
                if !settled {
                    self.alone(*world, Mode::Turned)?;
                    let turned = self.single_in(self.model, Mode::Turned);
                    story.luck = !self.different(&model, &turned)?.is_empty();
                    if story.luck {
                        story.other = Some(self.result(self.model, &turned, *world)?);
                    }
                }
                if !story.luck {
                    return Ok(story);
                }
                if best.is_none() {
                    best = Some(story);
                    left = left.min(4);
                }
            }
        }
        if let Some(story) = best {
            return Ok(story);
        }
        match about {
            // `mode()` and its like give one result alone and two among others: DuckDB did give both for the same rows
            About::Order => self.tell(
                worlds[0],
                &self.table(self.model),
                Some((self.model, self.table_in(self.model, Mode::Turned))),
                about,
                needs,
            ),
            _ => Err("what goes wrong among many databases does not go wrong in one alone".into()),
        }
    }

    /// Some of the databases and of the runs, drawn by lot.
    fn samples(&mut self, options: &Options) -> Res<Samples> {
        let shaky = self.unsteady(self.model)?;
        let own = |t: &usize| {
            self.project.tests[*t].node == Some(self.model) && self.project.tests[*t].reads.iter().all(|r| self.inside(*r))
        };
        let mut failing: Vec<(usize, HashSet<u32>)> = vec![];
        for t in (0..self.project.tests.len()).filter(own).collect::<Vec<_>>() {
            failing.push((t, self.failing(t)?.into_iter().collect()));
        }
        let (mut luck, steady) = (Luck(3), self.fine().filter(|w| !shaky.contains(w)).collect::<Vec<u32>>());
        let mut databases = vec![];
        for _ in 0..options.samples.min(steady.len()) {
            let w = steady[luck.pick(steady.len())];
            // two orders of the rows can agree by luck where a third would not, and nobody knows which one dbt takes
            if !shaky.is_empty() && !self.settled(w)? {
                continue;
            }
            let result = self.rows(self.model, &self.table(self.model), w, u32::MAX as usize)?;
            databases.push(Database {
                tables: self.grids(w),
                result,
                fails: failing.iter().filter(|f| f.1.contains(&w)).map(|f| f.0).collect(),
            });
        }
        let runs = match self.project.nodes[self.model].again.as_ref() {
            Some(Ok(again)) => self.replays(again, options.samples)?,
            _ => vec![],
        };
        let left = self.ignored.iter().map(|t| t.0).collect();
        Ok(Samples { day: self.when.clock.today, databases, runs, left })
    }
}
