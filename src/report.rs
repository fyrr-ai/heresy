//! Prints what a check found, for people and for programs.
use crate::branches::Place;
use crate::check::{About, Claim, Columns, Doubled, Moved, Report, Verdict};
use crate::engine::Res;
use crate::lab::{Cause, Stop};
use crate::mutate::{Example, Survey};
use crate::needs::Need;
use crate::project::{Node, Project, Promise, Weight};
use crate::runs::{Event, Fate, Loss, Read, Runs, What};
use crate::sql::Clock;
use crate::story::{Grid, ROWS, Story, shown};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fmt::Write;

pub struct Paint(pub bool);

impl Paint {
    fn with(&self, code: &str, text: &str) -> String {
        if self.0 { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_string() }
    }
    fn bad(&self, text: &str) -> String {
        self.with("1;31", text)
    }
    fn good(&self, text: &str) -> String {
        self.with("32", text)
    }
    fn note(&self, text: &str) -> String {
        self.with("33", text)
    }
    fn dim(&self, text: &str) -> String {
        self.with("2", text)
    }
    pub fn head(&self, text: &str) -> String {
        self.with("1", text)
    }
    fn sign(&self, weight: u8) -> String {
        [self.dim("·"), self.note("?"), self.bad("✗")][weight as usize].clone()
    }
    pub fn beside(&self, (weight, what): &(Weight, String)) -> String {
        let sign = match weight {
            Weight::Note => self.dim("·"),
            Weight::Open => self.note("?"),
            Weight::Wrong => self.bad("✗"),
            Weight::Missed => self.note("-"),
        };
        format!("{sign} {what}")
    }
}

fn count(n: usize) -> String {
    let digits = n.to_string();
    digits
        .chars()
        .enumerate()
        .map(|(i, c)| if i > 0 && (digits.len() - i).is_multiple_of(3) { format!(",{c}") } else { c.to_string() })
        .collect()
}

pub fn many(n: usize, thing: &str) -> String {
    format!("{} {thing}{}", count(n), if n == 1 { "" } else { "s" })
}

fn counted(project: &Project, Doubled { columns, tables, at }: &Doubled, [never, often, hint]: [&str; 3]) -> String {
    let names = |nodes: &BTreeSet<usize>| nodes.iter().map(|n| project.nodes[*n].name.as_str()).collect::<Vec<_>>().join(" and ");
    let after = if at.is_empty() { String::new() } else { format!(" after the join in {}", names(at)) };
    let s = if columns.len() == 1 { "s" } else { "" };
    format!("{} {never}count{s} a row of {} {often}{after}{hint}", listed(columns), names(tables))
}

fn title(project: &Project, about: &About) -> String {
    match about {
        About::Test(t) => project.tests[*t].name.clone(),
        About::Order => "the same rows in another order give the same result".into(),
        About::Finite => "every number is finite".into(),
        About::Once(sums) if sums.twice.columns.is_empty() => match &sums.only {
            None => "no sum counts a row twice".into(),
            Some(only) => format!("{} count{} no row twice", listed(only), if only.len() == 1 { "s" } else { "" }),
        },
        About::Once(sums) => counted(project, &sums.twice, ["never ", "twice", ""]),
        About::Looked(one) => {
            counted(project, one, ["", "once for each row that is joined to it", ": right for a price, wrong for a total"])
        }
        About::Several(one) => {
            let hint = ": right for each of them, too much if somebody adds them up";
            counted(project, one, ["", "in several rows of the result", hint])
        }
        About::Unclear(columns) => format!(
            "it is not known what {} add{} up, so a row that counts twice there would not be found",
            listed(columns),
            if columns.len() == 1 { "s" } else { "" }
        ),
        About::Equal(other) => format!("gives the same rows as {}", earlier(project, *other)),
        About::Columns(Columns { new, gone, kinds }) => {
            let list = |sign: &str, names: &[String]| names.iter().map(|n| format!("{sign}{n}")).collect::<Vec<_>>();
            format!("other columns: {}", [list("+", new), list("-", gone), typed(kinds)].concat().join(", "))
        }
        About::Kinds(kinds) => typed(kinds).join(", "),
    }
}

/// Columns that have another type than before.
fn typed(kinds: &[[String; 3]]) -> Vec<String> {
    kinds.iter().map(|[name, now, was]| format!("{name} is {now} instead of {was}")).collect()
}

/// Some columns, but not too many.
fn listed(names: &[String]) -> String {
    match names.get(8..) {
        Some(more) if more.len() > 1 => format!("{} and {} more columns", names[..8].join(", "), more.len()),
        _ => names.join(", "),
    }
}

fn earlier(project: &Project, other: usize) -> &str {
    if project.nodes[other].own { &project.nodes[other].name } else { "before" }
}

/// How two versions differ, and which pieces of the change have nothing to do with it.
fn compared(project: &Project, report: &Report, other: usize, verdict: &Verdict, moved: &Moved, paint: &Paint) -> String {
    let node = report.node;
    // columns that only one of them has are another line
    let some = report.claims.iter().any(|c| matches!(&c.about, About::Columns(c) if !c.new.is_empty() || !c.gone.is_empty()));
    let some = if some { " in the columns that both have" } else { "" };
    let mut out = String::new();
    let than = earlier(project, other);
    let full = if project.nodes[node].again.is_some() { "a full refresh gives " } else { "" };
    match verdict {
        Verdict::Needs(_, story) | Verdict::Broken(story) => {
            let sign = match &moved.surprise {
                None => paint.note("≠"),
                Some(surprise) if surprise.is_empty() => paint.dim("≠"),
                Some(_) if moved.beyond.is_some() => paint.note("?"),
                Some(_) => paint.bad("✗"),
            };
            // what was meant to move is worth no word beside what was not
            let surprise = moved.surprise.as_ref().filter(|s| !s.is_empty());
            let tell_of = |what: &String| surprise.is_none_or(|s| s.contains(what));
            let columns: Vec<String> = moved.columns.iter().filter(|c| tell_of(c)).cloned().collect();
            let what = [
                (!columns.is_empty()).then(|| format!("other values in {}", listed(&columns))),
                (moved.rows && tell_of(&"rows".into())).then(|| "more or fewer rows".to_string()),
                (!moved.mixed.is_empty()).then(|| format!("other combinations of {}", listed(&moved.mixed))),
            ];
            let what = what.into_iter().flatten().collect::<Vec<_>>().join(", ");
            let what = if what.is_empty() { "other rows with the same values" } else { &what };
            let _ = writeln!(
                out,
                "  {sign} {full}{what} than {than}{}\n{}",
                if surprise.is_some() { ", and nobody said so" } else { "" },
                tell(story, paint).trim_end()
            );
            if let Some(n) = moved.beyond {
                let _ = writeln!(out, "      none of {} of the sources led to such contents", many(n, "database"));
            }
            // that a value is never there says no more than the example
            if let Verdict::Needs(needs, _) = verdict
                && !needs.iter().any(|n| matches!(n.1, Promise::Never { .. }))
            {
                let _ = writeln!(out, "      the same if {}", promises(project, needs, 12));
            }
        }
        Verdict::Unreached(needs, n) => {
            let _ = writeln!(
                out,
                "  {} {full}the same rows as {than}{some} in {} of the sources, because\n        {}",
                paint.dim("·"),
                many(*n, "database"),
                promises(project, needs, 8)
            );
        }
        _ => {
            let luck = match moved.loose {
                0 => String::new(),
                n => format!("; in {} of them the order of the rows decides, and they agree for some of the orders", count(n)),
            };
            let all = many(moved.databases, "database");
            let _ = writeln!(out, "  {} {full}the same rows as {than}{some} in {all}{luck}", paint.dim("·"));
        }
    }
    for test in &moved.stopped {
        let (name, sign) = (&project.tests[*test].name, paint.dim("·"));
        let _ = writeln!(out, "  {sign} {name} fails now where it did not before, and then dbt stops before it gets here");
    }
    for piece in &moved.idle {
        let edit = match (piece.old.as_str(), piece.new.as_str()) {
            (old, "") => format!("`{old}` is new"),
            ("", new) => format!("`{new}` is gone"),
            (old, new) => format!("`{old}` instead of `{new}`"),
        };
        let sign = if verdict.fails() { paint.note("?") } else { paint.dim("·") };
        let _ = writeln!(out, "  {sign} line {}: {edit}, and that made no difference in any of them", piece.line);
    }
    out
}

