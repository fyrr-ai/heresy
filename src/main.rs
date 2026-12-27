mod ast;
mod card;
mod check;
mod contract;
mod db;
mod decide;
mod deploy;
mod engine;
mod first;
mod fault;
mod formula;
mod groups;
mod guard;
mod habit;
mod held;
mod inside;
mod lex;
mod mutate;
mod native;
mod parse;
mod prove;
mod precedent;
mod refresh;
mod review;
mod sentences;
mod show;
mod strict;
mod sql;
mod world;

use fault::Files;
use refresh::Memory;
use sql::Gen;

const USAGE: &str = "\
heresy: every number is defined once, checked, and kept up to date

  sin check [--trust] FILE...              refuse what could be wrong; list what is taken on trust
  sin describe FILE...                     every name with its type, its unit, and how it adds up
  sin contract [TABLE] FILE...             what a table means and why, what must hold, who else is made of it
  sin decisions FILE...                    what the program decides that no row could show to be wrong, and why
  sin test FILE...                         replay the agreed examples
  sin mutate [--rows] FILE...              small mistakes on purpose: which of them would pass?
  sin prove FILE...                        which rules about numbers hold for all data, and which only the data can answer

  sin same OLD... to NEW...                prove that two programs give the same numbers, or show rows on which they do not
  sin review [--db=DB] OLD... to NEW...    what a change does, on the smallest rows and on your numbers
  sin plan OLD... to NEW...                what the change builds again

  sin sql FILE...                          the SQL of every output
  sin promises [--since=TIME] FILE...      what has to be asked of the sources, as queries
  sin deploy [OLD... to] NEW...            a script that builds aside, asks, and only then puts in place

  sin refresh --db=DB FILE...              the runner for tests and trials: bring every table up to date
  sin audit --db=DB FILE...                compare every table with a build from nothing

  --click                 ClickHouse instead of DuckDB; DB is then a folder, not a file
  --now=2026-11-01T08:00  the moment of this run, in UTC
  same:     ends with 0 if that is proven, with 1 if it was only tried or cannot be, with 2 if something is not the same
  refresh:  --seen publishes a new table after somebody looked at it   --accept goes on although something was stopped
            --show prints the SQL   --whole builds everything again
  review:   or OTHER... is another reading   --approve='words' prints examples   --seal=XXXXXXXX must be these consequences

  DUCKDB and CLICKHOUSE say where the two programs are, if they are not on the path.";

/// Whoever writes `--lenint` believes that something is on.
const FLAGS: [&str; 12] = ["--help", "--now=", "--trust", "--rows", "--db=", "--since=", "--show", "--accept", "--whole", "--seen", "--approve=", "--seal="];
/// Old programs, and programs of which nobody asks for reasons: only where HERESY_TESTS is set.
const TESTS: [&str; 3] = ["--lenient", "--unsaid", "--look"];

/// A table has a dot in its name as well: what is no `.each` has to be there.
fn is_program(file: &str) -> bool {
    file.ends_with(".each") || std::path::Path::new(file).is_file()
}

/// For tests: what the reader of SQL finds in files that belong to no program.
fn read_only(files: &[String], d: db::Db) {
    for f in files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        let read = inside::read(&text, d);
        let looks: Vec<_> = read.looks(&[], &text).into_iter().take(inside::MANY).map(|l| serde_json::json!({"sql": l.sql, "safe": l.safe, "at": l.at})).collect();
        println!("{}", serde_json::json!({"file": f, "steps": read.steps.len(), "alone": read.steps.iter().filter(|s| s.alone).count(), "told": read.told(), "numbers": read.numbers().len(), "words": read.words().len(), "fallbacks": read.fallbacks().len(), "looks": looks}));
    }
}

