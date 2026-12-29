//! sin: a model checker for dbt projects.
mod branches;
mod check;
mod clickhouse;
mod crowd;
mod days;
mod doubt;
mod edges;
mod engine;
mod fields;
mod lab;
mod late;
mod mutate;
mod needs;
mod orders;
mod origin;
mod project;
mod rare;
mod regex;
mod report;
mod runs;
mod seconds;
mod space;
mod sql;
mod story;
mod together;
mod tree;
mod values;

use engine::{Engine, Res, roomy};
use lab::Options;
use project::{Node, Project, Weight};
use std::collections::{HashMap, HashSet};
use std::io::IsTerminal;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const HELP: &str = "\
sin runs the SQL of a dbt project on tens of thousands of small databases, all that are a few steps away from an ordinary day.

  sin check [MODEL...]       which promises break, and what it takes to break them
  sin same MODEL OTHER       do two models give the same rows?
  sin mutate [MODEL...]      which mistakes in the SQL would no test notice?
  sin sql [MODEL...]         the SQL that it runs in DuckDB, which is a translation if the project is on ClickHouse

  --against DIR   check: only what is different from another target directory, and what that moves in the models behind it
  --only LIST     with --against: the change is meant to move these, `model` or `model.column`, and nothing else
  --strict        check: what is only open (?) or could not be checked (-) counts as a finding, too
  --yaml          mutate, same: print the databases as unit tests of dbt
  --json          print the result for a program
  --samples N     with --json: hand out N databases and runs of each model in full, to compute them elsewhere
  --target DIR    where dbt put manifest.json and catalog.json (default: target)
  --states N      about so many databases for each model (default: 60000)
  --steps N       steps away from an ordinary day (default: 6)
  --seconds N     time for each model, as a rule (default: 10)
  --jobs N        models at the same time (default: 4)
  --version       print the version of sin

Exit code: 0 nothing is wrong, 2 something is, or can go wrong since a change, 1 it could not run or could check nothing.";

fn main() -> ExitCode {
    let done =
        roomy().spawn(run).map_err(|e| e.to_string()).and_then(|all| all.join().unwrap_or_else(|panic| resume_unwind(panic)));
    done.unwrap_or_else(|e| {
        eprintln!("{e}");
        ExitCode::from(1)
    })
}

struct Args {
    names: Vec<String>,
    given: HashMap<String, String>,
    flags: Vec<String>,
}

impl Args {
    fn read() -> Res<Args> {
        let (mut args, mut rest) = (Args { names: vec![], given: HashMap::new(), flags: vec![] }, std::env::args().skip(1));
        while let Some(arg) = rest.next() {
            match arg.as_str() {
                "--json" | "--yaml" | "--strict" | "--help" | "-h" | "--version" => {
                    args.flags.push(arg.trim_start_matches('-').to_string())
                }
                "--against" | "--only" | "--target" | "--states" | "--steps" | "--seconds" | "--jobs" | "--samples" => {
                    drop(args.given.insert(arg[2..].to_string(), rest.next().ok_or_else(|| format!("{arg} needs a value"))?));
                }
                _ if arg.starts_with('-') => return Err(format!("unknown option {arg}\n\n{HELP}")),
                _ => args.names.push(arg),
            }
        }
        Ok(args)
    }

    fn number(&self, key: &str, usual: usize) -> Res<usize> {
        self.given.get(key).map_or(Ok(usual), |v| v.parse().map_err(|_| format!("--{key} needs a number, not {v}")))
    }

    fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }
}