/// A difference between two models as a question: a unit test of dbt that somebody has to complete with one of the two answers.
pub fn question(project: &Project, node: usize, other: usize, report: &Report) -> String {
    let (a, b) = (&project.nodes[node].name, &project.nodes[other].name);
    let mut out = String::new();
    for claim in &report.claims {
        if let About::Columns(Columns { new, gone, kinds }) = &claim.about {
            for (this, that, names) in [(a, b, new), (b, a, gone)].iter().filter(|(.., names)| !names.is_empty()) {
                let _ = writeln!(out, "# {this} has {}, and {that} does not", names.join(", "));
            }
            for [name, ours, theirs] in kinds {
                let _ = writeln!(out, "# {name} is {ours} in {a}, and {theirs} in {b}");
            }
        }
    }
    let Some(moved) = &report.moved else { return out + "# they could not be compared\n" };
    let Some([given, results]) = &moved.shown else {
        let _ = writeln!(out, "# no other difference between {a} and {b} in {}", many(moved.databases, "database"));
        return if out.lines().count() > 1 { out } else { out.replace("no other", "no") };
    };
    if let Some(n) = moved.beyond {
        let _ = writeln!(out, "# none of {} of the sources led to such rows", many(n, "database"));
    }
    if let Some(why) = untestable(project, &project.nodes[node]) {
        let _ = writeln!(out, "# only to read: {why}");
    }
    let _ = writeln!(out, "unit_tests:\n  - name: {}", format!("{a}_or_{b}").replace('.', "_"));
    out += &tested(&project.nodes[node]);
    out += &inputs(project, node, given, &results[0]);
    out += "    # Which answer is right? Take away its `#`.\n";
    for (name, result) in [(a, &results[0]), (b, &results[1])] {
        let _ = writeln!(out, "    # expect: # {name}\n    #   rows:");
        out += &rows(result, result, "    #     ");
    }
    out
}

fn promise(project: &Project, (node, promise): &Need) -> String {
    let name = &project.nodes[*node].name;
    match promise {
        Promise::NotNull { column } => format!("{name}.{column} is never NULL"),
        Promise::Unique { columns, .. } if columns.is_empty() => format!("{name} never has two rows"),
        Promise::Unique { columns, nulls: false } if columns.len() == 1 => format!("{name}.{} is never there twice", columns[0]),
        Promise::Unique { columns, nulls: true } => format!("no two rows of {name} agree in {}", columns.join(", ")),
        Promise::Unique { columns, .. } => format!("no two rows of {name} agree in {}, NULL aside", columns.join(", ")),
        Promise::Accepted { column, values } => format!("{name}.{column} is always one of {}", values.join(", ")),
        Promise::Never { column, values } => {
            let list: Vec<&str> = values.iter().take(3).map(|v| shown(Some(v))).collect();
            format!("{name}.{column} is never {}{}", list.join(" or "), if values.len() > 3 { " or the like" } else { "" })
        }
        Promise::Related { columns, to, fields } => {
            format!("every {} of {name} is in {} as {}", columns.join(" + "), project.nodes[*to].name, fields.join(" + "))
        }
        Promise::Fixed { by, column } => format!("rows of {name} with the same {} have the same {column}", by.join(" and ")),
        Promise::Compared { column, sign, other } => format!("{column} {sign} {other} in every row of {name}"),
        Promise::Joined { to, on, once: None } => {
            format!("every row of {name} finds one in {} where {on}", project.nodes[*to].name)
        }
        Promise::Joined { to, on, once: Some(same) } => {
            let same = if same.is_empty() { String::new() } else { format!(" with the same {}", same.join(" and ")) };
            format!("no row of {name} finds two{same} in {} where {on}", project.nodes[*to].name)
        }
        Promise::Apart { columns, from, fields } => {
            format!("no {} of {name} is in {} as {}", columns.join(" + "), project.nodes[*from].name, fields.join(" + "))
        }
        Promise::Gives { columns, what, .. } => {
            format!("{} of {name} always give{} {what}", columns.join(" and "), if columns.len() == 1 { "s" } else { "" })
        }
        Promise::Filled => format!("{name} is never empty"),
        Promise::Passes => format!("{name} passed the same test"),
    }
}

fn promises(project: &Project, needs: &[Need], pad: usize) -> String {
    // the same `by` once, with everything that goes with it
    let with = |need: &Need| match &need.1 {
        Promise::Fixed { by, .. } => {
            let all = needs.iter().filter(|n| n.0 == need.0).filter_map(|n| {
                if let Promise::Fixed { by: b, column } = &n.1 { (b == by).then_some(column.as_str()) } else { None }
            });
            promise(project, &(need.0, Promise::Fixed { by: by.clone(), column: all.collect::<Vec<_>>().join(", ") }))
        }
        _ => promise(project, need),
    };
    let mut lines: Vec<String> = vec![];
    needs.iter().map(with).for_each(|line| {
        if !lines.contains(&line) {
            lines.push(line)
        }
    });
    if lines.len() > 3 {
        let more = lines.split_off(3).len();
        lines.push(format!("{more} more"));
    }
    lines.join(&format!("\n{:pad$}and ", ""))
}