fn main() {
    // a database that finds a broken rule stops reading while we still print. It has said why, so we end as quietly as `cat` does
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        if p.payload().downcast_ref::<String>().is_some_and(|s| s.starts_with("failed printing to stdout")) {
            std::process::exit(141);
        }
        usual(p)
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (flags, words): (Vec<String>, Vec<String>) = args.into_iter().partition(|a| a.starts_with("--"));
    let help = flags.iter().any(|f| f == "--help");
    if help || !words.first().is_some_and(|w| matches!(w.as_str(), "check" | "describe" | "contract" | "decisions" | "sql" | "refresh" | "audit" | "test" | "mutate" | "prove" | "same" | "review" | "plan" | "promises" | "deploy") || w == "inside" && std::env::var_os("HERESY_TESTS").is_some()) {
        println!("{}{USAGE}", words.first().filter(|_| !help).map(|w| format!("there is no command `{w}`\n\n")).unwrap_or_default());
        std::process::exit(i32::from(!help));
    }
    // `--click`; without such a word it is the first one
    let d = db::ALL.into_iter().find(|d| flags.iter().any(|f| f.strip_prefix("--") == Some(d.about().word))).unwrap_or(db::ALL[0]);
    let tests = std::env::var_os("HERESY_TESTS").is_some();
    if tests && words[0] == "inside" {
        return read_only(&words[1..], d);
    }
    if let Some(f) = flags.iter().find(|f| f.strip_prefix("--").and_then(db::named).is_none() && !FLAGS.iter().any(|k| if k.ends_with('=') { f.starts_with(k) } else { f == k }) && !(tests && TESTS.contains(&f.as_str()))) {
        println!("there is no `{f}`; `sin --help` says what there is");
        std::process::exit(1);
    }
    // the time of this run, unless the program names a clock of its own
    let now = flags.iter().find_map(|f| f.strip_prefix("--now=")).map_or_else(world::this_moment, |t| t.replace('T', " "));
    // programs from before the rules about gaps
    let lenient = flags.iter().any(|f| f == "--lenient");
    let unsaid = flags.iter().any(|f| f == "--unsaid");
    let read = |names: &[String]| {
        let text = |n: &String| {
            std::fs::read_to_string(n).unwrap_or_else(|e| {
                println!("cannot read {n}: {e}");
                std::process::exit(1)
            })
        };
        if let Some(other) = names.iter().find(|w| !is_program(w)) {
            println!("there is no file `{other}`; a program is written in files that end in .each");
            std::process::exit(1);
        }
        let files = Files(names.iter().map(|n| (n.clone(), text(n))).collect());
        if files.0.is_empty() {
            println!("which files? A program is written in files that end in .each");
            std::process::exit(1);
        }
        let mut p = parse::parse(&files.0).unwrap_or_else(|f| {
            print!("{}", files.show(&f));
            std::process::exit(1)
        });
        match check::finish(&mut p) {
            Ok(()) => {
                p.now = now.clone();
                p.lenient = lenient;
                p.unsaid = unsaid;
                let engine = d.about().word;
                if let Some((span, other)) = p.engine_calls().into_iter().find(|c| c.1 != engine && !matches!(words[0].as_str(), "check" | "describe" | "contract" | "decisions")) {
                    print!("{}", files.show(&fault::Fault::new(span, format!("this runs on `{engine}`, and here is a function of `{other}`"))));
                    std::process::exit(1);
                }
                (files, p)
            }
            Err(f) => {
                print!("{}", explained(&files, &p, &f));
                std::process::exit(1)
            }
        }
    };
    // `review old files to new files or another reading or ...`, `same these files to those files`
    if matches!(words[0].as_str(), "review" | "same" | "plan") || words[0] == "deploy" && words.iter().any(|w| w == "to") {
        let mut parts: Vec<Vec<String>> = vec![vec![]];
        for w in &words[1..] {
            if w == "to" || w == "or" { parts.push(vec![]) } else { parts.last_mut().expect("one").push(w.clone()) }
        }
        let side = |names: &[String], must: bool| {
            let (files, done) = read(names);
            if must && let Some(f) = check::Checker::new(&done).all().iter().find(|f| !(lenient && matches!(f.rule, Some("gap" | "same-rows")))) {
                print!("{}", explained(&files, &done, f));
                std::process::exit(1);
            }
            let raw = parse::parse(&files.0).expect("read before");
            review::Side { files, raw, done }
        };
        // what goes out obeys every rule; what was there before may be older than some of them
        let obeys = |s: &review::Side| {
            let faults = if lenient { vec![] } else { check::Checker::new(&s.done).strict() };
            if !faults.is_empty() {
                faults.iter().map(|f| explained(&s.files, &s.done, f)).collect::<std::collections::BTreeSet<_>>().iter().for_each(|t| println!("{t}"));
                std::process::exit(1);
            }
        };
        if parts.len() < 2 || parts.iter().any(Vec::is_empty) {
            println!("write `{} old/*.each to new/*.each{}`", words[0], if words[0] == "review" { " or other/*.each" } else { "" });
            std::process::exit(1);
        }
        let (old, new) = (side(&parts[0], true), side(&parts[1], true));
        if words[0] == "deploy" || words[0] == "review" {
            obeys(&new);
        }
        if words[0] == "plan" || words[0] == "deploy" {
            let (mut a, mut b) = (Gen::new(&old.done, d), Gen::new(&new.done, d));
            let (all, change) = deploy::plan(&mut a, &mut b).unwrap_or_else(|f| {
                print!("{}", new.files.show(&f));
                std::process::exit(1)
            });
            if words[0] == "plan" {
                let wide = all.iter().map(|l| l.0.chars().count()).max().unwrap_or(0);
                all.iter().for_each(|(name, fate)| println!("{name:<wide$}  {fate}"));
                return;
            }
            let since = flags.iter().find_map(|f| f.strip_prefix("--since=")).map(|t| t.replace('T', " "));
            match deploy::deploy(&mut Gen::new(&new.done, d), Some(&change), since.as_deref()) {
                Ok(s) => print!("{s}"),
                Err(f) => {
                    print!("{}", new.files.show(&f));
                    std::process::exit(1)
                }
            }
            return;
        }
        if words[0] == "same" {
            match review::same(&old.done, &new.done, d) {
                Ok(s) => {
                    if !s.other.is_empty() {
                        println!("other numbers in {}", s.other.join(", "));
                    }
                    if let Some(c) = &s.card {
                        print!("for example\n{}", c.text("    ", 1, false));
                    }
                    if !s.proven.is_empty() {
                        println!("the same numbers, proven for every database that keeps the promises: {}", s.proven.join(", "));
                    }
                    if !s.open.is_empty() {
                        println!("the same numbers in {} tiny databases, tried and not proven:", review::how_many(&[&old.done, &new.done]));
                        s.open.iter().for_each(|(o, why)| println!("    {o}: {why}"));
                    }
                    s.blind.iter().for_each(|(o, why)| println!("not tried: {o}, because {why}"));
                    s.types.iter().for_each(|t| println!("another type: {t}"));
                    s.shape.iter().for_each(|t| println!("other columns: {t}"));
                    if s.other.is_empty() && s.open.is_empty() && s.blind.is_empty() && s.proven.is_empty() {
                        println!("the same by definition");
                    }
                    if s.passes.weaker() {
                        print!("it is weaker: what stopped before goes through now\n{}", s.passes.text("    "));
                    }
                    if !s.passes.open.is_empty() {
                        println!("said in another way; nothing that it stopped got through in thousands of tiny databases, tried and not proven:");
                        s.passes.open.iter().for_each(|(w, why)| println!("    {w}: {why}"));
                    }
                    // whoever asks from a script: may this pass without a person?
                    let other = !s.other.is_empty() || !s.shape.is_empty() || !s.types.is_empty() || s.passes.weaker();
                    let unsure = !s.open.is_empty() || !s.blind.is_empty() || !s.passes.open.is_empty();
                    std::process::exit(if other { 2 } else { i32::from(unsure) });
                }
                Err(e) => {
                    println!("cannot be tried: {e}");
                    std::process::exit(1)
                }
            }
        }
        let others: Vec<review::Side> = parts[2..].iter().map(|p| side(p, false)).collect();
        if let Err(e) = review::review(&old, &new, &others, d, &flags) {
            println!("{e}");
            std::process::exit(1);
        }
        return;
    }
    // `contract mart.daily shop.each`
    let tables: Vec<&String> = words[1..].iter().filter(|w| words[0] == "contract" && !is_program(w)).collect();
    let (files, mut p) = read(&words[1..].iter().filter(|w| words[0] != "contract" || is_program(w)).cloned().collect::<Vec<_>>());
    let mut checker = check::Checker::new(&p);
    let mut faults: Vec<_> = checker.all().into_iter().filter(|f| !(lenient && matches!(f.rule, Some("gap" | "same-rows")))).collect();
    if !lenient {
        let more = checker.strict();
        let said: Vec<_> = faults.iter().map(|f| f.span).collect();
        faults.extend(more.into_iter().filter(|f| !said.contains(&f.span)));
    }
    let mut said = std::collections::BTreeSet::new();
    for f in &faults {
        let text = explained(&files, &p, f);
        if said.insert(text.clone()) {
            println!("{text}");
        }
    }
    if words[0] == "check" && faults.is_empty() {
        println!("fine: {} kinds of rows, {} numbers, {} outputs", p.entities.len(), p.measures.iter().filter(|m| m.said()).count(), p.outputs.len());
        let trusted = contract::trust(&p);
        if flags.iter().any(|f| f == "--trust") {
            trusted.iter().for_each(|t| println!("  on trust: {}", t.words));
        } else if !trusted.is_empty() {
            println!("{} thing{} no row could ever refute: `--trust` lists them", trusted.len(), if trusted.len() == 1 { "" } else { "s" });
        }
    }
    if words[0] == "check" || !faults.is_empty() {
        std::process::exit(i32::from(!faults.is_empty()));
    }
    if words[0] == "describe" {
        let all = check::Checker::new(&p).describe();
        let wide = |i: usize| all.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
        let (a, b, c) = (wide(0), wide(1), wide(2));
        all.iter().for_each(|[home, name, ty, words]| println!("{}", format!("{home:<a$}  {name:<b$}  {ty:<c$}  {words}").trim_end()));
        return;
    }
    if words[0] == "contract" {
        let raw = parse::parse(&files.0).expect("read before");
        if let Some(n) = tables.iter().find(|n| !p.outputs.iter().any(|o| o.name == ***n)) {
            println!("there is no `{n}`: there are {}", p.outputs.iter().map(|o| o.name.clone()).collect::<Vec<_>>().join(", "));
            std::process::exit(1);
        }
        for o in p.outputs.iter().filter(|o| tables.is_empty() || tables.contains(&&o.name)) {
            println!("{}", contract::contract(&raw, &p, &files, o));
        }
        return;
    }
    if words[0] == "decisions" {
        let mut owner = String::new();
        for d in decide::decisions(&parse::parse(&files.0).expect("read before"), &files) {
            if d.owner != owner {
                println!("{}", d.owner);
                owner = d.owner;
            }
            println!("    {}\n        {}", d.text, if d.why.is_empty() { "nobody says why" } else { &d.why });
        }
        for e in &p.entities {
            let ast::From::Sql { own, .. } = &e.from else { continue };
            let told = inside::read(&own.text(), own.db()).told();
            if !told.is_empty() {
                println!("the text behind {}\n    {}", e.name, told.join("\n    "));
            }
        }
        return;
    }
    if words[0] == "prove" {
        let g = Gen::new(&p, d);
        let Some(mut solver) = prove::Prover::new(vec![&g]) else {
            println!("there is no solver here: install z3, or say where it is with Z3=/path/to/z3");
            std::process::exit(1)
        };
        for c in &p.claims {
            match solver.claim(c) {
                prove::Proof::Proven => println!("holds for every database that keeps the promises: {}\n    it can never fail, so it is no witness for the data", c.text()),
                prove::Proof::Open(why) => println!("only the data can say: {}\n    it is asked at every load, because {why}", c.text()),
            }
        }
        if p.claims.is_empty() {
            println!("there is no rule about numbers: `require revenue = paid by day 'why'` outside of every `each`");
        }
        return;
    }
    if words[0] == "mutate" {
        let (places, all) = mutate::mutants(&parse::parse(&files.0).expect("read before"));
        let fates = mutate::fates(&p, &all, d, lenient);
        print!("{}", mutate::text(places, &all, &fates, flags.iter().any(|f| f == "--rows")));
        return;
    }
    if words[0] == "promises" || words[0] == "deploy" {
        let since = flags.iter().find_map(|f| f.strip_prefix("--since=")).map(|t| t.replace('T', " "));
        let mut g = Gen::new(&p, d);
        match if words[0] == "deploy" { deploy::deploy(&mut g, None, since.as_deref()) } else { deploy::promises(&mut g, since.as_deref()) } {
            Ok(s) => print!("{s}"),
            Err(f) => {
                print!("{}", files.show(&f));
                std::process::exit(1)
            }
        }
        return;
    }
    let db = flags.iter().find_map(|f| f.strip_prefix("--db=")).unwrap_or("shop.duckdb");
    let engine = engine::Engine::on(d, db, false, &p);
    if words[0] == "refresh"
        && let Some((t, c)) = p.clock.clone()
    {
        // one run has one present time, even if the clock moves on meanwhile
        let time = d.clock_text(&sql::q(&c));
        match engine.run(&format!("SELECT {time} AS now FROM {t} WHERE {} IS NOT NULL LIMIT 2;\n", sql::q(&c))) {
            Ok(r) if r.len() == 1 => {
                p.now = r[0]["now"].as_str().unwrap_or_default().to_string();
                p.clock = None;
            }
            Ok(r) => {
                println!("stopped: {t}.{c} is the clock of this program, it must hold one time and holds {}\nnothing was written: the tables still show the state before", if r.is_empty() { "none" } else { "several" });
                std::process::exit(1);
            }
            Err(_) => (), // the source is not as described: said below
        }
    }
    let names = p.sources.iter().map(|s| format!("'{}'", native::without_quotes(&s.name))).collect::<Vec<_>>().join(", ");
    if words[0] == "refresh"
        && let Some(sql) = d.merging(&names)
        && let Ok(rows) = engine.run(&sql)
    {
        for s in &mut p.sources {
            s.merges = rows.iter().any(|r| r["source"] == native::without_quotes(&s.name).as_str());
        }
    }
    let mut g = Gen::new(&p, d);
    if words[0] == "refresh" {
        if let Err(e) = refresh(&mut g, &engine, &files, &flags) {
            println!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if words[0] == "test" {
        let engine = engine::Engine::small(d, &p);
        match precedent::broken(&mut g, &engine) {
            Ok(b) if b.is_empty() => println!("{} examples hold", p.examples.len()),
            Ok(b) => {
                println!("{}", b.join("\n"));
                std::process::exit(2)
            }
            Err(e) => {
                println!("{e}");
                std::process::exit(1)
            }
        }
        return;
    }
    if words[0] == "audit" {
        let engine = engine::Engine::on(d, db, true, &p);
        drop(g);
        match audit(&mut p, &engine, flags.iter().any(|f| f.starts_with("--now="))) {
            Ok(0) => println!("every table equals a full build"),
            Ok(_) => std::process::exit(2),
            Err(e) => {
                println!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    print!("{}", p.session(d.about().word));
    for o in &p.outputs {
        match g.question(&o.question, None) {
            Ok(a) => println!("-- {}\n{}{};\n", o.name, a.sql, d.about().query_end),
            Err(f) => print!("{}", files.show(&f)),
        }
    }
}

/// A fault, and why the definition in which it stands is there.
fn explained(files: &Files, p: &ast::Program, f: &fault::Fault) -> String {
    let why = p.reason(f.span).map(|r| format!("  its reason: {}\n", r.text())).unwrap_or_default();
    files.show(f) + &why
}

fn refresh(g: &mut Gen, engine: &engine::Engine, files: &Files, flags: &[String]) -> Result<(), String> {
    let flag = |n: &str| flags.iter().any(|f| f == n);
    let show = |script: &str| if flag("--show") { println!("{script}") };
    let plan = g.plan().map_err(|f| files.show(&f))?;
    let rows = engine.run(&(guard::shape(g.p, g.d) + &refresh::remember(g.d, true)))?;
    let odd = guard::misfits(g.p, &rows, g.d);
    if !odd.is_empty() {
        return Err(format!("stopped: a source is not as described\n    {}\n{UNTOUCHED}", odd.join("\n    ")));
    }
    let mut m = Memory::read(&rows);
    if m.distrust {
        println!("note: the last refresh did not finish, everything is built again");
        let tables = m.tables();
        m.only(&if tables.is_empty() { vec![] } else { engine.run(&(g.d.columns_of(&tables) + ";\n"))? });
    }
    m.distrust |= flag("--whole");
    let make = |all: Vec<(&str, &str, String)>, else_: &str| {
        for (name, word, sql) in all {
            show(&sql);
            engine.run(&sql).map_err(|e| format!("stopped: the object `{name}` was not {word}\n    {}\n{else_}", engine::first_words(&e)))?;
            println!("{name:<28} {word}");
        }
        Ok::<(), String>(())
    };
    // what is new is decided once: rows that arrive from now on wait for the next run
    let mut arrived = guard::arrived(g, &m, &engine.run(&guard::arrivals(g, &m))?);
    g.news = arrived.news(g, &m);
    make(g.objects(&m, None), UNTOUCHED)?;
    // nobody has read a text of SQL: the engine says what it gives
    let texts = guard::new_texts(g, &plan, &m).map_err(|f| files.show(&f))?;
    if !texts.is_empty() {
        let odd = match engine.run(&guard::told(&texts, g.d)) {
            Ok(rows) => guard::odd_texts(&texts, &rows, g.d),
            Err(all) => {
                // which of them is it?
                let one = texts.iter().find_map(|t| engine.run(&guard::told(std::slice::from_ref(t), g.d)).err().map(|e| (&t.0.name, e)));
                one.map_or(vec![all], |(name, e)| vec![format!("the SQL of `{name}` does not run: {}", engine::first_words(&e))])
            }
        };
        if !odd.is_empty() {
            return Err(format!("stopped: a text of SQL gives something else than its description says\n    {}\n{UNTOUCHED}", odd.join("\n    ")));
        }
        guard::old_versions(g.p, &texts).iter().for_each(|n| println!("note: {n}"));
    }
    for (name, sql) in guard::new_stores(g, &plan, &m).map_err(|f| files.show(&f))? {
        if let Err(e) = engine.run(&sql) {
            _ = engine.run(&format!("DROP TABLE IF EXISTS {}.tried;\n", refresh::HOUSE));
            return Err(format!("stopped: `{name}` cannot be stored like this\n    {}\n{UNTOUCHED}", engine::first_words(&e)));
        }
    }
    let accept = loop {
        g.news = arrived.news(g, &m);
        let checks = guard::checks(g, &plan, &m, &arrived.ends).map_err(|f| files.show(&f))?;
        let (found, lines) = guard::report(&checks, &if checks.is_empty() { vec![] } else { engine.run(&guard::script(&checks))? });
        // old rows of a merging source are gone or new: ask again, about all of its rows
        let behind: Vec<String> = found.iter().filter_map(|c| c.again.clone()).collect();
        arrived.lines.iter().chain(lines.iter().filter(|_| behind.is_empty() || !arrived.behind.is_empty())).for_each(|l| println!("{l}"));
        arrived.lines.clear();
        if !behind.is_empty() && !behind.iter().all(|s| arrived.behind.contains(s)) {
            lines.iter().skip_while(|l| !l.contains("behind the newest")).take(2).for_each(|l| println!("{l}"));
            arrived.behind.extend(behind);
            continue;
        }
        if (arrived.stop || found.iter().any(|c| c.stops)) && !flag("--accept") {
            let note = g.stop(&m, &arrived.ends);
            if !note.is_empty() {
                engine.run(&note)?;
            }
            return Err(UNTOUCHED.into());
        }
        break g.accept(&m, &found.iter().filter_map(|c| c.unit_of.clone()).collect());
    };
    // tables that nobody has read so far: somebody looks at them first
    let new: Vec<&ast::Output> = plan.outs.iter().filter(|o| g.p.outputs.iter().any(|p| p.name == o.o.name) && !m.made.contains_key(&g.house(o))).map(|o| o.o).collect();
    if !new.is_empty() && !g.p.lenient && (!g.p.unsaid || flag("--look")) {
        let script = first::look(g, &new, &|_| None).map_err(|f| files.show(&f))?;
        let says = |rows: &[serde_json::Value]| rows.iter().filter_map(|r| r["says"].as_str().map(str::to_string)).collect::<Vec<String>>();
        let mut lines = says(&engine.run(&script)?);
        // what a text of SQL leaves out: a question that the engine does not take here is left out itself
        let texts: Vec<String> = first::texts(g, &new).map_err(|f| files.show(&f))?.into_iter().map(|t| t.0).collect();
        if !texts.is_empty() {
            match engine.run(&first::in_order(&texts)) {
                Ok(rows) => lines.extend(says(&rows)),
                Err(_) => {
                    let one_by_one: Vec<_> = texts.iter().map(|t| engine.run(&first::in_order(std::slice::from_ref(t)))).collect();
                    let refused = one_by_one.iter().filter(|r| r.is_err()).count();
                    one_by_one.iter().flatten().for_each(|rows| lines.extend(says(rows)));
                    if refused > 0 {
                        lines.push(format!("{refused} of {} questions about what the texts of SQL leave out cannot be asked: the database does not take them", texts.len()));
                    }
                }
            }
        }
        if !flag("--seen") {
            return Err(format!("a first look, before anybody reads this\n  {}\nis that right? Then once more with `--seen`; {UNTOUCHED}", lines.join("\n  ")));
        }
        // whoever says that somebody has looked still hears what there was to see: the program may have changed since then
        println!("a first look, published because of `--seen`\n  {}", lines.join("\n  "));
    }
    let (script, said, due) = g.script(&plan, &m, &arrived.ends, flag("--accept")).map_err(|f| files.show(&f))?;
    show(&script);
    let rows = engine.run(&(script + &accept))?;
    let held = refresh::held(g, &rows);
    if rows.last().is_some_and(|r| r[refresh::HELD] == "stop") {
        return Err(format!("{}{UNTOUCHED}", held.iter().map(|h| format!("stopped: {h}\n")).collect::<String>()));
    }
    held.iter().for_each(|h| println!("accepted: {h}"));
    for r in rows.iter().filter(|r| r["late__"].is_string()) {
        println!("{}", refresh::late_words(r));
    }
    for r in rows.iter().filter(|r| r["made"].is_string()) {
        println!("{:<28} computed {:>8}  changed {:>8}", r["made"].as_str().unwrap_or("?"), r["computed"], r["changed"]);
    }
    make(g.objects(&m, Some(&due)), "all tables are up to date; the next run tries it again")?;
    if !due.is_empty() {
        engine.run(&g.told(&m))?;
    }
    said.iter().for_each(|l| println!("{l}"));
    Ok(())
}

const UNTOUCHED: &str = "nothing was written: the tables still show the state before";

/// Compare what is stored with a build from nothing, for the rows and the time that the last run knew.
fn audit(p: &mut ast::Program, engine: &engine::Engine, now: bool) -> Result<usize, String> {
    let m = Memory::read(&engine.run(&refresh::remember(engine.d, false)).map_err(|_| "nothing was refreshed here yet".to_string())?);
    if let (false, None, Some(t)) = (now, &p.clock, &m.now) {
        p.now = t.clone();
    }
    let mut g = Gen::new(p, engine.d);
    for r in engine.run(&guard::arrivals(&g, &m))? {
        let n = |k: &str| r[k].as_u64().unwrap_or(0);
        let later = (n("before__") + n("at__")).saturating_sub(n("older__") + n("same__"));
        if later > 0 && m.seen.contains_key(r["source__"].as_str().unwrap_or_default()) {
            println!("note: {later} rows of {} arrived after the last refresh, they are left out here", r["source__"].as_str().unwrap_or_default());
        }
    }
    g.news = guard::as_of(&g, &m);
    let mut script = String::new();
    // floats added up in another order differ in their last digits
    let floats: Vec<(String, String)> = check::Checker::of_parts(g.p).describe().into_iter().filter(|r| r[2].starts_with("float")).map(|[o, c, ..]| (o, c)).collect();
    let digits = |c: &str| format!("{} AS {c}", engine.d.digits(c));
    for o in g.p.outputs.iter().filter(|o| o.stored()) {
        let a = g.question(&o.question, None).map_err(|f| f.title)?;
        let names = a.dims.iter().chain(&a.numbers).map(|c| sql::q(c)).collect::<Vec<_>>().join(", ");
        let cols = a.dims.iter().chain(&a.numbers).map(|c| if floats.contains(&(o.name.clone(), c.clone())) { digits(&sql::q(c)) } else { sql::q(c) }).collect::<Vec<_>>().join(", ");
        let fresh = format!("fresh_{}", native::flat_name(&o.name));
        script += &format!("{}\n{};\n", engine.d.temp(&fresh), a.sql);
        // rows that the engine may have thrown away already say nothing
        let only = o.stored.as_ref().filter(|s| s.engine == engine.d.about().word).and_then(|s| engine.d.gone(s)).map(|c| format!(" WHERE NOT ({c})")).unwrap_or_default();
        for (word, one, two) in [("stored, should not be", &o.name, &fresh), ("missing or different", &fresh, &o.name)] {
            let own = |w: &str| sql::ours(w, a.dims.iter().chain(&a.numbers));
            script += &format!("SELECT '{}' AS {}, '{word}' AS {}, * FROM (SELECT {cols} FROM {one}{only} EXCEPT ALL SELECT {cols} FROM {two}{only}) AS d ORDER BY {names} LIMIT 3;\n", o.name, own("audit"), own("what"));
        }
    }
    let rows = engine.run(&script)?;
    for r in &rows {
        println!("{r}");
    }
    Ok(rows.len())
}