fn run() -> Res<ExitCode> {
    let mut args = Args::read()?;
    if args.has("version") {
        println!("sin {}", env!("CARGO_PKG_VERSION"));
        return Ok(ExitCode::SUCCESS);
    }
    if args.names.is_empty() || args.has("help") || args.has("h") {
        println!("{HELP}");
        return Ok(ExitCode::from(u8::from(args.names.is_empty() && args.flags.is_empty())));
    }
    let command = args.names.remove(0);
    let states = args.number("states", if command == "mutate" { 12_000 } else { 60_000 })?.max(1);
    if args.given.contains_key("only") && !args.given.contains_key("against") {
        return Err("--only needs --against: it says what a change is meant to move".into());
    }
    let seconds = args.number("seconds", 10)?.clamp(1, 10_000) as u32;
    engine::LONG.fetch_max(6 * u64::from(seconds), Ordering::Relaxed);
    let only = args.given.get("only").map(|list| list.split(',').map(|name| name.trim().to_ascii_lowercase()).collect());
    let options = Options {
        only,
        states,
        steps: args.number("steps", 6)?.min(20) as u8,
        budget: Duration::from_secs(seconds.into()),
        second: Duration::from_millis(100) * seconds,
        samples: args.number("samples", 0)?,
        every: false,
    };
    let mut project = Project::read(Path::new(args.given.get("target").map_or("target", String::as_str)))?;
    let (mut wanted, mut beside) = (vec![], vec![]);
    for name in &args.names {
        // without a version, the name stands for all of them
        let known =
            |n: &usize| project.nodes[*n].own && (project.nodes[*n].name == *name || project.nodes[*n].versioned().0 == name);
        let found: Vec<usize> = (0..project.nodes.len()).filter(known).collect();
        if found.is_empty() && !project.copied.contains(name) {
            return Err(format!("there is no model {name} in the project"));
        }
        wanted.extend(found);
    }
    let copied = project.copied.iter().filter(|name| args.names.is_empty() || args.names.contains(name));
    let copied: Vec<&str> = copied.map(String::as_str).collect();
    if !copied.is_empty() && !args.given.contains_key("against") {
        let (are, their, them) = if copied.len() == 1 { ("is", "its", "it") } else { ("are", "their", "them") };
        let what = format!("{} {are} ephemeral: {their} SQL is checked in the models that read {them}", copied.join(", "));
        if wanted.is_empty() && !args.names.is_empty() {
            return Err(what);
        }
        beside.push((Weight::Note, what));
    }
    if command == "check" && args.names.is_empty() && !args.given.contains_key("against") {
        beside.extend(project.strays.iter().map(|what| (Weight::Missed, what.clone())));
    }
    let mut seen = HashSet::new();
    wanted.retain(|n| seen.insert(*n));
    if wanted.is_empty() {
        wanted = project.order().into_iter().filter(|n| project.nodes[*n].own).collect();
    }
    let paint = report::Paint(std::io::stdout().is_terminal());
    if command == "sql" {
        let models = || wanted.iter().map(|n| &project.nodes[*n]);
        if args.has("json") {
            println!("{}", serde_json::json!({"models": models().map(report::sql).collect::<Vec<_>>()}));
        } else {
            models().for_each(|node| println!("{}", report::script(node, &paint)));
        }
        return Ok(ExitCode::SUCCESS);
    }
    let jobs = args.number("jobs", 4)?;
    let began = Instant::now();
    let (asked, mut quiet) = (!args.names.is_empty(), vec![]);
    drop(Engine::start()?);
    let found = match command.as_str() {
        "check" => {
            let (mut pairs, mut touched, mut bared, mut old) = (vec![], wanted.clone(), vec![], None);
            if let Some(dir) = args.given.get("against") {
                let before = Project::read(Path::new(dir))?;
                let change = project.compare(&before);
                (pairs, touched, bared) = (change.pairs, change.touched, change.bared);
                beside.extend(change.beside);
                beside.extend(change.gone.into_iter().map(|name| {
                    let meant = options.only.as_ref().is_none_or(|only| only.contains(&name.to_ascii_lowercase()));
                    let (weight, more) = if meant { (Weight::Note, "") } else { (Weight::Wrong, ", and nobody said so") };
                    (weight, format!("the model {name} is gone{more}"))
                }));
                options.only.iter().flatten().try_for_each(|name| known(&project, &before, name))?;
                wanted.retain(|n| asked || touched.contains(n) || bared.contains(n));
                project.adopt(&wanted, &pairs);
                old = Some(before);
            }
            let found = each(&wanted, jobs, |engine, node| {
                let mut report = check::check(engine, &project, node, pairs.iter().find(|p| p.0 == node).map(|p| p.1), &options)?;
                // what a test kept away from this model may break it now. Whether it did before, the earlier project says. It also knows what a
                // model with a new test had for questions before.
                let open = report::findings(&project, &report) != (0, 0) || report.claims.iter().any(|c| c.old);
                let then = |old: &Project| old.nodes.iter().position(|n| n.id == project.nodes[node].id);
                let bare = bared.contains(&node);
                let other = open && (bare || !pairs.iter().any(|p| p.0 == node));
                if let Some((old, then)) = old.as_ref().filter(|_| other).and_then(|old| Some((old, then(old)?)))
                    && let Ok(before) = check::check(engine, old, then, None, &options)
                {
                    report.compare(&project, &before, old);
                    report.since = bare;
                }
                Ok(report)
            });
            // a model that nobody touched, and in which nothing new goes wrong, is worth no word
            let same = |report: &Res<check::Report>| report.as_ref().is_ok_and(|r| report::findings(&project, r) == (0, 0));
            quiet.extend(found.iter().filter(|(node, report)| !asked && !touched.contains(node) && same(report)).map(|f| f.0));
            found
        }
        "same" => {
            let [node, other] = wanted[..] else {
                let hidden = copied.first().filter(|_| !args.names.is_empty());
                let why = hidden.map(|name| format!(", and {name} is ephemeral: make it a view to compare it"));
                return Err(format!("sin same needs two models{}", why.unwrap_or_default()));
            };
            let [one, two] = [node, other].map(|n| &project.nodes[n].name);
            beside.extend(project.apart(node, other, |file| format!("{one} and {two} read {file} with other options each")));
            let found = each(&[node], 1, |engine, node| check::same(engine, &project, node, other, &options));
            if let Some(report) = found[0].1.as_ref().ok().filter(|_| args.has("yaml")) {
                print!("{}", report::question(&project, node, other, report));
                return Ok(ExitCode::from(if report::findings(&project, report) == (0, 0) { 0 } else { 2 }));
            }
            found
        }
        "mutate" => {
            let surveys = each(&wanted, jobs, |engine, node| mutate::survey(engine, &project, node, &options, 80));
            let silent: usize = surveys.iter().filter_map(|(_, s)| Some(s.as_ref().ok()?.silent.len())).sum();
            let code = match silent {
                0 if !surveys.is_empty() && surveys.iter().all(|(_, s)| s.is_err()) => 1,
                0 => 0,
                _ => 2,
            };
            if args.has("json") {
                let models: Vec<_> =
                    surveys.iter().filter_map(|(n, s)| Some(report::planted(&project, *n, s.as_ref().ok()?))).collect();
                println!("{}", serde_json::json!({"models": models, "not_checked": missed(&project, &surveys)}));
                return Ok(ExitCode::from(code));
            }
            let done = surveys.iter().filter_map(|(node, survey)| Some((*node, survey.as_ref().ok()?)));
            if args.has("yaml") {
                print!("{}", report::units(&project, &done.collect::<Vec<_>>()));
            } else {
                done.for_each(|(node, survey)| print!("{}", report::survey(&project, node, survey, &paint)));
            }
            for (node, survey) in &surveys {
                if let Err(e) = survey {
                    eprintln!("{}  not checked: {e}\n", paint.head(&project.nodes[*node].name));
                }
            }
            eprintln!(
                "{}, {:.1} s: {} that nobody would notice",
                report::many(surveys.len(), "model"),
                began.elapsed().as_secs_f64(),
                report::many(silent, "mistake")
            );
            return Ok(ExitCode::from(code));
        }
        _ => return Err(format!("unknown command {command}\n\n{HELP}")),
    };
    let reports: Vec<_> = found.iter().filter_map(|(_, r)| r.as_ref().ok()).collect();
    let (wrong, open) =
        reports.iter().map(|r| report::findings(&project, r)).fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
    let [gone, more, unseen] =
        [Weight::Wrong, Weight::Open, Weight::Missed].map(|weight| beside.iter().filter(|b| b.0 == weight).count());
    let (wrong, open) = (wrong + gone, open + more);
    let mut failed = missed(&project, &found);
    let whole = failed.len();
    for report in &reports {
        let model = &project.nodes[report.node].name;
        failed.extend(
            report::unchecked(&project, report)
                .into_iter()
                .map(|(what, why)| serde_json::json!({"model": model, "what": what, "why": why})),
        );
    }
    let seconds = began.elapsed().as_secs_f64();
    if args.has("json") {
        let models: Vec<_> = reports.iter().map(|r| report::data(&project, r)).collect();
        println!(
            "{}",
            serde_json::json!({
                "models": models,
                "not_checked": failed,
                "beside": beside.iter().map(report::aside).collect::<Vec<_>>(),
                "wrong": wrong,
                "open": open,
                "seconds": seconds,
            })
        );
    } else {
        for (node, result) in found.iter().filter(|f| !quiet.contains(&f.0)) {
            match result {
                Ok(report) => println!("{}", report::model(&project, report, &paint)),
                Err(e) => println!("{}  not checked: {e}\n", paint.head(&project.nodes[*node].name)),
            }
        }
        beside.iter().for_each(|line| println!("{}", paint.beside(line)));
        let states: usize = reports.iter().map(|r| r.states).sum();
        let [models, databases] = [(wanted.len(), "model"), (states, "database")].map(|(n, what)| report::many(n, what));
        let models = if quiet.is_empty() { models } else { format!("{models}, {} of them as before the change", quiet.len()) };
        let end = match (command.as_str(), whole, open) {
            ("same", 1, _) => "not compared".to_string(),
            ("same", _, 0) => "no difference".to_string(),
            ("same", ..) => "they differ".to_string(),
            _ => format!("{wrong} wrong, {open} open, {} not checked", failed.len() + unseen),
        };
        println!("{models}, {databases}, {seconds:.1} s: {end}");
    }
    let strict = args.has("strict") && open + failed.len() + unseen > 0 || command == "same" && open > 0;
    let worse = reports.iter().any(|r| report::worse(&project, r)) || more > 0;
    Ok(ExitCode::from(match whole {
        _ if wrong > 0 || worse => 2,
        n if n > 0 && n == found.len() => 1,
        _ if strict => 2,
        _ => 0,
    }))
}