/// How much does it matter? 2: it is wrong. 1: somebody has to decide whether it can happen. 0: good to know.
fn weight(project: &Project, report: &Report, claim: &Claim) -> u8 {
    let warns = matches!(claim.about, About::Test(t) if !project.tests[t].error);
    match claim.verdict {
        _ if warns || claim.old => 0,
        // a change may be what somebody wanted
        Verdict::Needs(..) | Verdict::Broken(_) if matches!(claim.about, About::Equal(_) | About::Columns(..)) => {
            match (report.moved.as_ref().and_then(|m| m.surprise.as_ref()), &claim.about) {
                (None, _) => 1,
                (Some(surprise), About::Columns(columns)) => 2 * u8::from(columns.names().any(|c| surprise.contains(c))),
                (Some(surprise), _) if surprise.is_empty() => 0,
                _ => 2 - u8::from(report.moved.as_ref().is_some_and(|m| m.beyond.is_some())),
            }
        }
        // nobody promised that ties are broken in the same way each time, or that nothing is divided by zero
        Verdict::Broken(_) if matches!(claim.about, About::Order | About::Finite | About::Once(_)) => 1,
        // what a test in SQL of its own expects of the data is not known, so this may be all that it is there for
        Verdict::Broken(_) if matches!(claim.about, About::Test(t) if project.tests[t].promise.is_none()) => 1,
        // nobody knows whether the models before it can give that, or whether there will ever be so many rows
        Verdict::Broken(_) if report.unsure.is_some() || !report.left.is_empty() => 1,
        Verdict::Broken(ref story) if story.many => 1,
        Verdict::Broken(_) => 2,
        Verdict::Needs(..) => 1,
        _ => 0,
    }
}

fn harm(project: &Project, report: &Report, fate: &Fate) -> u8 {
    let keyed = project.nodes[report.node].again.as_ref().and_then(|a| a.as_ref().ok()).is_some_and(|a| !a.rows().is_empty());
    let one = |what: What| match what.event {
        Event::First => 1, // that a table is still empty is no more than a day in its life
        event if event.sure() => 2,
        Event::Silent => u8::from(keyed), // without a key nobody expects that rows can change
        Event::Gone => 0,
        _ => 1,
    };
    let worst = one(fate.what).min(fate.second.map_or(2, one));
    if fate.loss.is_none() || fate.old == Some(true) {
        0
    } else if fate.needs.is_empty()
        && !fate.vague
        && fate.safe.is_none()
        && report.unsure.is_none()
        && report.left.is_empty()
        && !fate.loss.as_ref().is_some_and(|loss| loss.many)
    {
        worst
    } else {
        worst.min(1)
    }
}

/// What nobody looked at, and why. Each has a line that starts with `-`.
pub fn unchecked(project: &Project, report: &Report) -> Vec<(String, String)> {
    let claims = report.skipped.iter().map(|(about, why)| (title(project, about), why.clone()));
    let left = report.left.iter().map(|t| (project.tests[*t].name.clone(), "no small database passes it".to_string()));
    let unsure = report.unsure.iter().map(|why| ("whether the sources can lead to it".to_string(), why.clone()));
    let runs = report.runs.iter().filter_map(|r| r.as_ref().err()).map(|why| ("later runs".to_string(), why.clone()));
    claims.chain(left).chain(unsure).chain(runs).collect()
}

/// How many things are wrong, and how many are open.
pub fn findings(project: &Project, report: &Report) -> (usize, usize) {
    let claims = report.claims.iter().map(|c| weight(project, report, c));
    let fates = report.runs.iter().flatten().flat_map(|r| r.fates.iter()).map(|f| harm(project, report, f));
    let stop = report.runs.iter().flatten().filter(|r| r.stops.is_some()).map(|_| 2);
    let moves = report.claims.iter().any(|c| matches!(c.about, About::Equal(_)) && c.verdict.fails());
    let idle = report.moved.iter().filter(|_| moves).flat_map(|m| &m.idle).map(|_| 1);
    let all: Vec<u8> = claims.chain(fates).chain(stop).chain(idle).chain(report.stops.iter().map(|_| 1)).collect();
    (all.iter().filter(|w| **w == 2).count(), all.iter().filter(|w| **w == 1).count())
}

/// Does something go wrong that did not before the change?
pub fn worse(project: &Project, report: &Report) -> bool {
    let ours = |c: &&Claim| !matches!(c.about, About::Equal(_) | About::Columns(_));
    let harms = |f: &Fate| f.old == Some(false) && harm(project, report, f) > 0;
    report.since
        && (!report.stops.is_empty()
            || report.claims.iter().filter(ours).any(|c| weight(project, report, c) > 0)
            || report.runs.iter().flatten().flat_map(|r| &r.fates).any(harms))
}

pub fn model(project: &Project, report: &Report, paint: &Paint) -> String {
    let mut out = String::new();
    let within = match report.full {
        0 => String::new(),
        n => format!(
            ", all that are within {} of an ordinary day{}",
            many(n as usize, "step"),
            if report.crowd > report.rows { format!(" and some of up to {} rows", report.crowd) } else { String::new() }
        ),
    };
    let size = match report.rows {
        0 => "reads no data, so it always contains the same".to_string(),
        rows => format!("{} databases of up to {} a table{within}", count(report.states), many(rows, "row")),
    };
    let _ = writeln!(out, "{}  {}", paint.head(&project.nodes[report.node].name), paint.dim(&size));
    let number =
        |f: fn(&Verdict) -> bool| report.claims.iter().filter(|c| matches!(c.about, About::Test(_)) && f(&c.verdict)).count();
    let unreached = report.claims.iter().filter_map(|c| {
        if let (About::Test(_), Verdict::Unreached(needs, n)) = (&c.about, &c.verdict) { Some((needs, *n)) } else { None }
    });
    // the models before this one keep to something that nobody tests
    let kept: Vec<Need> = unreached.clone().flat_map(|(needs, _)| needs.iter().cloned()).collect();
    let because = if kept.is_empty() { String::new() } else { format!(", because\n        {}", promises(project, &kept, 8)) };
    let sources = format!("in {} of the sources{because}", many(unreached.map(|u| u.1).max().unwrap_or(0), "database"));
    let watched = report.claims.iter().filter_map(|c| if let Verdict::Watches(needs) = &c.verdict { Some(needs) } else { None });
    let watched: Vec<Need> = watched.flatten().cloned().collect();
    for (n, [one, some], says) in [
        (number(|v| matches!(v, Verdict::Holds)), ["holds", "hold"], "in all of them".to_string()),
        (
            number(|v| matches!(v, Verdict::Watches(_))),
            ["watches the data, and holds if", "watch the data, and hold if"],
            promises(project, &watched, 8),
        ),
        (number(|v| matches!(v, Verdict::Unreached(..))), ["holds", "hold"], sources),
    ] {
        if n > 0 {
            let _ = writeln!(out, "  {} {} {} {says}", paint.good("✓"), many(n, "test"), if n == 1 { one } else { some });
        }
    }
    if report.claims.iter().any(|c| matches!(c.about, About::Order) && matches!(c.verdict, Verdict::Holds)) {
        let _ = writeln!(out, "  {} the order of the rows matters in none of them", paint.good("✓"));
    }
    if let Some(claim) = report.claims.iter().find(|c| matches!(c.about, About::Once(_)) && matches!(c.verdict, Verdict::Holds)) {
        let _ = writeln!(out, "  {} {} in any of them", paint.good("✓"), title(project, &claim.about));
    }
    for claim in &report.claims {
        if let (About::Equal(other), Some(moved)) = (&claim.about, &report.moved) {
            out += &compared(project, report, *other, &claim.verdict, moved, paint);
            continue;
        }
        let weight = weight(project, report, claim);
        let sign = if weight == 1 && matches!(claim.about, About::Columns(..)) { paint.note("≠") } else { paint.sign(weight) };
        let name = title(project, &claim.about);
        let warns = matches!(claim.about, About::Test(t) if !project.tests[t].error);
        let _ = match &claim.verdict {
            Verdict::Needs(..) | Verdict::Broken(_) if warns => writeln!(out, "  {sign} {name} can fail, but it only warns"),
            Verdict::Needs(..) | Verdict::Broken(_) if claim.old => {
                writeln!(out, "  {sign} {name}: not always, but that was so before the change")
            }
            Verdict::Broken(story) => writeln!(out, "  {sign} {name}\n{}", tell(story, paint).trim_end()),
            Verdict::Needs(needs, story) => {
                let excuse = match needs.len() {
                    0 => "no promise was found that rules this out".to_string(),
                    _ => format!("would hold if {}", promises(project, needs, 16)),
                };
                writeln!(out, "  {sign} {name}\n{}      {excuse}", tell(story, paint))
            }
            Verdict::Holds
                if matches!(claim.about, About::Looked(_) | About::Several(_) | About::Unclear(_) | About::Kinds(_)) =>
            {
                writeln!(out, "  {sign} {name}")
            }
            Verdict::Unreached(_, n) if !matches!(claim.about, About::Test(_)) => {
                writeln!(
                    out,
                    "  {} {name}: not for contents that the models before it never gave, but in {} of the sources",
                    paint.good("✓"),
                    many(*n, "database")
                )
            }
            _ => Ok(()),
        };
        if weight > 0
            && claim.verdict.fails()
            && let About::Once(sums) = &claim.about
            && !sums.also.is_empty()
        {
            let one = if sums.also.len() == 1 { "s" } else { "" };
            let _ = writeln!(out, "      in other databases, {} count{one} a row twice as well", listed(&sums.also));
        }
    }
    for stop in &report.stops {
        let _ = writeln!(out, "  {} the run stops {}", paint.note("?"), stopped(project, stop));
        if let Cause::Other(_, tables) = &stop.cause {
            let width = tables.iter().map(|g| g.name.chars().count()).max().unwrap_or(0);
            tables.iter().for_each(|g| grid(&mut out, " ", g, &g.name, width, paint));
        }
    }
    if !report.strict.is_empty() {
        let example = |value: &String| if value == "a" { String::new() } else { format!(" (such as {})", shown(Some(value))) };
        let columns: Vec<String> = report.strict.iter().map(|(column, value, _)| format!("{column}{}", example(value))).collect();
        let _ =
            writeln!(out, "  {} the run stops at a value that the SQL does not take, in {}", paint.dim("·"), columns.join(", "));
    }
    for (test, n, said) in &report.halted {
        let name = &project.tests[*test].name;
        let _ = writeln!(
            out,
            "  {} {name} stops by itself in {}, which it says nothing about: {said}",
            paint.dim("·"),
            many(*n, "database")
        );
    }
    let line = |place: &Place| {
        let of = if place.node == report.node { String::new() } else { format!(" of {}", project.nodes[place.node].name) };
        format!("line {}{of}: `{}`", place.line, place.text)
    };
    if let [place] = &report.untaken[..] {
        let what = format!("{} makes no difference in any of them", line(place));
        let _ = writeln!(out, "  {} {what}, so a mistake there would not be found", paint.dim("·"));
    } else if let n @ 1.. = report.untaken.len() {
        let what = format!("{} make no difference in any of them", many(n, "condition"));
        let _ = writeln!(out, "  {} {what}, so a mistake there would not be found", paint.dim("·"));
        report.untaken.iter().take(5).for_each(|p| out += &format!("      {}\n", line(p)));
        if n > 5 {
            out += &format!("      and {} more\n", n - 5);
        }
    }
    for (about, why) in &report.skipped {
        let _ = writeln!(
            out,
            "  {} {}: not checked, {}",
            paint.note("-"),
            title(project, about),
            why.lines().next().unwrap_or_default()
        );
    }
    if !report.left.is_empty() {
        let names: Vec<&str> = report.left.iter().map(|t| project.tests[*t].name.as_str()).collect();
        let _ = writeln!(out, "  {} left out, because no small database passes them: {}", paint.note("-"), names.join(", "));
    }
    if let Some(why) = &report.unsure {
        let _ = writeln!(out, "  {} not traced to the sources: {}", paint.note("-"), why.lines().next().unwrap_or_default());
    }
    match &report.runs {
        Some(Ok(runs)) => out += &fates(project, report, runs, paint),
        Some(Err(why)) => {
            let _ =
                writeln!(out, "  {} later runs were not checked: {}", paint.note("-"), why.lines().next().unwrap_or_default());
        }
        None => {}
    }
    out
}

fn stopped(project: &Project, stop: &Stop) -> String {
    match &stop.cause {
        Cause::Values(column, values) => {
            let (few, more) =
                (values.iter().take(3).map(|v| shown(Some(v))).collect::<Vec<_>>().join(" or "), values.len().saturating_sub(3));
            format!(
                "if {column} is {few}{}: {}",
                if more > 0 { format!(" or one of {more} other values") } else { String::new() },
                stop.said
            )
        }
        Cause::Unless(need) => format!("unless {}: {}", promise(project, need), stop.said),
        Cause::Other(n, _) => format!("in {} more: {}", many(*n, "database"), stop.said),
    }
}