/// Is this a model, or a column of one, before a change or after it?
fn known(project: &Project, before: &Project, name: &str) -> Res<()> {
    let all = || project.nodes.iter().chain(&before.nodes).filter(|n| n.own);
    let whole = |n: &&Node| n.name.eq_ignore_ascii_case(name);
    if all().any(|n| whole(&n)) {
        return Ok(());
    }
    let (model, column) = name.rsplit_once('.').unwrap_or((name, ""));
    let models: Vec<&Node> = all().filter(|n| n.name.eq_ignore_ascii_case(model)).collect();
    let there = |n: &&Node| n.columns.as_ref().map_or(true, |all| all.iter().any(|c| c.name.eq_ignore_ascii_case(column)));
    match models[..] {
        [] => Err(format!("--only: there is no model {model} in the project")),
        _ if column.is_empty() || models.iter().any(there) => Ok(()),
        _ => Err(format!("--only: {model} has no column {column}")),
    }
}

/// The models that could not be checked, and why.
fn missed<T>(project: &Project, found: &[(usize, Res<T>)]) -> Vec<serde_json::Value> {
    found
        .iter()
        .filter_map(|(n, r)| Some(serde_json::json!({"model": project.nodes[*n].name, "what": null, "why": r.as_ref().err()?})))
        .collect()
}