fn fates(project: &Project, report: &Report, runs: &Runs, paint: &Paint) -> String {
    let mut out = String::new();
    if let Some(said) = &runs.stops {
        return format!(
            "  {} the next `dbt run` stops, although nothing has happened: {}\n",
            paint.bad("✗"),
            said.lines().next().unwrap_or_default()
        );
    }
    let stamps: Vec<&str> = runs.stamps.iter().map(|s| s.0.as_str()).collect();
    let mut head =
        format!("{} times something happens between two runs. Is the table then what a full refresh gives", count(runs.tried));
    if !stamps.is_empty() {
        head += &format!(", but for {}, the time of the run", stamps.join(", "));
    }
    if !runs.trusted.is_empty() {
        head += &format!(", as long as {} {} too", runs.trusted.join(", "), if runs.trusted.len() == 1 { "is" } else { "are" });
    }
    head += "?";
    let _ = writeln!(out, "  {}", paint.dim(&head));
    // the worst one is told in full, the others are a line each
    let worst = (0..runs.fates.len())
        .filter(|i| harm(project, report, &runs.fates[*i]) > 0)
        .max_by_key(|i| (harm(project, report, &runs.fates[*i]), std::cmp::Reverse(*i)));
    for (i, fate) in runs.fates.iter().enumerate() {
        let Some(loss) = &fate.loss else {
            // what does no harm in several tables is one line
            let least = |f: &Fate| since(f.what, runs);
            let same = |f: &&Fate| {
                let alike = f.loss.is_none() && f.what.event == fate.what.event && f.second == fate.second;
                alike && f.old == fate.old && least(f) == least(fate)
            };
            if !runs.fates[..i].iter().any(|f| same(&f)) {
                let tables: Vec<u8> = runs.fates.iter().filter(same).map(|f| f.what.table).collect();
                let old = if fate.old == Some(true) { ", which did harm before the change" } else { "" };
                let _ = writeln!(out, "    {} {}{old}", paint.good("✓"), happened(fate.what.event, &tables, runs, false));
            }
            continue;
        };
        let one = |w: What| happened(w.event, &[w.table], runs, loss.batch);
        let name = match fate.second {
            Some(second) if second == fate.what => format!("{}, and another one", one(second)),
            Some(second) => format!("{}, and {}", one(fate.what), one(second)),
            None if loss.many && !loss.batch => format!("{}, where many are", one(fate.what)),
            None => one(fate.what) + &before(fate, runs),
        };
        let by = |(seconds, more): (f64, bool)| {
            let far = if more { format!("more than {}", span(seconds)) } else { format!("{} or more", span(seconds)) };
            if fate.late() { format!("by {far}") } else { format!("{far} apart") }
        };
        let noon = if runs.days && fate.safe.is_some() { ", with a run at noon every day" } else { "" };
        let safe = fate
            .safe
            .map_or(String::new(), |safe| if fate.late() { format!(" {}{noon}", by(safe)) } else { format!(", {}", by(safe)) });
        let old = match (fate.old, fate.was) {
            (Some(false), Some(was)) => format!(", which was so only {} before the change", by(was)),
            (Some(true), _) => ", as before the change".to_string(),
            (Some(false), _) if fate.more => ", in more cases than before the change".to_string(),
            (Some(false), _) => ", which was not so before the change".to_string(),
            _ => String::new(),
        };
        let _ = writeln!(out, "    {} {name}{safe}: {}{old}", paint.sign(harm(project, report, fate)), effect(loss));
        if worst == Some(i) {
            out += &lost(loss, paint);
        }
        if !fate.needs.is_empty() {
            let _ = writeln!(out, "      would do no harm if {}", promises(project, &fate.needs, 21));
        }
    }
    let reread: Vec<&str> = runs.stamps.iter().filter(|s| s.1).map(|s| s.0.as_str()).collect();
    if !reread.is_empty() {
        let _ = writeln!(
            out,
            "    {} the next run reads {}, so two runs may do what one does not",
            paint.note("·"),
            reread.join(", ")
        );
    }
    out
}

/// What is wrong with the table, in a few words.
fn effect(loss: &Loss) -> String {
    if let Some(said) = &loss.said {
        return format!("the run stops: {}", said.lines().next().unwrap_or_default());
    }
    let (extra, missing) = (loss.table.without(&loss.right), loss.right.without(&loss.table));
    match (extra.len(), missing.len()) {
        (0, _) => "rows are missing".into(),
        (_, 0) if extra.iter().all(|r| loss.right.rows.contains(r)) => "rows are there more than once".into(),
        (_, 0) => "rows stay that should be gone".into(),
        _ => "rows are out of date".into(),
    }
}

/// What happens in one table or in several, or to many rows at once. If the model reads only one table, it is not named.
fn happened(event: Event, tables: &[u8], runs: &Runs, batch: bool) -> String {
    let all: Vec<&Read> = tables.iter().map(|t| &runs.tables[*t as usize]).collect();
    let names: Vec<String> = all.iter().map(|t| t.name.clone()).collect();
    let place = if runs.tables.len() > 1 { format!(" in {}", either(&names)) } else { String::new() };
    let marks: BTreeSet<&str> = all.iter().filter_map(|t| t.mark.as_deref()).collect();
    let mark = if let [mark] = marks.iter().collect::<Vec<_>>()[..] { mark } else { "date" };
    let row = if batch { "many rows arrive" } else { "a row arrives" };
    match event {
        Event::Nothing => "nothing happens".into(),
        Event::Day => "a day goes by".into(),
        Event::First => format!("the first rows arrive{place}{}", since(What { event, table: tables[0] }, runs)),
        Event::Newer if marks.is_empty() => format!("{row}{place}"),
        Event::Newer => format!("{row}{place} with a newer {mark}"),
        Event::Version => format!("a version ends{place} and the next one starts"),
        Event::Same if all.iter().all(|t| t.versions) => format!("a version starts{place} at the same moment as the newest one"),
        Event::Late if all.iter().all(|t| t.versions) => format!("a version starts{place} earlier than the newest one"),
        Event::Same => format!("{row}{place} with the same {mark} as the newest one"),
        Event::Late if runs.days => format!("{row}{place} later than its {mark}"),
        Event::Late => format!("{row}{place} late"),
        Event::Undated => format!("a row{place} has no {mark}"),
        Event::Changed if marks.is_empty() => format!("a row changes{place}"),
        Event::Changed => format!("a row changes{place} and gets a newer {mark}"),
        Event::Silent => format!("a row changes{place} and gets no newer {mark}"),
        Event::Ended => format!("a version ends{place} and no other one starts"),
        Event::Behind => format!("a row arrives{place} after the rows that need it"),
        Event::Beside => format!("a row changes{place}"),
        Event::Gone => format!("a row{place} is deleted"),
    }
}

/// Which first rows count, if the SQL says so itself, as in `coalesce(max(day), '2020-01-01')`.
fn since(what: What, runs: &Runs) -> String {
    let table = runs.tables.get(what.table as usize).filter(|_| what.event == Event::First);
    let Some((mark, least)) = table.and_then(|t| t.mark.as_ref().zip(t.least.as_ref())) else { return String::new() };
    format!(" ({mark} {} {least})", if least.parse::<f64>().is_ok() { "above" } else { "after" })
}

/// What it was before a change of the column by which the model goes.
fn before(fate: &Fate, runs: &Runs) -> String {
    let then = fate.then.filter(|_| fate.what.event != Event::First);
    let (Some(then), Some(mark)) = (then, &runs.tables[fate.what.table as usize].was) else { return String::new() };
    let mark = match then {
        Event::Same => format!("the same {mark} as the newest one"),
        Event::Late => format!("an older {mark} than the newest one"),
        Event::Silent => format!("no newer {mark}"),
        Event::Undated => format!("no {mark}"),
        _ => format!("a newer {mark}"),
    };
    let with = if [Event::Changed, Event::Silent].contains(&fate.what.event) { "but" } else { "but with" };
    format!(", {with} {mark}")
}

/// `a, b or c`
fn either(names: &[String]) -> String {
    match names {
        [all @ .., last] if !all.is_empty() => format!("{} or {last}", all.join(", ")),
        _ => names.concat(),
    }
}

/// Seconds as people say them.
fn span(seconds: f64) -> String {
    let units = [(86_400.0, "day"), (3600.0, "hour"), (60.0, "minute")];
    let fits = |s: f64| seconds >= s - 1.0;
    // thirty hours are not 1.2 days
    let whole = |s: f64| (seconds + 1.0) % s <= 1.0 && seconds < s * 100.0;
    let unit = units.iter().find(|(s, _)| fits(*s) && whole(*s)).or(units.iter().find(|(s, _)| fits(*s)));
    let (n, unit) = unit.map_or((seconds, "second"), |(s, u)| (seconds / s, *u));
    // a second less than three days is three days
    let n = ((n * 1000.0).round() / 100.0).floor() / 10.0;
    format!("{n} {unit}{}", if n == 1.0 { "" } else { "s" })
}

fn lost(loss: &Loss, paint: &Paint) -> String {
    let mut out = String::new();
    let width = loss.before.iter().chain([&loss.table]).map(|g| g.name.chars().count()).max().unwrap_or(0).max(12);
    loss.before.iter().for_each(|g| grid(&mut out, " ", g, &g.name, width, paint));
    let events = loss.events.join(", then ");
    let _ = if let Some(Clock { yesterday, today }) = loss.days {
        writeln!(out, "      dbt run at noon of {yesterday}, then {events}, dbt run at noon of {today}")
    } else {
        writeln!(out, "      dbt run, then {events}, dbt run")
    };
    both(&mut out, (&loss.table, &loss.table.name), (&loss.right, "full refresh"), width, paint);
    if loss.other.is_some() {
        out += LUCK;
    }
    out
}

const LUCK: &str = "      another order of these rows gives another table\n";

fn tell(story: &Story, paint: &Paint) -> String {
    let mut out = String::new();
    let steps = if story.steps.is_empty() {
        "on an ordinary day".to_string()
    } else {
        format!("an ordinary day, then {}", story.steps.join(", then "))
    };
    let _ = writeln!(out, "      {steps}");
    let width = story.end.iter().chain([&story.result]).chain(&story.other).map(|g| g.name.chars().count()).max().unwrap_or(0);
    story.end.iter().for_each(|g| grid(&mut out, " ", g, &g.name, width, paint));
    match &story.other {
        Some(other) if !story.luck => both(&mut out, (&story.result, &story.result.name), (other, &other.name), width, paint),
        _ => grid(&mut out, "→", &story.result, &story.result.name, width, paint),
    }
    if story.luck {
        out += LUCK;
    }
    if story.parts {
        out += "      the second time the last part of the `union all` came first\n";
    }
    out
}

/// Two results that should be the same: the rows in which they differ, and how many they share.
fn both(out: &mut String, a: (&Grid, &str), b: (&Grid, &str), width: usize, paint: &Paint) {
    let shared = a.0.rows.len() - a.0.without(b.0).len();
    let few = a.0.rows.len().max(b.0.rows.len()) <= 6;
    for (one, name, other) in [(a.0, a.1, b.0), (b.0, b.1, a.0)] {
        let rows = if few { one.rows.clone() } else { one.without(other).into_iter().cloned().collect() };
        grid(
            out,
            "→",
            &Grid { name: String::new(), columns: one.columns.clone(), rows, aside: one.aside.clone() },
            name,
            width,
            paint,
        );
    }
    if !few && shared > 0 {
        let _ = writeln!(out, "        {:width$}  {}", "", paint.dim(&format!("and {} that they share", many(shared, "row"))));
    }
}

fn grid(out: &mut String, sign: &str, grid: &Grid, name: &str, width: usize, paint: &Paint) {
    // of many rows the first ones, among them those that it is about, and the last ones
    const FIRST: usize = ROWS - 3;
    let left = grid.rows.len().saturating_sub(ROWS);
    for (i, row) in grid.rows.iter().enumerate().filter(|(i, _)| *i < FIRST || *i >= FIRST + left) {
        if left > 0 && i == FIRST + left {
            let _ = writeln!(out, "        {:width$}  {}", "", paint.dim(&format!("and {} more", many(left, "row"))));
        }
        let cells = grid.columns.iter().zip(row).enumerate().filter(|(c, ((_, matters), _))| *matters && !grid.aside.contains(c));
        let mut cells: Vec<String> = cells.map(|(_, ((c, _), v))| format!("{} {}", paint.dim(c), shown(v.as_deref()))).collect();
        cells.extend((!grid.aside.is_empty()).then(|| paint.dim("…")));
        let _ = writeln!(out, "      {sign} {:width$}  {}", if i == 0 { name } else { "" }, cells.join("  "));
    }
    if grid.rows.is_empty() {
        let _ = writeln!(out, "      {sign} {name:width$}  {}", paint.dim("no rows"));
    }
}

/// The mistakes that nobody would notice, and the few databases that show them all.
pub fn survey(project: &Project, node: usize, survey: &Survey, paint: &Paint) -> String {
    let mut out = String::new();
    let total = survey.noticed.len() + survey.partly.len() + survey.silent.len();
    let _ = writeln!(
        out,
        "{}  {}",
        paint.head(&project.nodes[node].name),
        paint.dim(&format!(
            "{} the result, {} more do not",
            many(total, "planted mistake") + if total == 1 { " changes" } else { " change" },
            survey.same + survey.distant
        ))
    );
    let edits = |list: &[usize], pad: usize| {
        let edit = |m: &usize| {
            let mutant = &survey.mutants[*m];
            let edit = if mutant.new.is_empty() {
                format!("without `{}`", mutant.old)
            } else {
                format!("`{}` instead of `{}`", mutant.new, mutant.old)
            };
            format!("{:pad$}line {}: {edit}\n", "", mutant.line)
        };
        let more = if list.len() > 6 { format!("{:pad$}and {} more\n", "", list.len() - 6) } else { String::new() };
        list.iter().take(6).map(edit).collect::<String>() + &more
    };
    if !survey.noticed.is_empty() {
        let _ = writeln!(out, "  {} your tests notice {}", paint.good("✓"), survey.noticed.len());
    }
    if !survey.partly.is_empty() {
        let _ = writeln!(out, "  {} and most of the time, but not always, {} more", paint.dim("·"), survey.partly.len());
        out += &edits(&survey.partly, 6);
    }
    if survey.distant > 0 {
        let _ = writeln!(
            out,
            "  {} {} would only show for contents that the models before it never gave in {} of the sources",
            paint.dim("·"),
            survey.distant,
            many(survey.databases, "database")
        );
    }
    for (name, why) in &survey.unasked {
        let _ = writeln!(out, "  {} {name}: not asked, {}", paint.note("-"), why.lines().next().unwrap_or_default());
    }
    if let Some(why) = &survey.unsure {
        let _ = writeln!(out, "  {} not traced to the sources: {}", paint.note("-"), why.lines().next().unwrap_or_default());
    }
    if !survey.silent.is_empty() {
        let _ = writeln!(out, "  {} nobody notices {}", paint.note("?"), survey.silent.len());
    }
    for example in &survey.examples {
        let width = example.tables.iter().chain([&example.result]).map(|g| g.name.chars().count()).max().unwrap_or(0);
        let _ = writeln!(out, "    {} of them would show here", example.shows.len());
        example.tables.iter().for_each(|g| grid(&mut out, " ", g, &g.name, width, paint));
        grid(&mut out, "→", &example.result, &example.result.name, width, paint);
        out += &edits(&example.shows, 8);
    }
    out + "\n"
}