/// Works on the models, several at a time, each with an engine of its own.
fn each<T: Send>(nodes: &[usize], jobs: usize, work: impl Fn(&mut Engine, usize) -> Res<T> + Sync) -> Vec<(usize, Res<T>)> {
    let (next, done) = (AtomicUsize::new(0), Mutex::new(vec![]));
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, 16).min(nodes.len()) {
            let room = roomy().spawn_scoped(scope, || {
                let mut engine = Engine::start();
                while let Some(node) = nodes.get(next.fetch_add(1, Ordering::Relaxed)) {
                    // a mistake in sin itself must not cost the answers about all other models
                    let tried = catch_unwind(AssertUnwindSafe(|| work(engine.as_mut().map_err(|e| e.clone())?, *node)));
                    let broken = tried.is_err();
                    let result = tried.unwrap_or_else(|_| {
                        Err("sin itself has failed, and what it said on the way is above. Please report that as a bug".into())
                    });
                    // DuckDB can run out of memory on one model; the next one gets a new process
                    if broken || engine.as_mut().map_or(true, |engine| engine.ask("select 1").is_err()) {
                        engine = Engine::start();
                    }
                    done.lock().unwrap().push((*node, result));
                }
            });
            room.expect("a thread can be started");
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|(n, _)| nodes.iter().position(|m| m == n));
    done
}