/// The databases as unit tests of dbt, under names that the project does not have yet.
pub fn units(project: &Project, surveys: &[(usize, &Survey)]) -> String {
    let (mut tests, mut out) = (0, String::new());
    for (node, survey) in surveys {
        let model = &project.nodes[*node];
        if let Some(why) = untestable(project, model) {
            let _ = writeln!(out, "  # {why}");
            continue;
        }

        let plain = model.name.replace('.', "_");
        let free = (1..).map(|i| format!("{plain}_{i}")).filter(|name| project.units.iter().all(|u| u.name != *name));
        for (example, name) in survey.examples.iter().zip(free) {
            out += &unit_test(project, *node, &name, example);
            tests += 1;
        }
    }
    // dbt does not take a key without a value
    format!("unit_tests:{}\n{out}", if tests == 0 { " []" } else { "" })
}

/// Why no unit test of dbt can be written for a model.
fn untestable(project: &Project, model: &Node) -> Option<String> {
    let file = model.parents.iter().map(|p| &project.nodes[*p]).find(|p| p.id.starts_with("file "));
    let why = match (file, model.copies.first()) {
        (Some(file), _) => format!("reads {}, and a unit test of dbt cannot say what is in a file", file.name),
        (_, Some(copy)) => format!("reads {copy}, which is ephemeral, and a unit test of dbt takes no rows for that, only SQL"),
        _ if model.sql.as_deref().is_ok_and(Clock::asked) => "asks the clock, and a unit test of dbt cannot stop it".into(),
        _ => return None,
    };
    Some(format!("{} {why}", model.name))
}

/// One of the databases as a unit test of dbt. The expected rows are what the model returns today, so somebody has to read them.
fn unit_test(project: &Project, node: usize, called: &str, example: &Example) -> String {
    let luck = "  # another order of these rows gives another result, so this can fail although nobody has changed the model\n";
    let head = format!("{}  - name: {called}\n{}", if example.luck { luck } else { "" }, tested(&project.nodes[node]));
    let expect = "    expect: # this is what the model returns today: is it right?\n      rows:\n";
    head + &inputs(project, node, &example.tables, &example.result) + expect + &rows(&example.result, &example.result, "        ")
}

/// The model that a unit test of dbt is about.
fn tested(node: &Node) -> String {
    let (name, version) = node.versioned();
    format!("    model: {name}\n") + &version.map_or(String::new(), |v| format!("    versions: {{include: [{v}]}}\n"))
}

/// What a unit test of dbt gives to a model. For an incremental one it has to say which run it is about.
fn inputs(project: &Project, node: usize, tables: &[Grid], result: &Grid) -> String {
    let mut out =
        if project.nodes[node].again.is_some() { "    overrides: {macros: {is_incremental: false}}\n" } else { "" }.to_string();
    out += if tables.is_empty() { "    given: []\n" } else { "    given:\n" };
    for grid in tables {
        let version = project.nodes.iter().find(|n| n.name == grid.name && n.version.is_some()).map(Node::versioned);
        let input = match (version, grid.name.split_once('.')) {
            (Some((name, Some(v))), _) if v.parse::<f64>().is_ok() => format!("ref('{name}', v={v})"),
            (Some((name, Some(v))), _) => format!("ref('{name}', v='{v}')"),
            (_, Some((source, table))) => format!("source('{source}', '{table}')"),
            _ => format!("ref('{}')", grid.name),
        };
        let _ = writeln!(out, "      - input: {input}\n        rows:");
        out += &rows(grid, result, "          ");
    }
    out
}

/// Rows as YAML, with the columns that the model reads and those that the result has as well.
fn rows(grid: &Grid, result: &Grid, indent: &str) -> String {
    let line = |row: &Vec<Option<String>>| {
        let shown =
            grid.columns.iter().zip(row).filter(|(c, _)| c.1 || result.columns.iter().any(|r| r.0.eq_ignore_ascii_case(&c.0)));
        let cells: Vec<String> = shown
            .map(|((c, _), v)| format!("{}: {}", key(c), v.as_ref().map_or("null".into(), |v| json!(v).to_string())))
            .collect();
        format!("{indent}- {{{}}}\n", cells.join(", "))
    };
    if grid.rows.is_empty() { format!("{indent}[]\n") } else { grid.rows.iter().map(line).collect() }
}

/// A name as a key in YAML, where `on` is true and `a:b` is two things.
fn key(name: &str) -> String {
    const TAKEN: [&str; 9] = ["y", "n", "yes", "no", "on", "off", "true", "false", "null"];
    let plain = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !TAKEN.contains(&name.to_ascii_lowercase().as_str());
    if plain { name.to_string() } else { json!(name).to_string() }
}

/// The same as `survey`, for a program.
pub fn planted(project: &Project, node: usize, survey: &Survey) -> Value {
    let all = |list: &[usize]| {
        list.iter()
            .map(|m| &survey.mutants[*m])
            .map(|m| json!({"line": m.line, "now": m.old, "mistake": m.new}))
            .collect::<Vec<_>>()
    };
    let examples = survey.examples.iter().map(
        |e| json!({"tables": e.tables.iter().map(table).collect::<Vec<_>>(), "result": table(&e.result), "shows": all(&e.shows)}),
    );
    json!({
        "model": project.nodes[node].name, "noticed": all(&survey.noticed), "mostly_noticed": all(&survey.partly), "silent": all(&survey.silent),
        "no_difference": survey.same, "never_led_to": survey.distant, "examples": examples.collect::<Vec<_>>(),
        "not_asked": survey.unasked.iter().map(|(test, why)| json!({"test": test, "why": why})).collect::<Vec<_>>(),
        "not_traced": survey.unsure,
    })
}

fn table(grid: &Grid) -> Value {
    let row = |row: &Vec<Option<String>>| {
        Value::Object(
            grid.columns.iter().zip(row).map(|((c, _), v)| (c.clone(), v.clone().map_or(Value::Null, Value::String))).collect(),
        )
    };
    json!({"table": grid.name, "rows": grid.rows.iter().map(row).collect::<Vec<_>>()})
}

const SIGNS: [&str; 3] = ["note", "open", "wrong"];

pub fn aside((weight, what): &(Weight, String)) -> Value {
    let level = match weight {
        Weight::Note => SIGNS[0],
        Weight::Open => SIGNS[1],
        Weight::Wrong => SIGNS[2],
        Weight::Missed => "not checked",
    };
    json!({"what": what, "level": level})
}

/// What DuckDB runs for a model: for a project on ClickHouse that is the translation.
pub fn sql(node: &Node) -> Value {
    let columns = node.columns.iter().flatten().map(|c| json!([c.name, c.kind])).collect::<Vec<_>>();
    let later = node.again.as_ref().map(|again| match again {
        Ok(again) => json!({"strategy": again.strategy, "key": again.key, "sql": again.sql, "not_checked": null}),
        Err(why) => json!({"strategy": null, "key": [], "sql": null, "not_checked": why}),
    });
    let why = node.sql.as_ref().err().or(node.columns.as_ref().err());
    json!({"model": node.name, "columns": columns, "sql": node.sql.as_ref().ok(), "later": later, "not_checked": why})
}

/// The same as a script.
pub fn script(node: &Node, paint: &Paint) -> String {
    let one = |title: String, sql: &Res<String>| match sql {
        Ok(sql) => format!("{}\n{};\n", paint.dim(&format!("-- {title}")), sql.trim()),
        Err(why) => format!("{}\n", paint.dim(&format!("-- {title}: not known, because {why}"))),
    };
    let mut out = one(node.name.clone(), &node.sql);
    if let Some(again) = &node.again {
        let how = again.as_ref().map_or(String::new(), |a| format!(", {} by {}", a.strategy, listed(&a.key)));
        out += &one(format!("{}, a later run{how}", node.name), &again.as_ref().map(|a| a.sql.clone()).map_err(Clone::clone));
    }
    out
}

fn word(event: Event) -> String {
    format!("{event:?}").to_ascii_lowercase()
}

/// The table in which it happens. When nothing happens or a day goes by, there is none.
fn within(what: What, runs: &Runs) -> Option<&str> {
    let idle = matches!(what.event, Event::Nothing | Event::Day);
    (!idle).then(|| runs.tables.get(what.table as usize)).flatten().map(|t| t.name.as_str())
}

pub fn data(project: &Project, report: &Report) -> Value {
    let named = |needs: &[Need]| needs.iter().map(|n| promise(project, n)).collect::<Vec<_>>();
    let claims = report.claims.iter().map(|claim| {
        let (answer, needs, story) = match &claim.verdict {
            Verdict::Holds if matches!(claim.about, About::Unclear(_)) => ("unclear", vec![], None),
            Verdict::Holds => ("holds", vec![], None),
            Verdict::Watches(needs) => ("watches", named(needs), None),
            Verdict::Needs(needs, story) => ("needs", named(needs), Some(story)),
            Verdict::Broken(story) => ("broken", vec![], Some(story)),
            Verdict::Unreached(needs, _) => ("unreached", named(needs), None),
        };
        json!({
            "about": title(project, &claim.about),
            "answer": answer,
            "level": SIGNS[weight(project, report, claim) as usize],
            "before_the_change": claim.old,
            "promises": needs,
            "also": if let About::Once(sums) = &claim.about { &sums.also[..] } else { &[] },
            "example": story.map(|s| json!({
                "steps": s.steps, "tables": s.end.iter().map(table).collect::<Vec<_>>(), "result": table(&s.result), "other": s.other.as_ref().map(table),
            })),
        })
    });
    let grids = |tables: &[Grid]| tables.iter().map(table).collect::<Vec<_>>();
    let samples = report.samples.as_ref().map(|samples| {
        json!({
            "day": samples.day,
            "databases": samples.databases.iter().map(|d| json!({
                "tables": grids(&d.tables), "result": table(&d.result), "fails": d.fails.iter().map(|t| &project.tests[*t].name).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "runs": samples.runs.iter().map(|r| json!({
                "event": word(r.event), "days": r.days,
                "before": grids(&r.before), "after": grids(&r.after), "result": table(&r.table), "full_refresh": table(&r.right),
            })).collect::<Vec<_>>(),
            "left_out": samples.left.iter().map(|t| &project.tests[*t].name).collect::<Vec<_>>(),
        })
    });
    let runs = report.runs.as_ref().map(|runs| match runs {
        Err(why) => json!({"not_checked": why}),
        Ok(runs) => json!({
            "tables": runs.tables.iter().map(|t| json!({
                "table": t.name, "new_rows_by": t.mark, "compared_with": t.mark.as_ref().map(|_| if t.clock { "clock" } else { "table" }),
                "new_rows_by_before_the_change": t.was, "first_rows_after": t.least,
            })).collect::<Vec<_>>(),
            "a_day_apart": runs.days,
            "not_compared": runs.stamps.iter().map(|s| &s.0).collect::<Vec<_>>(),
            "taken_to_be_right": runs.trusted,
            "tried": runs.tried,
            "stops": runs.stops,
            "events": runs.fates.iter().map(|fate| json!({
                "event": word(fate.what.event),
                "table": within(fate.what, runs),
                "and": fate.second.map(|what| word(what.event)),
                "and_in": fate.second.and_then(|what| within(what, runs)),
                "event_before_the_change": fate.then.map(word),
                "many_rows": fate.loss.as_ref().is_some_and(|loss| loss.many),
                "tried": fate.tried,
                "wrong": fate.bad,
                "level": if fate.loss.is_none() { "survives" } else { SIGNS[harm(project, report, fate) as usize] },
                "before_the_change": fate.old,
                "promises": named(&fate.needs),
                "harmless_up_to_seconds": fate.safe.map(|(seconds, more)| if more { seconds } else { seconds - 1.0 }),
                "before_the_change_up_to_seconds": fate.was.map(|(seconds, more)| if more { seconds } else { seconds - 1.0 }),
                "example": fate.loss.as_ref().map(|l| json!({
                    "tables": grids(&l.before), "after": grids(&l.after), "days": l.days.map(|clock| [clock.yesterday, clock.today]),
                    "events": l.events, "stops": l.said,
                    "result": table(&l.table), "other": l.other.as_ref().map(table), "full_refresh": table(&l.right),
                })),
            })).collect::<Vec<_>>(),
        }),
    });
    json!({
        "model": project.nodes[report.node].name,
        "databases": report.states,
        "complete_within_steps": report.full,
        "claims": claims.collect::<Vec<_>>(),
        "stops": report.stops.iter().map(|s| stopped(project, s)).collect::<Vec<_>>(),
        "strict": report.strict.iter().map(|(column, value, said)| json!({"column": column, "value": value, "said": said})).collect::<Vec<_>>(),
        "tests_that_stop": report.halted.iter().map(|(t, n, said)| json!({"test": project.tests[*t].name, "databases": n, "said": said})).collect::<Vec<_>>(),
        "runs": runs,
        "samples": samples,
        "not_checked": report.skipped.iter().map(|(about, why)| json!({"about": title(project, about), "why": why})).collect::<Vec<_>>(),
        "moved": report.moved.as_ref().map(|m| json!({
            "databases": m.databases, "order_decides": m.loose, "columns": m.columns, "rows": m.rows, "together": m.mixed, "unexpected": m.surprise,
            "traced": m.beyond.is_none(),
            "stopped_by": m.stopped.iter().map(|t| &project.tests[*t].name).collect::<Vec<_>>(),
            "no_difference": m.idle.iter().map(|p| json!({"line": p.line, "now": p.old, "before": p.new})).collect::<Vec<_>>(),
        })),
        "without_effect": report.untaken.iter().map(|p| json!({"model": project.nodes[p.node].name, "line": p.line, "now": p.text})).collect::<Vec<_>>(),
        "left_out": report.left.iter().map(|t| &project.tests[*t].name).collect::<Vec<_>>(),
        "not_traced": report.unsure,
    })
}
