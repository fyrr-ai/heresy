//! Everything is tested from the outside: the real `sin` on whole dbt projects, with real dbt and real DuckDB.
//!
//! `duckdb` has to be on the PATH or in DUCKDB, and a Python with dbt-duckdb, or with dbt 2, in PYTHON (`python3`).
use serde_json::Value;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

const SLIME: &str = "examples/slime";
const ATTIC: &str = "tests/attic";
const KIOSK: &str = "tests/kiosk";
const PATTERNS: &str = "evidence/patterns";
const STRANGERS: &str = "tests/strangers";
const RENTALS: &str = "tests/rentals";

struct Done {
    code: i32,
    out: String,
    err: String,
}

fn run(program: &str, folder: &Path, args: &[&str], env: &[(&str, &str)]) -> Done {
    let mut command = Command::new(program);
    command.args(args).current_dir(folder).env("DBT_SEND_ANONYMOUS_USAGE_STATS", "false").envs(env.iter().copied());
    let done = command.output().unwrap_or_else(|e| panic!("{program}: {e}"));
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    Done { code: done.status.code().unwrap_or(-1), out: text(done.stdout), err: text(done.stderr) }
}

/// Many tests run side by side, so each model gets more time than it would get by itself. Otherwise the answers depend on the machine.
fn sin(folder: &Path, args: &[&str]) -> Done {
    let (command, rest) = args.split_at(args.len().min(1));
    let time: &[&str] = if ["check", "same", "mutate"].iter().any(|c| command == [*c]) { &["--seconds", "60"] } else { &[] };
    run(env!("CARGO_BIN_EXE_sin"), folder, &[command, time, rest].concat(), &[])
}

fn python() -> String {
    std::env::var("PYTHON").unwrap_or("python3".into())
}

/// The dbt beside that Python.
fn dbt(folder: &Path, args: &[&str]) -> Done {
    run(Path::new(&python()).with_file_name("dbt").to_str().unwrap(), folder, &[&["--quiet"], args].concat(), &[])
}

/// Is it dbt 2?
fn two() -> bool {
    static TWO: OnceLock<bool> = OnceLock::new();
    *TWO.get_or_init(|| dbt(Path::new("."), &["--version"]).out.starts_with("dbt 2"))
}

/// What writes catalog.json, and compiles the incremental models once more.
fn describe() -> &'static [&'static str] {
    if two() { &["compile", "--write-catalog"] } else { &["docs", "generate"] }
}

fn json(folder: &Path, args: &[&str]) -> Value {
    let done = sin(folder, &[args, &["--json"]].concat());
    serde_json::from_str(&done.out).unwrap_or_else(|e| panic!("{e}\n{}{}", done.out, done.err))
}

fn list<'v>(value: &'v Value, key: &str) -> &'v [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

/// All files below a folder, but not what dbt has made.
fn files(folder: &Path, below: &Path, found: &mut BTreeMap<PathBuf, String>) {
    for entry in std::fs::read_dir(folder.join(below)).unwrap().map(Result::unwrap) {
        let path = below.join(entry.file_name());
        if entry.path().is_dir() {
            if !["target", "logs"].iter().any(|made| entry.file_name() == *made) {
                files(folder, &path, found);
            }
        } else {
            found.insert(path, std::fs::read_to_string(entry.path()).unwrap());
        }
    }
}

/// The copy of a project that dbt has built and described, as the README says. It is made only once, unless one of its files changes. An edit
/// is a file, what stands there, and what has to stand there instead; if nothing stands there, the file is new.
fn ready(project: &str, edits: &[(&str, &str, &str)]) -> PathBuf {
    static MADE: Mutex<BTreeMap<PathBuf, Arc<OnceLock<()>>>> = Mutex::new(BTreeMap::new());
    let mut all = BTreeMap::new();
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join(project), Path::new(""), &mut all);
    for (file, old, new) in edits {
        let text = all.entry(file.into()).or_default();
        assert!(
            old.is_empty() == text.is_empty() && (old.is_empty() || text.matches(old).count() == 1),
            "{file} does not have `{old}` once"
        );
        *text = if old.is_empty() { new.to_string() } else { text.replace(old, new) };
    }
    let mut hash = DefaultHasher::new();
    (&all, describe()).hash(&mut hash);
    let name = Path::new(project).file_name().unwrap().to_str().unwrap();
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{:016x}", hash.finish()));
    let once = MADE.lock().unwrap().entry(to.clone()).or_default().clone();
    once.get_or_init(|| {
        if to.join("target/full/manifest.json").exists() {
            return;
        }
        let _ = std::fs::remove_dir_all(&to);
        for (file, text) in &all {
            std::fs::create_dir_all(to.join(file).parent().unwrap()).unwrap();
            std::fs::write(to.join(file), text).unwrap();
        }
        for args in [&["build"][..], describe(), &["compile", "--full-refresh", "--target-path", "target/full"]] {
            let done = dbt(&to, args);
            assert!(done.code == 0, "dbt {} in {}\n{}{}", args.join(" "), to.display(), done.out, done.err);
        }
    });
    to
}

/// A project that is ready, for a test that lets dbt work in it.
fn own(name: &str, project: &str, edits: &[(&str, &str, &str)]) -> PathBuf {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
            let to = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&to);
    copy(&ready(project, edits), &to);
    to
}

/// The slime project with some more models, before and after a change in each of them. `@orders` is a table that it has already.
fn before_and_after(models: &[(&str, &str, &str, &str)], more: &[(&str, &str, &str)]) -> [PathBuf; 2] {
    [false, true].map(|changed| {
        let written = |(name, old, new, sql): &(&str, &str, &str, &str)| {
            assert!(sql.contains(old), "{name} does not have `{old}`");
            let mut sql = if changed { sql.replacen(old, new, 1) } else { sql.to_string() };
            for raw in ["customers", "barrels", "parcels", "claims"] {
                sql = sql.replace(&format!("@{raw}"), &format!("{{{{ source('raw', '{raw}') }}}}"));
            }
            for model in models.iter().map(|m| m.0).chain(["orders"]) {
                sql = sql.replace(&format!("@{model}"), &format!("{{{{ ref('{model}') }}}}"));
            }
            (format!("models/{name}.sql"), sql)
        };
        let sql: Vec<(String, String)> = models.iter().map(written).collect();
        ready(
            SLIME,
            &sql.iter().map(|(file, sql)| (file.as_str(), "", sql.as_str())).chain(more.iter().copied()).collect::<Vec<_>>(),
        )
    })
}

/// What sin says about one model.
fn named<'v>(said: &'v Value, model: &str) -> &'v Value {
    list(said, "models").iter().find(|m| m["model"] == model).unwrap_or_else(|| panic!("nothing about {model} in {said}"))
}

fn event<'v>(model: &'v Value, name: &str) -> &'v Value {
    list(&model["runs"], "events")
        .iter()
        .find(|e| e["event"] == name && e["and"].is_null())
        .unwrap_or_else(|| panic!("no {name} in {model}"))
}

/// The blocks of a page that stand behind a mark like this one: `<!-- sin: examples/slime check orders -->`.
fn blocks(page: &str, kind: &str) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(page)).unwrap();
    let mark = format!("<!-- {kind}: ");
    let block = |rest: &str| {
        let (words, rest) =
            rest.split_once(" -->\n```").unwrap_or_else(|| panic!("{page}: no block behind {}", rest.lines().next().unwrap()));
        (words.to_string(), rest.split_once('\n').unwrap().1.split("```").next().unwrap().to_string())
    };
    text.split(&mark).skip(1).map(block).collect()
}

/// A page may leave lines out, but what it shows has to stand there, in this order. How many databases there are depends on the machine.
fn shows(page: &str, block: &str, said: &str) {
    let plain = |line: &str| {
        if [" database", " times something", " s: "].iter().any(|w| line.contains(w)) {
            line.replace(|c: char| c.is_ascii_digit() || ",.".contains(c), "")
        } else {
            line.to_string()
        }
    };
    let mut said_lines = said.lines().map(plain);
    for line in block.lines().map(plain) {
        assert!(said_lines.any(|l| l == line), "{page} shows\n{line}\nbut sin says\n{said}");
    }
}

/// The models of a project, each with the first line of its SQL.
fn models(folder: &Path) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    files(&folder.join("models"), Path::new(""), &mut all);
    let sql = all.into_iter().filter(|(file, _)| file.extension().is_some_and(|e| e == "sql"));
    sql.map(|(file, text)| {
        (file.file_stem().unwrap().to_str().unwrap().to_string(), text.lines().next().unwrap_or_default().to_string())
    })
    .collect()
}

/// The worst that sin says about a model.
fn verdict(model: &Value) -> &str {
    let runs = &model["runs"];
    let mut levels: Vec<&str> =
        list(model, "claims").iter().chain(list(runs, "events")).filter_map(|c| c["level"].as_str()).collect();
    levels.extend((!list(model, "stops").is_empty()).then_some("open"));
    levels.extend(runs["stops"].is_string().then_some("wrong"));
    levels.extend(runs["not_checked"].is_string().then_some("not checked"));
    let watches = list(model, "claims").iter().any(|c| c["answer"] == "watches");
    ["wrong", "open", "not checked"].into_iter().find(|l| levels.contains(l)).unwrap_or(if watches { "watches" } else { "fine" })
}

/// Where sin says something else about a model than the first line of its SQL, as in `-- wrong: a customer who moved is there twice`. What has no
/// such line is only there for others, so there must be nothing to find.
fn unlike_the_first_lines(said: &Value, models: &BTreeMap<String, String>) -> Vec<String> {
    let mut verdicts: BTreeMap<&str, (&str, &str)> =
        list(said, "models").iter().map(|m| (m["model"].as_str().unwrap(), (verdict(m), ""))).collect();
    let whole = list(said, "not_checked").iter().filter(|m| m["what"].is_null());
    verdicts.extend(whole.map(|m| (m["model"].as_str().unwrap(), ("not checked", m["why"].as_str().unwrap()))));
    let mut bad = vec![];
    for (model, first) in models.iter().filter(|(_, first)| !first.contains("materialized='ephemeral'")) {
        let (said, why) = verdicts.remove(model.as_str()).unwrap_or(("nothing", ""));
        if !first.strip_prefix("-- ").map_or(["fine", "watches"].contains(&said), |truth| truth.starts_with(said)) {
            bad.push(format!("{model}: {said} ({why}), but it says {first}"));
        }
    }
    bad.extend(verdicts.keys().map(|model| format!("nobody asked for {model}")));
    bad
}

/// Every model of the attic gets what its first line says. And every condition makes a difference in some database, but for the lines with
/// `-- idle`.
#[test]
fn each_model_of_the_attic_gets_the_verdict_in_its_first_line() {
    let attic = ready(ATTIC, &[]);
    let said = json(&attic, &["check", "--states", "4000"]);
    let mut bad = unlike_the_first_lines(&said, &models(&attic));
    let mut texts = BTreeMap::new();
    files(&attic.join("models"), Path::new(""), &mut texts);
    for model in list(&said, "models") {
        let file = format!("{}.sql", model["model"].as_str().unwrap());
        let text = texts.iter().find(|t| t.0.ends_with(&file)).map_or("", |t| t.1);
        let idle: Vec<u64> = text.lines().zip(1..).filter(|l| l.0.ends_with("-- idle")).map(|l| l.1).collect();
        let told: Vec<u64> = list(model, "without_effect").iter().filter_map(|c| c["line"].as_u64()).collect();
        if told != idle {
            bad.push(format!("{file}: the conditions in the lines {told:?} make no difference, but it says {idle:?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// What three other agents have written to prove sin wrong, with the truth in the first line of every model. Each wrong answer that they found is
/// here, those of the sixth round in a project of their own. The seven that are still wrong say `missed`.
#[test]
fn it_stands_what_strangers_have_thought_of() {
    let paired = |first: &String| ["-- same", "-- differ"].iter().any(|said| first.starts_with(said));
    for (project, least) in [(STRANGERS, [180, 60]), (RENTALS, [140, 60])] {
        let ready = ready(project, &[]);
        let (pairs, alone): (BTreeMap<_, _>, BTreeMap<_, _>) = models(&ready).into_iter().partition(|(_, first)| paired(first));
        let names: Vec<&str> = alone.keys().map(String::as_str).collect();
        let mut bad = unlike_the_first_lines(&json(&ready, &[&["check"], names.as_slice()].concat()), &alone);

        let pairs: Vec<(&str, &String)> =
            pairs.iter().filter_map(|(name, first)| Some((name.strip_suffix("_a")?, first))).collect();
        let answer = |(name, first): &(&str, &String)| {
            let done = sin(&ready, &["same", &format!("{name}_a"), &format!("{name}_b")]);
            let said = ["-- same", "nothing", "-- differ"][done.code as usize];
            (!first.starts_with(said)).then(|| format!("{name}: {said}, but it says {first}"))
        };
        std::thread::scope(|all| {
            let parts = pairs.chunks(pairs.len().div_ceil(4));
            let parts: Vec<_> = parts.map(|part| all.spawn(|| part.iter().filter_map(answer).collect::<Vec<_>>())).collect();
            parts.into_iter().for_each(|part| bad.extend(part.join().unwrap()));
        });
        assert!(bad.is_empty() && names.len() > least[0] && pairs.len() > least[1], "{}", bad.join("\n"));
    }
}

/// Other words in one model move everything behind it but what never read those rows, and a test of a source that is gone leaves the sums open
/// that it guarded, wherever they are. All the others are worth no word.
#[test]
fn a_change_reaches_every_model_behind_it() {
    let before = ready(STRANGERS, &[]);
    let after = ready(
        STRANGERS,
        &[
            ("models/fizz/chain/c_orders.sql", "where status = 'paid'", "where status <> 'cancelled'"),
            ("models/fizz/chain/c_orders.sql", " amount - coalesce(discount, 0) as net,", ""),
            (
                "models/fizz/sources.yml",
                "{name: customer_id, data_tests: [unique, not_null]}",
                "{name: customer_id, data_tests: [not_null]}",
            ),
        ],
    );
    let done = sin(&after, &["check", "--against", before.join("target").to_str().unwrap()]);
    let blocks = done.out.split("\n\n").filter_map(|said| said.split_once("  "));
    let told: Vec<(&str, bool, bool)> = blocks
        .map(|(model, said)| {
            (model, said.contains("\n  ≠ "), said.contains("\n  ? revenue never counts a row of fizz.orders twice\n"))
        })
        .collect();
    let expected = [
        ("c_orders", true, false),
        ("c_customer_orders", true, false),
        ("c_big_customers", true, false),
        ("c_country_revenue", true, true),
        ("c_daily", true, false),
        ("c_flags", true, false),
        ("c_paid_orders", false, false),
        ("c_shipped", true, false),
        ("c_top_customer", true, false),
        ("revenue_by_country", false, true),
    ];
    assert!(done.code == 2 && told == expected, "{told:?}\n{}", done.out);
}

/// The promise about the data that is missing, if one would do. A test about events counts those of a moment, so nobody could promise that there
/// is only one. A promise that only comes along with the reason is not told: `last_note` has nothing to do with customers who have no country.
#[test]
fn it_names_the_promise_that_is_missing() {
    const EXPECTED: [(&str, &str, &[&str]); 23] = [
        // the key is a whole number in one table and a DOUBLE in the other
        (
            "sales_of_members",
            "relationships_sales_of_members_customer_id__customer_id__ref_members_",
            &["every customer_id of raw.sales is in raw.members as customer_id"],
        ),
        ("events_now", "unique_events_now_event_id", &["no two rows of raw.events agree in event_id, seen_at, NULL aside"]),
        (
            "last_note",
            "the same rows in another order give the same result",
            &["no two rows of raw.sales agree in customer_id, sold_at"],
        ),
        ("recency", "the same rows in another order give the same result", &[]),
        (
            "numbered",
            "unique_combination_of_columns_numbered_kind__number",
            &["no two rows of raw.events agree in event_id", "no two rows of raw.forms agree in CAST(age AS INTEGER)"],
        ),
        (
            "in_goods",
            "worth never counts a row of raw.sales and raw.lines twice",
            &["raw.deliveries.sale_id is never there twice"],
        ),
        ("both_halves", "revenue never counts a row of raw.sales twice", &[]),
        ("prices", "every number is finite", &["quantity > 0 in every row of raw.sales"]),
        ("import_style", "no_free_sales", &["amount >= 0 in every row of raw.sales"]),
        (
            "newest",
            "the same rows in another order give the same result",
            &["no two rows of raw.sales agree in customer_id, sold_at"],
        ),
        (
            "usual",
            "the same rows in another order give the same result",
            &["rows of raw.sales with the same customer_id have the same currency"],
        ),
        (
            "named",
            "not_null_named_country",
            &["every customer_id of raw.sales is in raw.customers as customer_id", "raw.customers.country is never NULL"],
        ),
        (
            "zoned_loosely",
            "not_null_zoned_loosely_zone",
            &[
                "every lower(trim(country)) of raw.customers is in zones as lower(trim(country))",
                "raw.customers.country is never NULL",
            ],
        ),
        ("priced", "unique_priced_sale_id", &["prices.csv.sale_id is never there twice"]),
        (
            "shifts",
            "unique_shifts_sale_id",
            &[
                "no row of raw.sales finds two in raw.switches where (CAST(raw.sales.sold_at AS date) >= raw.switches.first_on) and (CAST(raw.sales.sold_at AS date) <= raw.switches.last_on)",
            ],
        ),
        ("rates_kept", "unique_rates_kept_currency_day", &["no two rows of raw.rates agree in currency, day, NULL aside"]),
        (
            "lines_kept",
            "unique_combination_of_columns_lines_kept_sale_id__line_no",
            &["no two rows of raw.deliveries agree in sale_id, line_no"],
        ),
        ("thresholds", "accepted_values_thresholds_country__CZ", &["raw.customers.country is always one of CZ"]),
        ("totals", "not_null_totals_last_sale", &["raw.sales is never empty"]),
        ("months", "not_null_months_period", &["sold_at of raw.sales always gives a period"]),
        ("parcels", "not_null_parcels_tax", &["address and items and colours and stock of raw.parcels always give a tax"]),
        (
            "as_it_is_twice",
            "litres never counts a row of raw.sales and raw.lines twice",
            &["raw.deliveries.sale_id is never there twice"],
        ),
        ("events_ever", "not_too_many_events", &["raw.events passed the same test"]),
    ];
    const STRANGE: [(&str, &str, &[&str]); 8] = [
        ("k_shipped_orders", "unique_k_shipped_orders_order_id", &["kestrel.shipments.order_id is never there twice"]),
        ("k_shipped_orders", "no_net_above_gross", &["discount_cents >= 0 in every row of kestrel.items"]),
        (
            "k_sessions",
            "the same rows in another order give the same result",
            &["no two rows of kestrel.web_events agree in customer_id, occurred_at"],
        ),
        ("k_tiers", "not_null_k_tiers_tier", &["metadata_json of kestrel.orders always gives a tier"]),
        (
            "n04_sparse",
            "the same rows in another order give the same result",
            &["no two rows of tiny.changes agree in date_trunc('second', ts)"],
        ),
        (
            "o56_touch_min",
            "the same rows in another order give the same result",
            &["no two rows of tiny.events agree in account, date_trunc('minute', ts)"],
        ),
        (
            "n07_expand",
            "total never counts a row of tiny.events twice",
            &["len(string_split(label, ',')) <= 1 in every row of tiny.events"],
        ),
        ("n30_audit", "every number is finite", &["val > 0 in every row of tiny.readings"]),
    ];
    const RENTED: [(&str, &str, &[&str]); 13] = [
        // the table has no key, so each of its rows would stand beside every rental
        ("o_fees_with_vat", "unique_o_fees_with_vat_rental_id", &["pedal.settings never has two rows"]),
        ("o_ride_minutes", "minutes_not_negative", &["started_at <= ended_at in every row of pedal.rentals"]),
        ("o_ride_minutes", "not_null_o_ride_minutes_minutes", &["pedal.rentals.ended_at is never NULL"]),
        // the project itself says that this is true of some rows only
        ("o_daily_rentals", "not_null_o_daily_rentals_revenue", &["pedal.rentals.fee is never NULL"]),
        (
            "o_rental_cost",
            "unique_o_rental_cost_rental_id",
            &[
                // which kind it is, a third table knows
                "no row of pedal.rentals finds two with the same kind in pedal.tariffs where (CAST(pedal.rentals.started_at AS date) >= pedal.tariffs.valid_from) and ((pedal.tariffs.valid_to IS NULL) OR (CAST(pedal.rentals.started_at AS date) <= pedal.tariffs.valid_to))",
            ],
        ),
        (
            "int_fares",
            "in_range_int_fares_fare__500__0",
            &["cents <= 50000 in every row of fleet.rides", "cents >= 0 in every row of fleet.rides"],
        ),
        // what would only leave fewer ties is no promise: two stations can have the same sum, and a sum can be rounded in another way
        ("o_station_ranks", "the same rows in another order give the same result", &[]),
        ("n_ranks_promised", "the same rows in another order give the same result", &[]),
        ("n_float_threshold", "the same rows in another order give the same result", &[]),
        ("n_stg_rentals_fd", "fd_fee_station", &[]),
        ("quickest", "the same rows in another order give the same result", &[]),
        ("n06_pick", "the same rows in another order give the same result", &[]),
        (
            "int_latest_payment",
            "the same rows in another order give the same result",
            &["no two rows of fleet.payments agree in ride_id, paid_at"],
        ),
    ];
    for (project, expected) in [(ATTIC, &EXPECTED[..]), (STRANGERS, &STRANGE[..]), (RENTALS, &RENTED[..])] {
        let models: Vec<&str> = expected.iter().map(|e| e.0).collect();
        let said = json(&ready(project, &[]), &[&["check"], models.as_slice()].concat());
        for (model, about, promises) in expected {
            let claim = list(named(&said, model), "claims")
                .iter()
                .find(|c| c["about"] == *about)
                .unwrap_or_else(|| panic!("{model}: nothing about {about}"));
            assert_eq!(list(claim, "promises"), *promises, "{model}: {about}");
        }
    }
    // a key that an expression makes can be NULL, and then the next run does not find the row again
    let said = json(&ready(ATTIC, &[]), &["check", "hashed_key", "hashed_key_merged"]);
    for model in ["hashed_key", "hashed_key_merged"] {
        let promises = list(event(named(&said, model), "nothing"), "promises");
        assert!(promises.contains(&"note of raw.sales always gives a key".into()), "{model}: {promises:?}");
    }
}

/// A sum behind a join that repeats rows. Nobody has to write a test for that. If it is not known what a column adds up, that is said.
#[test]
fn no_sum_counts_a_row_twice() {
    const EXPECTED: [(&str, &str); 25] = [
        ("both_halves", "revenue never counts a row of raw.sales twice"),
        ("in_two_halves", "no sum counts a row twice"),
        ("again_and_again", "from_regulars never counts a row of raw.sales twice"),
        ("in_a_list", "revenue never counts a row of raw.sales twice"),
        ("pivoted", "it is not known what tar, blue add up, so a row that counts twice there would not be found"),
        ("on_average", "it is not known what average adds up, so a row that counts twice there would not be found"),
        ("with_litres", "revenue never counts a row of raw.sales twice"),
        ("two_many", "delivered never counts a row of raw.deliveries twice"),
        ("how_many", "sales never counts a row of raw.sales twice"),
        ("given_back", "given_back never counts a row of raw.sales twice"),
        ("in_goods", "worth never counts a row of raw.sales and raw.lines twice"),
        ("on_the_way", "gross, euros never count a row of raw.sales twice"),
        ("far_away", "revenue never counts a row of raw.sales twice after the join in sale_lines"),
        ("sum_of_totals", "total never counts a row of raw.sales twice"),
        ("for_each_label", "ages never counts a row of raw.forms twice"),
        (
            "looked_up",
            "amount counts a row of raw.sales once for each row that is joined to it: right for a price, wrong for a total",
        ),
        ("litres_first", "no sum counts a row twice"),
        ("in_euros", "no sum counts a row twice"),
        ("in_jars", "no sum counts a row twice"),
        ("so_far", "no sum counts a row twice"),
        (
            "so_far",
            "so_far counts a row of raw.sales in several rows of the result: right for each of them, too much if somebody adds them up",
        ),
        ("one_total", "no sum counts a row twice"),
        ("on_average", "litres counts no row twice"),
        ("or_as_it_is", "no sum counts a row twice"),
        ("as_it_is_twice", "litres never counts a row of raw.sales and raw.lines twice"),
    ];
    let models: Vec<&str> = EXPECTED.iter().map(|e| e.0).chain(["sale_lines"]).collect();
    let said = json(&ready(ATTIC, &[]), &[&["check"], models.as_slice()].concat());
    let claims = list(&said, "models")
        .iter()
        .flat_map(|m| list(m, "claims").iter().map(|c| (m["model"].as_str().unwrap(), c["about"].as_str().unwrap())));
    let mut found: Vec<(&str, &str)> = claims.filter(|c| c.1.contains(" count")).collect();
    let mut expected = EXPECTED.to_vec();
    found.sort_unstable();
    expected.sort_unstable();
    assert_eq!(found, expected);
    // the lines are repeated for each delivery, and the deliveries for each line
    let twice = list(named(&said, "two_many"), "claims").iter().find(|c| c["also"][0].is_string());
    assert_eq!(twice.unwrap()["also"].to_string(), r#"["ordered"]"#);
}

/// What can happen between two runs, and what comes of it for each model. ✓: the table is then what a full refresh gives. ✗: it is not.
/// ?: it is not, and somebody has to know whether that can happen. ·: it is not, but nobody expects it. -: it cannot happen there.
fn survive(project: &str, expected: &str) {
    let mut lines = expected.lines().skip(1).map(|line| line.split_whitespace().collect::<Vec<_>>());
    let (events, lines) = (lines.next().unwrap(), lines.collect::<Vec<_>>());
    let models: Vec<&str> = lines.iter().map(|line| line[0]).collect();
    let said = json(&ready(project, &[]), &[&["check", "--jobs", "8"], models.as_slice()].concat());
    for line in lines {
        let model = named(&said, line[0]);
        let signs = events.iter().map(|event| {
            let found = list(&model["runs"], "events").iter().filter(|e| e["event"] == *event && e["and"].is_null());
            found
                .map(|e| ["survives", "wrong", "open", "note"].iter().position(|l| e["level"] == *l).unwrap())
                .max()
                .map_or("-", |i| ["✓", "✗", "?", "·"][i])
        });
        assert_eq!([vec![line[0]], signs.collect()].concat(), line, "{events:?}");
    }
}

/// Ten ways to load a table. Where it goes wrong although nothing happens, nothing else is to blame.
#[test]
fn the_kiosk_survives_what_it_can_survive() {
    survive(
        KIOSK,
        "
                 nothing first newer same late changed silent behind beside gone
    append_from     ✗      ?     -    -    -     -       -      -      -     -
    append_newer    ✓      ?     ✓    ?    ?     ?       ·      -      -     ·
    days_partial    ✓      ✓     ✗    ?    ?     ?       ?      -      -     ·
    days_whole      ✓      ✓     ✓    ✓    ?     ?       ?      -      -     ·
    everything      ✓      ✓     ✓    -    -     ✓       -      -      -     ·
    lookback        ✓      ✓     ✓    ✓    ?     ✓       ?      -      -     ·
    merge_from      ✓      ✓     ✓    ✓    ?     ✓       ?      -      -     ·
    merge_newer     ✓      ?     ✓    ?    ?     ✓       ?      -      -     ·
    running_total   ✓      ✓     ✗    ?    ?     ?       ?      -      -     ·
    with_country    ✓      ✓     ✓    ✓    ?     ✓       ?      ?      ?     ·",
    );
}

/// And stranger ones: with a clock, with marks in several columns or none, with keys that can be NULL, with columns that only a later run has.
#[test]
fn odd_ways_to_load_a_table_are_told_apart() {
    survive(
        ATTIC,
        "
                 nothing day first newer same late undated changed silent gone
    closed_days          ✓    ✓   ✓   ✓   -   ?   -   ?   ?   ·
    counted              ✓    -   ✓   ✓   -   -   -   ?   -   ✓
    days_merged          ?    -   ✓   ?   ?   ?   -   ?   ?   ·
    either_date          ✓    -   ✓   ✓   ?   ?   -   ?   ?   ·
    half_an_hour         ✓    -   ?   ✓   ✓   ?   -   ✓   ?   ·
    heavy_shelves        ✓    -   ✓   ?   ?   ?   -   ?   ?   ·
    how_old              ✓    ✗   ✓   -   -   -   -   -   -   -
    in_a_cte             ✓    -   ?   ✓   ✓   ?   -   ✓   ?   ·
    jars_flagged         ✓    -   ✓   ✓   ?   ?   -   ✓   ?   ·
    jars_there           ✓    -   ✓   ✓   ?   ?   -   ?   ?   ·
    last_five            ✓    -   ✓   ?   ?   ?   -   ✓   ?   ·
    last_month           ✓    ✗   ✓   ✓   -   ?   -   ✓   ?   ·
    merge_twice          ?    -   ✓   ?   ?   ?   -   ?   ?   ·
    more_columns         ✓    -   ✓   ✓   -   -   -   ✓   -   ·
    more_columns_merged  ✓    -   ✓   ✓   -   -   -   ✓   -   ·
    moving_week          ✗    -   ✓   ✗   ?   ?   -   ?   ?   ·
    new_ids              ✓    -   ✓   ✓   -   -   -   ?   -   ·
    newest_day           ✓    -   ?   ✓   ✓   ?   -   ?   ?   ·
    newest_only          ✓    -   ?   ✓   ✓   ?   -   ✓   ?   ·
    no_date              ?    -   ✓   ?   ?   ?   ?   ?   ?   ·
    one_version          ✓    -   ✓   ✓   ✓   ?   -   ✓   ?   ·
    only_later           ✓    -   ?   ✗   ?   ?   -   ?   ?   ·
    pair_key             ?    -   ✓   ?   ?   ?   ?   ?   ?   ·
    pair_merge           ?    -   ✓   ?   ?   ?   ?   ?   ?   ·
    pair_text            ?    -   ✓   ?   ?   ?   ?   ?   ?   ·
    renamed              ✓    -   ✓   ✓   ✓   ?   -   ✓   ?   ·
    rounding             ✗    -   ?   -   -   -   -   -   -   -
    shelves              ✓    -   ✓   ✓   ?   ?   -   ?   ?   ·
    since_last           ✓    -   ✓   ✗   ?   ?   -   ?   ?   ·
    since_yesterday      ✓    ✓   -   ✓   -   ?   -   ✓   ?   ·
    synced               ✓    -   ✓   ✓   ✓   ?   -   ✓   ?   ·
    thirty_hours         ✓    -   ?   ?   ✓   ?   ?   ?   ?   ·
    too_much             ✗    -   ?   ✗   ?   ?   -   ?   ?   ·
    total_so_far         ✓    -   ✓   ✓   ?   ?   -   ?   ?   ·
    two_hours            ✓    -   ?   ✓   ✓   ?   -   ✓   ?   ·",
    );
    survive(
        STRANGERS,
        "
                             nothing day first newer version same late changed silent behind beside gone
    f_days_back                 ✓     -    ?     ✓      -      ✓    ?     ✓      ?      -      -     ·
    f_greatest                  ✓     -    ?     ✓      -      ?    ?     ✓      ?      -      -     ·
    f_month_of_the_clock        ✓     ✓    -     ✗      -      -    ?     ?      ?      -      -     ·
    f_open_version              ✓     -    ✓     ✓      ✓      ?    ?     -      -      -      -     -
    f_other_max                 ✓     -    ?     ?      -      ?    ?     ?      ?      -      -     ·
    f_synced                    ✓     ✓    -     ✓      -      -    ?     ✓      ?      -      -     ·
    f_versions                  ✓     -    ✓     ✓      ✓      ?    ?     -      -      -      -     -
    k_basket_days               ✓     -    ✓     ✗      -      ?    ?     ?      ?      ?      ?     ·
    k_daily_revenue             ✓     -    ✓     ?      -      ?    ?     ?      ?      ?      ?     ·
    k_daily_revenue_broken      ✓     -    ?     ✗      -      ?    ?     ?      ?      ?      ?     ·
    k_not_yet_there             ✓     -    ✓     ?      -      -    -     ?      -      -      -     ·",
    );
}

/// Two things that do no harm alone can do it together: two days have come, and a later run takes the newest one. Or as many sales have gone
/// as have come, and it only counts them.
#[test]
fn two_things_at_once_do_what_neither_does_alone() {
    let said = json(&ready(ATTIC, &[]), &["check", "newest_day", "newest_only", "counted"]);
    for (model, one, other, level) in [
        ("newest_day", "newer", "newer", "wrong"),
        ("newest_only", "newer", "newer", "wrong"),
        ("counted", "newer", "gone", "note"),
    ] {
        let model = named(&said, model);
        let both = list(&model["runs"], "events").iter().find(|e| e["event"] == one && e["and"] == other);
        assert!(both.is_some_and(|e| e["level"] == level), "{one} and {other}: {model}");
        assert!([one, other].iter().all(|e| event(model, e)["level"] == "survives"), "{model}");
    }
}

/// Two rows with one key come in the same run, and which of them the merge keeps is up to their order. Then the example says so.
#[test]
fn an_example_that_is_up_to_the_order_of_the_rows_says_so() {
    let attic = ready(ATTIC, &[]);
    let said = json(&attic, &["check", "merge_twice"]);
    for (name, luck) in [("nothing", false), ("newer", true), ("same", true), ("late", false)] {
        let shown = &event(named(&said, "merge_twice"), name)["example"];
        assert_eq!((shown["other"].is_object(), shown["other"] == shown["result"]), (luck, false), "{name}: {shown}");
    }
    let said = json(&attic, &["check", "two_amounts"]);
    let shown = &list(named(&said, "two_amounts"), "claims")[0]["example"];
    assert!(shown["other"].is_object() && shown["other"] != shown["result"], "{shown}");
    for model in ["days_merged", "two_amounts"] {
        let report = sin(&attic, &["check", model]).out;
        assert!(report.contains("\n      another order of these rows gives another table\n"), "{report}");
    }
}

/// Two limits, and each of them is told.
#[test]
fn what_is_too_much_is_left_out() {
    let tables: String = (0..256).map(|i| format!("      - name: shard_{i}\n")).collect();
    let link = |i: usize| {
        let before = if i == 0 { "ref('orders')".to_string() } else { format!("ref('link_{}')", i - 1) };
        (
            format!("models/link_{i}.sql"),
            format!("select order_id from {{{{ {before} }}}} union all select order_id from {{{{ source('raw', 'barrels') }}}}"),
        )
    };
    let links: Vec<(String, String)> = (0..62).map(link).collect();
    let schema = "  - create schema if not exists raw\n";
    let shards =
        "  - \"{% for i in range(256) %}create or replace table raw.shard_{{ i }} as select {{ i }} as id;{% endfor %}\"\n";
    let all = "{% for i in range(256) %}select id from {{ source('shards', 'shard_' ~ i) }}{{ ' union all ' if not loop.last }}{% endfor %}";
    let mut edits = vec![
        ("dbt_project.yml", schema, [schema, shards].concat()),
        ("models/shards.yml", "", format!("sources:\n  - name: shards\n    schema: raw\n    tables:\n{tables}")),
        ("models/all_shards.sql", "", all.to_string()),
    ];
    edits.extend(links.iter().map(|(file, sql)| (file.as_str(), "", sql.clone())));
    let much = ready(SLIME, &edits.iter().map(|(file, old, new)| (*file, *old, new.as_str())).collect::<Vec<_>>());
    let done = sin(&much, &["check", "all_shards", "link_0", "link_61"]);
    assert_eq!(done.code, 0, "{}{}", done.out, done.err);
    for says in
        ["all_shards  not checked: it reads 256 tables\n", "link_61  not checked: 61 models lie between it and the sources\n"]
    {
        assert!(done.out.contains(says), "it does not say {says}\n{}", done.out);
    }
}

/// What does not work with every value: that is a note where the value is at fault, and a question where the model is. And a test that no
/// small database passes says nothing about the model, but the models after it are checked all the same.
#[test]
fn it_says_what_stops_and_what_asks_for_more() {
    let attic = ready(ATTIC, &[]);
    let done = sin(
        &attic,
        &["check", "ages", "small_change", "numbers", "boxes", "one_each", "readings", "last_reading", "reading_ids"],
    );
    for (model, line) in [
        ("reading_ids", "  - left out, because no small database passes them: enough_readings\n"),
        ("ages", "  · the run stops at a value that the SQL does not take, in raw.forms.age\n"),
        ("small_change", "  · the run stops at a value that the SQL does not take, in raw.sales.amount (such as 1234567.89)\n"),
        ("numbers", "  ✓ 1 test watches the data, and holds if age >= 0 in every row of raw.forms\n"),
        ("numbers", "  · no_number_below_zero stops by itself in "),
        ("boxes", "  ? the run stops if raw.sales.quantity is 0: "),
        ("one_each", "  ? the run stops unless raw.changes.order_id is never there twice: "),
        (
            "readings",
            "  - enough_readings: not checked, it fails in every small database, so it says something about larger ones\n",
        ),
        ("last_reading", "  - left out, because no small database passes them: enough_readings\n"),
        ("last_reading", "would hold if no two rows of raw.readings agree in meter, read_at\n"),
    ] {
        let said = done.out.split_inclusive("\n\n").find(|said| said.starts_with(&format!("{model}  "))).unwrap_or_default();
        assert!(said.contains(line), "{model}: {line}\n{}", done.out);
    }
    let said = json(&attic, &["check", "numbers"]);
    let stopping = &list(named(&said, "numbers"), "tests_that_stop")[0];
    assert!(stopping["test"] == "no_number_below_zero" && stopping["databases"].as_u64() > Some(100), "{stopping}");
}

/// A file is called by as much of its path as tells it from the others. Read with other options it is another one, and that is told.
#[test]
fn files_with_the_same_name_are_told_apart() {
    let sizes = "size,price\n1,2.50\n2,5.00\n";
    let sql =
        "select n.size, o.price, m.price as more from read_csv('new/sizes.csv') n join read_csv('old/sizes.csv') o using (size)
        join read_csv('more/*.csv') m using (size) join read_csv('more/colours.txt') c using (size)";
    let tests = "models:\n  - name: sizes\n    columns: [{name: size, data_tests: [unique]}]\n";
    let project = |sql: &str, more: &[(&str, &str, &str)]| {
        let files = [
            ("new/sizes.csv", "", sizes),
            ("old/sizes.csv", "", sizes),
            ("more/sizes.csv", "", sizes),
            ("more/colours.txt", "", sizes),
            ("models/sizes.sql", "", sql),
            ("models/sizes.yml", "", tests),
        ];
        ready(SLIME, &[&files, more].concat())
    };
    let slime = project(sql, &[]);
    let said = json(&slime, &["check", "sizes"]);
    let claim = list(named(&said, "sizes"), "claims").iter().find(|c| c["about"] == "unique_sizes_size").unwrap();
    let mut names: Vec<&str> = list(&claim["example"], "tables").iter().map(|t| t["table"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(names, ["colours.txt", "more/*.csv", "new/sizes.csv", "old/sizes.csv"], "{claim}");

    let otherwise = sql.replace("'old/sizes.csv'", "'old/sizes.csv', header = true");
    let [now, both] = [project(&otherwise, &[]), project(sql, &[("models/again.sql", "", &otherwise)])];
    for (done, line) in [
        (
            sin(&now, &["check", "--against", slime.join("target").to_str().unwrap()]),
            "- sizes reads old/sizes.csv with other options now. ",
        ),
        (sin(&both, &["same", "sizes", "again"]), "- sizes and again read old/sizes.csv with other options each. "),
    ] {
        let told: Vec<&str> = done.out.lines().filter(|l| l.contains("with other options")).collect();
        let line = format!("{line}To sin these are two files, so a difference that it shows may not exist");
        assert!(done.out.contains("\n  ≠ ") && told == [line], "{}", done.out);
    }
}

/// What nobody can say anything about gets a line that says why: hooks, samples and the like, and the tests that ask about no table.
#[test]
fn it_says_why_something_is_not_checked() {
    let rentals = ready(RENTALS, &[]);
    let done = sin(&rentals, &["check", "n_tokyo", "n_sample", "n_dynamic_pivot", "n_rowid", "n_plus_only"]);
    for says in [
        "n_tokyo  not checked: a hook changes a setting before it runs, and sin does not run hooks\n",
        "n_sample  not checked: a sample has other rows each time\n",
        "n_dynamic_pivot  not checked: it has other columns when the data are others: tell `pivot` with `in` which ones there are\n",
        "n_rowid  not checked: it asks for rowid, the place of a row in its table, ",
        "  - unique_n_plus_only_rental_id: not checked, it reads \"pedal.riders\", which dbt does not know: make it a source\n",
    ] {
        assert!(done.out.contains(says), "it does not say {says}\n{}", done.out);
    }
    let strict = |models: &[&str]| sin(&rentals, &[&["check", "--strict"], models].concat()).code;
    assert_eq!((done.code, strict(&["n_tokyo", "n_sample"]), strict(&["n_plus_only"])), (0, 1, 2), "{}", done.out);

    let ghost = "models:\n  - name: ghost\n    columns: [{name: country, data_tests: [not_null]}]\n";
    let slime = ready(
        SLIME,
        &[
            (
                "models/ghost.sql",
                "",
                "{{ config(materialized='ephemeral') }} select country from {{ source('raw', 'customers') }}",
            ),
            ("models/ghost.yml", "", ghost),
            ("tests/nothing.sql", "", "select 1 as id where false"),
        ],
    );
    let done = sin(&slime, &["check"]);
    for says in [
        "\n- the test not_null_ghost_country is not checked: ghost is ephemeral, so it has no table\n",
        "\n- the test nothing is not checked: it reads nothing that dbt knows\n",
    ] {
        assert!(done.out.contains(says) && done.out.contains(" 2 not checked"), "it does not say {says}\n{}", done.out);
    }

    // dbt stops at this test before it builds the model
    let slime = own("no_such_column", SLIME, &[]);
    let file = slime.join("models/schema.yml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("{name: country, data_tests: [not_null]}", "{name: land, data_tests: [not_null]}"))
        .unwrap();
    assert_eq!(dbt(&slime, &["docs", "generate"]).code, 0);
    let done = sin(&slime, &["check", "revenue_by_country"]);
    let says = "\n  - source_not_null_raw_customers_land: not checked, Binder Error: Referenced column \"land\" not found";
    assert!(done.out.contains(says), "it does not say {says}\n{}", done.out);
}

/// How late a row may be, in seconds. Where the SQL reads the clock, there is a run at noon every day.
#[test]
fn it_finds_out_how_late_a_row_may_be() {
    for (project, model, seconds) in [
        (ATTIC, "half_an_hour", 1800.0),
        (ATTIC, "two_hours", 7199.0),
        (ATTIC, "since_yesterday", 43_200.0),
        (ATTIC, "thirty_hours", 107_999.0),
        (KIOSK, "lookback", 259_200.0),
    ] {
        let said = json(&ready(project, &[]), &["check", model]);
        assert_eq!(event(named(&said, model), "late")["harmless_up_to_seconds"], seconds, "{model}");
    }
    let said = sin(&ready(ATTIC, &[]), &["check", "thirty_hours"]).out;
    assert!(said.contains(" by 30 hours or more: ") && said.contains(" if raw.readings.read_at is never NULL\n"), "{said}");
}

/// The incremental model of the README. The newest day is replaced by what has arrived since. The first repair stays empty for ever if there
/// is nothing on the first day. With the second one, somebody has to know whether an order can still be cancelled.
#[test]
fn a_repair_is_checked_like_everything_else() {
    let (day, newest) = ("models/revenue_by_day.sql", "ordered_at > (select max(last_order) from {{ this }})");
    let first = ready(SLIME, &[]);
    let second = ready(SLIME, &[(day, newest, "ordered_at >= (select max(day) from {{ this }})")]);
    let third = ready(SLIME, &[(day, newest, "ordered_at >= (select coalesce(max(day), '1900-01-01') from {{ this }})")]);
    for (folder, level, rows, promises) in [(&first, "wrong", 1, 0), (&second, "wrong", 0, 0), (&third, "open", 1, 1)] {
        let said = json(folder, &["check", "revenue_by_day"]);
        let newer = event(named(&said, "revenue_by_day"), "newer");
        assert_eq!(
            (newer["level"].as_str(), list(&newer["example"]["result"], "rows").len(), list(newer, "promises").len()),
            (Some(level), rows, promises),
            "{newer}"
        );
    }

    // a change of the later runs alone moves nothing in a full refresh, but it is compared run by run
    let against = |now: &Path, then: &Path| json(now, &["check", "--against", then.join("target").to_str().unwrap()]);
    let said = against(&second, &first);
    let model = named(&said, "revenue_by_day");
    assert_eq!(
        (list(&said, "models").len(), model["moved"]["columns"].to_string(), &model["moved"]["rows"]),
        (1, "[]".to_string(), &Value::Bool(false))
    );
    let kiosk = ready(KIOSK, &[]);
    let whole = ready(
        KIOSK,
        &[("models/days_partial.sql", "sold_at > (select coalesce(max(last_sale)", "sold_at >= (select coalesce(max(day)")],
    );
    for (now, then, model, level, before) in [
        (&second, &first, "revenue_by_day", "note", true),
        (&first, &third, "revenue_by_day", "wrong", false),
        (&whole, &kiosk, "days_partial", "survives", true),
    ] {
        let said = against(now, then);
        let newer = event(named(&said, model), "newer");
        assert_eq!((&newer["level"], &newer["before_the_change"]), (&Value::from(level), &Value::from(before)), "{newer}");
    }
    let done = sin(&whole, &["check", "--against", kiosk.join("target").to_str().unwrap()]);
    assert!(done.out.contains("✓ a row arrives with a newer sold_at, which did harm before the change"), "{}", done.out);
}

/// These tests read two models and stand under the one that has not changed, but the change of the other one can break them. Whether they failed
/// before, both models have to say as they were.
#[test]
fn a_test_on_two_models_may_have_failed_before() {
    let lost = |model: &str| {
        format!("select day from {{{{ ref('revenue_by_day') }}}} where day not in (select day from {{{{ ref('{model}') }}}})")
    };
    let [before, after] = before_and_after(
        &[
            ("dear", "* 2", "* 3", "select ordered_at::date as day, amount * 2 as twice from @orders where amount > 0.5"),
            ("kept", "true", "amount > 0.5", "select ordered_at::date as day from @orders where true"),
        ],
        &[("tests/lost_in_dear.sql", "", &lost("dear")), ("tests/lost_in_kept.sql", "", &lost("kept"))],
    );
    let said = json(&after, &["check", "--against", before.join("target").to_str().unwrap()]);
    for (model, level, before) in [("dear", "note", true), ("kept", "open", false)] {
        let claims = list(named(&said, model), "claims");
        let claim = claims.iter().find(|c| c["about"] == format!("lost_in_{model}")).unwrap_or_else(|| panic!("{claims:?}"));
        assert_eq!((claim["level"].as_str(), claim["before_the_change"].as_bool()), (Some(level), Some(before)), "{claim}");
    }
}

/// What a change moves in the models behind it, whether somebody said so or not.
#[test]
fn a_change_shows_what_it_moves() {
    let before = ready(SLIME, &[]);
    let main = before.join("target");
    let against = |now: &Path, args: &[&str]| sin(now, &[&["check", "--against", main.to_str().unwrap()], args].concat());

    let done = against(&before, &[]);
    assert!(done.code == 0 && done.out.starts_with("0 models"), "{}", done.out);

    // the oldest version of an order instead of the newest one
    let oldest = ready(SLIME, &[("models/orders.sql", "updated_at desc", "updated_at")]);
    let said: Value = serde_json::from_str(&against(&oldest, &["--json"]).out).unwrap();
    let moved: Vec<String> = list(&said, "models").iter().map(|m| format!("{} {}", m["model"], m["moved"]["columns"])).collect();
    assert_eq!(
        moved,
        [
            r#""orders" ["customer_id","amount","status","ordered_at"]"#,
            r#""revenue_by_country" ["country","revenue","litres"]"#,
            r#""revenue_by_country_2" ["country","revenue","litres"]"#,
            r#""revenue_by_day" ["day","revenue","last_order"]"#,
        ]
    );
    let both = "revenue_by_country,revenue_by_country_2";
    for (only, code) in [
        (format!("orders,revenue_by_day,{both}"), 0),
        (format!("orders.amount,revenue_by_day,{both}"), 2),
        (format!("orders,{both}"), 2),
    ] {
        let only = only.as_str();
        let done = against(&oldest, &["--only", only]);
        assert_eq!(done.code, code, "--only {only}\n{}", done.out);
    }
    assert!(against(&oldest, &["--only", "orders"]).out.contains(
        "✗ a full refresh gives other values in day, revenue, last_order, more or fewer rows than before, and nobody said so"
    ));

    // columns that change places
    let swapped = ready(
        SLIME,
        &[(
            "models/orders.sql",
            "select order_id, customer_id, amount",
            "select order_id, amount::int as customer_id, customer_id::decimal(12, 2) as amount",
        )],
    );
    let said: Value = serde_json::from_str(&against(&swapped, &["orders", "--json"]).out).unwrap();
    assert_eq!(named(&said, "orders")["moved"]["columns"].to_string(), r#"["customer_id","amount"]"#);

    // a new column that nobody uses yet moves nothing else
    let wider = ready(SLIME, &[("models/revenue_by_country.sql", "as revenue", "as revenue, count(*) as n")]);
    assert_eq!(against(&wider, &["--only", "revenue_by_country.n"]).code, 0);
    assert_eq!(against(&wider, &["--only", "revenue_by_country.revenue"]).code, 2);

    // the README: somebody wants the tax, and the line below was tidied up as well
    let orders = "models/orders.sql";
    let tax = (orders, "amount, status", "amount, amount * 0.21 as tax, status");
    let done = against(&ready(SLIME, &[tax, (orders, "updated_at desc", "updated_at")]), &["--only", "orders.tax"]);
    assert_eq!(done.code, 2);
    blocks("README.md", "test").iter().filter(|b| b.0 == "tax").for_each(|b| shows("README.md", &b.1, &done.out));
    let done = against(&ready(SLIME, &[tax]), &["--only", "orders.tax", "--strict"]);
    assert!(done.code == 0 && done.out.contains("· other columns: +tax"), "{}", done.out);

    // a condition that is new and changes nothing, a test that is gone, and one that only warns now
    let schema = "models/schema.yml";
    let weaker = ready(
        SLIME,
        &[
            ("models/revenue_by_day.sql", "status <> 'cancelled'", "status <> 'cancelled' and status <> 'canceled'"),
            (
                schema,
                "      - {name: order_id, data_tests: [unique, not_null]}",
                "      - {name: order_id, data_tests: [{unique: {config: {severity: warn}}}]}",
            ),
        ],
    );
    let done = against(&weaker, &[]);
    for line in [
        "? line 4: `and status <> 'canceled'` is new, and that made no difference in any of them",
        "? the test not_null_orders_order_id is gone",
        "? the test unique_orders_order_id only warns now",
    ] {
        assert!(done.out.contains(line), "{line}\n{}", done.out);
    }
    assert_eq!(done.code, 2);

    // two unit tests and a warning: one is gone, one asks for something else, one is gone. And a test with another name is the same test
    let unit = |name: &str, order: u8| {
        let row = format!("{{order_id: {order}, updated_at: 2026-03-01}}");
        format!(
            "  - {{name: {name}, model: orders, given: [{{input: \"source('raw', 'orders')\", rows: [{row}]}}], expect: {{rows: [{{order_id: {order}}}]}}}}\n"
        )
    };
    let units = |tests: &str| format!("unit_tests:\n{tests}");
    let warning = "{{ config(severity='warn') }} select * from {{ ref('orders') }} where amount > 1000";
    let below = "select * from {{ ref('orders') }} where amount < 0";
    let careful = ready(
        SLIME,
        &[
            ("models/units.yml", "", &units(&(unit("a", 1) + &unit("b", 1) + &unit("c", 1)))),
            ("tests/large_orders.sql", "", warning),
            ("tests/nothing_below_zero.sql", "", below),
        ],
    );
    let careless = ready(
        SLIME,
        &[("models/units.yml", "", &units(&(unit("b", 2) + &unit("c", 1)))), ("tests/no_order_pays_us.sql", "", below)],
    );
    let done = sin(&careless, &["check", "--against", careful.join("target").to_str().unwrap()]);
    let told: Vec<&str> =
        done.out.lines().filter(|line| line.split_once(' ').is_some_and(|(_, told)| told.starts_with("the "))).collect();
    assert_eq!(
        told,
        [
            "· the test large_orders is gone, but it only warned",
            "? the unit test a is gone",
            "· the unit test b asks for something else now"
        ],
        "{}",
        done.out
    );
}

/// A subquery that finds two rows stops the run. That is something new only where the subquery before could not find two.
#[test]
fn a_run_that_stops_now_is_told() {
    let [before, now] = before_and_after(
        &[
            (
                "newly",
                "max(c.customer_id)",
                "c.customer_id",
                "select k.country, (select max(c.customer_id) from @customers c where c.country = k.country) as other from @customers k",
            ),
            (
                "as_ever",
                "c.customer_id",
                "-c.customer_id",
                "select k.country, (select c.customer_id from @customers c where c.country = k.country) as other from @customers k",
            ),
        ],
        &[],
    );
    let main = before.join("target");
    let against = |model: &str| sin(&now, &["check", "--against", main.to_str().unwrap(), model]);
    let stops = "? the run stops unless raw.customers.country is never there twice: ";
    let (newly, as_ever) = (against("newly"), against("as_ever"));
    assert!(newly.code == 2 && newly.out.contains(stops), "{}", newly.out);
    assert!(as_ever.code == 0 && !as_ever.out.contains("the run stops"), "{}", as_ever.out);
}

/// What changes beside the SQL of the models: the settings of a snapshot or its query, a model that is gone, and a test that stops dbt now.
#[test]
fn a_change_beside_the_models_is_told() {
    let homes = |checked: &str, country: &str| {
        format!(
            "{{% snapshot homes %}}
             {{{{ config(target_schema='main', unique_key='customer_id', strategy='check', check_cols=['{checked}']) }}}}
             select customer_id, {country} from {{{{ source('raw', 'customers') }}}}
             {{% endsnapshot %}}"
        )
    };
    let project = |snapshot: &str, more: &[(&str, &str, &str)]| {
        let here = "select customer_id, country from {{ ref('homes') }} where dbt_valid_to is null";
        ready(SLIME, &[&[("snapshots/homes.sql", "", snapshot), ("models/at_home.sql", "", here)], more].concat())
    };
    let usual = homes("country", "country");
    let before = project(&usual, &[]);
    let against = |now: &Path| sin(now, &["check", "--against", before.join("target").to_str().unwrap()]);
    let behind = "what that moves in it and in at_home is not checked";
    for (snapshot, code, line) in [
        (homes("customer_id", "country"), 2, format!("? the snapshot homes has another check_cols now: {behind}")),
        (homes("country", "upper(country) as country"), 0, format!("- the snapshot homes has other SQL now: {behind}")),
    ] {
        let done = against(&project(&snapshot, &[]));
        assert!(done.code == code && done.out.lines().any(|l| l == line), "{line}\n{}", done.out);
    }

    let gone = ready(SLIME, &[("snapshots/homes.sql", "", &usual)]);
    let done = against(&gone);
    assert!(done.code == 0 && done.out.contains("· the model at_home is gone\n"), "{}", done.out);
    for (only, code, line) in
        [("at_home", 0, "· the model at_home is gone"), ("orders", 2, "✗ the model at_home is gone, and nobody said so")]
    {
        let done = sin(&gone, &["check", "--against", before.join("target").to_str().unwrap(), "--only", only]);
        assert!(done.code == code && done.out.lines().any(|l| l == line), "{line}\n{}", done.out);
    }

    // the rows of a seed are in its file, and a target folder from another computer does not have it
    let seeded = |price: &str| {
        let rows = format!("size,price\nsmall,1\nlarge,{price}\n");
        ready(SLIME, &[("seeds/sizes.csv", "", &rows), ("models/priced.sql", "", "select size, price from {{ ref('sizes') }}")])
    };
    let (old, new) = (seeded("2"), seeded("3"));
    let alone = Path::new(env!("CARGO_TARGET_TMPDIR")).join("alone");
    let _ = std::fs::remove_dir_all(&alone);
    std::fs::create_dir_all(alone.join("target/full")).unwrap();
    for file in ["target/manifest.json", "target/catalog.json", "target/full/manifest.json"] {
        let text = std::fs::read_to_string(old.join(file)).unwrap();
        std::fs::write(alone.join(file), text.replace(old.to_str().unwrap(), "/on/another/computer")).unwrap();
    }
    let with = |before: &Path, more: &[&str]| {
        sin(&new, &[&["check", "--against", before.join("target").to_str().unwrap()], more].concat())
    };
    let seen = with(&old, &["--only", "orders"]);
    assert!(seen.code == 2 && seen.out.contains("\n  ✗ other values in price than before, and nobody said so"), "{}", seen.out);
    let (told, strict) = (with(&alone, &["--only", "orders"]), with(&alone, &["--strict"]));
    let line = "- the seed sizes has other rows now: what that moves in it and in priced is not checked. The rows of before are not there: ";
    assert!((told.code, strict.code) == (0, 2) && told.out.contains(line), "{} {}\n{}", told.code, strict.code, told.out);

    let twice = project(&usual, &[("models/orders.sql", "by order_id", "by order_id, customer_id")]);
    let done = against(&twice);
    let stops = "\n  · unique_orders_order_id fails now where it did not before, and then dbt stops before it gets here";
    let told: Vec<&str> =
        done.out.split("\n\n").filter(|said| said.contains(stops)).filter_map(|said| Some(said.split_once("  ")?.0)).collect();
    assert_eq!((done.code, told), (2, vec!["revenue_by_country", "revenue_by_country_2", "revenue_by_day"]), "{}", done.out);
}

/// Where the order of the rows decided what the version before gave, a rule for ties is no change. Another text is one.
#[test]
fn a_rule_for_ties_changes_nothing() {
    let [before, now] = before_and_after(
        &[
            (
                "dearest",
                "amount desc",
                "amount desc, order_id % 2, order_id",
                "select order_id from @orders order by amount desc limit 2",
            ),
            (
                "in_one_line",
                "','",
                "',' order by order_id % 2, order_id",
                "select customer_id, string_agg(order_id::varchar, ',') as orders from @orders group by all",
            ),
            (
                "in_another_line",
                "','",
                "';' order by order_id",
                "select customer_id, string_agg(order_id::varchar, ',') as orders from @orders group by all",
            ),
        ],
        &[],
    );
    let main = before.join("target");
    let said = json(&now, &["check", "--against", main.to_str().unwrap()]);
    let moved = |model: &str| named(&said, model)["moved"]["columns"].to_string();
    assert_eq!(["dearest", "in_one_line", "in_another_line"].map(moved), ["[]", "[]", r#"["orders"]"#]);
}

/// What a few plain rows never show: a limit, a window, a number of rows, a text that has to fit, and contents that no source leads to.
#[test]
fn a_change_is_seen_where_rows_are_counted_and_texts_have_to_fit() {
    const MODELS: [(&str, &str, &str, &str); 7] = [
        ("newest", "limit 30", "limit 31", "select order_id from @orders order by ordered_at desc, order_id limit 30"),
        (
            "of_a_week",
            "6",
            "7",
            "select order_id, sum(amount) over (order by order_id rows between 6 preceding and current row) as amount from @orders",
        ),
        (
            "regulars",
            "5",
            "6",
            "with counted as (select customer_id, count(*) as n from @orders group by 1) select customer_id, n >= 5 as regular from counted",
        ),
        ("codes", "", "", "select order_id, status || '' as code from @orders"),
        ("carriers", "1)", "2)", "select order_id, regexp_extract(code, '^([a-z]+)-([0-9]{3})$', 1) as carrier from @codes"),
        ("sizes", "", "", "select order_id, case when amount >= 100 then 'big' else 'small' end as size from @orders"),
        (
            "fees",
            "20",
            "30",
            "select order_id, case size when 'big' then 10 when 'small' then 5 when 'huge' then 20 end as fee from @sizes",
        ),
    ];
    let [before, after] = before_and_after(&MODELS, &[]);
    let against = |args: &[&str]| sin(&after, &[&["check", "--against", before.join("target").to_str().unwrap()], args].concat());
    let done = against(&[]);
    for (model, line) in [
        ("newest", "of an ordinary day and some of up to 32 rows"),
        ("newest", "an ordinary day, then 30 more rows arrive in raw.orders"),
        ("of_a_week", "an ordinary day, then 7 more rows arrive in raw.orders"),
        ("regulars", "an ordinary day, then 4 more rows arrive in raw.orders"),
        ("carriers", "≠ other values in carrier than before"),
        ("fees", "databases of the sources led to such contents"),
    ] {
        let said = done.out.split("\n\n").find(|said| said.starts_with(&format!("{model}  "))).unwrap_or_default();
        assert!(said.contains(line), "{model}: {line}\n{}", done.out);
    }

    // nobody knows whether such contents ever come, so that is a question
    let done = against(&["--only", "newest,of_a_week,regulars,carriers"]);
    assert!(done.code == 0 && done.out.contains("? other values in fee than before, and nobody said so"), "{}", done.out);
}

/// Changes that only matter if the data are just so: a field within a list, the tenth of ten tariffs, a month at the end of a series, midnight,
/// a number behind a prefix, five conditions at once after `where`, `when` or `filter`, a second customer with everything that belongs to one, or
/// a model before it with a test that lets a value through only if something else in another table changes as well.
#[test]
fn a_change_is_seen_wherever_it_hides() {
    const MODELS: [(&str, &str, &str, &str); 15] = [
        (
            "verdicts",
            "answer is null and paid_at",
            "answer is not null and paid_at",
            "select claim_id, case when stage = 'closed' then 'old' when urgent and answer is null then 'wait' when urgent then 'look' when answer is null and paid_at is null and lawyer is null and stage = 'court' and country = 'FR' and status = 'shipped' and amount < 5 then 'ask' when answer is null then 'late' when paid_at is not null then 'paid' when country = 'AT' or status = 'cancelled' then 'odd' else 'done' end as verdict from @claims join @orders using (order_id) join @customers using (customer_id)",
        ),
        (
            "in_court",
            "paid_at is null",
            "paid_at is not null",
            "select customer_id, count(*) filter (where stage = 'court' and answer is null and lawyer is null and paid_at is null and not urgent and amount < 5) as n, count(*) filter (where stage = 'closed') as closed from @claims join @orders using (order_id) join @customers using (customer_id) group by 1",
        ),
        (
            "vat",
            "20",
            "21",
            "select parcel_id, case when address.country = 'DE' then 19 when address.country = 'AT' then 20 end as vat from @parcels",
        ),
        (
            "blue",
            "2 *",
            "3 *",
            "select parcel_id, sum(2 * item.n) as n from (select parcel_id, unnest(items) as item from @parcels) where item.goo = 'blue' group by 1",
        ),
        (
            "in_stock",
            "> 7",
            ">= 7",
            "select parcel_id, key as goo, value::int as n from @parcels, json_each(stock) where value::int > 7",
        ),
        (
            "tariffs",
            "('SI', 22)",
            "('SI', 9)",
            "select customer_id, vat from @customers join (values ('CZ', 21), ('DE', 19), ('AT', 20), ('SK', 23), ('PL', 23), ('HU', 27), ('FR', 20), ('IT', 22), ('ES', 21), ('SI', 22)) v(country, vat) using (country)",
        ),
        (
            "tagged",
            "'bg'",
            "'ro'",
            "select customer_id, list_has(string_split(lower(country), '-'), 'bg') as bulgarian from @customers",
        ),
        (
            "zones",
            "::int",
            "::int + 1",
            "select customer_id, case when country like 'EU-%' then substr(country, 4)::int end as zone from @customers",
        ),
        ("since_march", ">", ">=", "select order_id from @orders where ordered_at > date '2026-03-01'"),
        (
            "months",
            "12)",
            "11)",
            "select no, sum(amount) as revenue from generate_series(1, 12) m(no) join @orders on month(ordered_at) = no group by 1",
        ),
        (
            "calendar",
            "ordered_at::date",
            "ordered_at",
            "select d.day::date as day, coalesce(sum(amount), 0) as revenue from generate_series(timestamp '2026-02-01', timestamp '2026-03-31', interval 1 day) d(day) left join @orders on ordered_at::date = d.day group by 1",
        ),
        (
            "big_in_japan",
            "* 2",
            "* 3",
            "with big as (select * from @orders where amount > 500), late as (select * from big where ordered_at >= '2026-06-01'), there as (select late.* from late join @customers using (customer_id) where country = 'JP') select order_id, amount * 2 as double from there where order_id % 7 = 3",
        ),
        (
            "best",
            "partition by c.country ",
            "",
            "select c.country, o.customer_id, sum(b.litres) as litres from @orders o join @barrels b using (order_id) join @customers c using (customer_id) join @parcels p on p.parcel_id = o.order_id where o.status <> 'cancelled' group by 1, 2 qualify rank() over (partition by c.country order by sum(b.litres) desc) = 1",
        ),
        (
            "answered",
            "'look'",
            "'late'",
            "select claim_id, urgent, stock is null as empty, case when stock is null then 'look' else 'done' end as answered from @claims join @parcels on parcel_id = claim_id",
        ),
        ("answers", "", "", "select answered, count(*) as n from @answered group by 1"),
    ];
    let more = "  - create or replace table raw.parcels as select 1 as parcel_id, {'country':'CZ','zip':'120 00'} as address, [{'goo':'tar','n':2}] as items, '{\"tar\":3}'::json as stock
  - create or replace table raw.claims as select 1 as claim_id, 1 as order_id, 'open' as stage, true as urgent, 'yes' as answer, 'a' as lawyer, date '2026-01-01' as paid_at\nmodels:\n";
    let sources = "sources: [{name: raw, tables: [{name: parcels, columns: [{name: parcel_id, data_tests: [unique, not_null]}]}, {name: claims}]}]";
    let answers = ("tests/urgent_or_empty.sql", "", "select * from {{ ref('answered') }} where empty = coalesce(urgent, empty)");
    let more = [("dbt_project.yml", "models:\n", more), ("models/more.yml", "", sources), answers];
    let [before, after] = before_and_after(&MODELS, &more);
    let said = json(&after, &["check", "--against", before.join("target").to_str().unwrap()]);
    for (model, ..) in MODELS {
        let moved = &named(&said, model)["moved"];
        assert!(moved["rows"] == true || !list(moved, "columns").is_empty(), "{model}: {moved}");
    }
}

/// A test of a model that keeps the rows of a source is a promise about the source, whatever the columns are called there. It is none if the
/// model leaves out rows, or if two rows with one key get past it in another way. The last word says whether no claim is there twice.
#[test]
fn a_model_with_two_versions_is_two_models() {
    let versions = "models:
  - name: priced
    latest_version: 2
    columns: [{name: order_id, data_tests: [unique]}]
    versions: [{v: 1}, {v: 2}]
unit_tests:
  - name: only_what_is_paid
    model: priced
    versions: {include: [2]}
    given: [{input: ref('orders'), rows: [{order_id: 1, status: paid}, {order_id: 2, status: shipped}]}]
    expect: {rows: [{order_id: 1}]}
";
    let behind =
        "select order_id, new.status, old.amount from {{ ref('priced') }} new join {{ ref('priced', v=1) }} old using (order_id)";
    let slime = own(
        "versions",
        SLIME,
        &[
            ("models/priced_v1.sql", "", "select order_id, status, amount from {{ ref('orders') }} where amount > 2"),
            ("models/priced_v2.sql", "", "select order_id, status, amount from {{ ref('orders') }} where status = 'paid'"),
            ("models/behind.sql", "", behind),
            ("tests/both_were_read.sql", "", "select * from {{ ref('behind') }} where status <> 'paid' or amount <= 2"),
            ("models/versions.yml", "", versions),
        ],
    );
    let checked = |args: &[&str]| {
        let said = json(&slime, args);
        list(&said, "models").iter().map(|m| format!("{} {}", m["model"].as_str().unwrap(), verdict(m))).collect::<Vec<_>>()
    };
    assert_eq!(checked(&["check", "priced"]), ["priced.v1 fine", "priced.v2 fine"]);
    assert_eq!(checked(&["check", "priced.v2", "behind"]), ["priced.v2 fine", "behind fine"]);
    let same = sin(&slime, &["same", "priced.v1", "priced.v2"]);
    assert!(same.code == 2 && same.out.contains("  → priced.v1  "), "{}{}", same.out, same.err);

    // the unit test knows only the second version, and the new ones say which version they are about
    let said = json(&slime, &["mutate", "priced"]);
    let noticed = |model: &str| list(named(&said, model), "noticed").len();
    assert!(noticed("priced.v1") == 0 && noticed("priced.v2") > 0, "{said:#}");
    let new = sin(&slime, &["mutate", "--yaml", "priced"]);
    assert_eq!(new.code, 2, "{}", new.out);
    std::fs::write(slime.join("models/more.yml"), &new.out).unwrap();
    let tests = dbt(&slime, &["test", "--select", "test_type:unit"]);
    assert_eq!(tests.code, 0, "{}\n{}", new.out, tests.out);
}

#[test]
fn a_test_on_the_way_promises_no_more_than_it_says() {
    const UNIQUE: &str = "[unique]";
    const WAYS: [(&str, &str, &str, bool); 19] = [
        ("renamed", "select claim_id as id, lawyer from @claims", UNIQUE, true),
        ("casted", "with source as (select * from @claims) select claim_id::varchar as id from source", UNIQUE, true),
        (
            "starred",
            "with source as (from @claims), renamed as (select *, claim_id as id from source) select * from renamed",
            UNIQUE,
            true,
        ),
        ("joined", "select c.claim_id as id, o.status from @claims c left join @orders o using (order_id)", UNIQUE, true),
        ("not_empty", "select claim_id as id from @claims where claim_id is not null", UNIQUE, true),
        ("computed", "select claim_id % 2 as id, lawyer from @claims", UNIQUE, true),
        ("blanked", "select nullif(claim_id, 2) as id, lawyer from @claims", "[unique, not_null]", true),
        ("below", "select claim_id as id from @claims union all select 1000 + order_id from @orders", UNIQUE, true),
        ("half_empty", "select nullif(claim_id, 2) as id, lawyer from @claims", UNIQUE, false),
        ("with_lawyer", "select claim_id as id from @claims where lawyer is not null", UNIQUE, false),
        ("without_urgent", "select claim_id as id from @claims where not urgent", UNIQUE, false),
        ("matched", "select c.claim_id as id from @claims c join @orders o using (order_id)", UNIQUE, false),
        ("once", "select distinct claim_id as id from @claims", UNIQUE, false),
        (
            "newest",
            "select claim_id as id from @claims qualify row_number() over (partition by claim_id order by paid_at desc) = 1",
            UNIQUE,
            false,
        ),
        ("greatest", "select max(claim_id) as id from @claims", UNIQUE, false),
        ("one", "select claim_id as id from @claims order by 1 limit 1", UNIQUE, false),
        ("numbered", "select claim_id * 100 + row_number() over (order by claim_id) as id, lawyer from @claims", UNIQUE, false),
        ("warned", "select claim_id as id, lawyer from @claims", "[{unique: {config: {severity: warn}}}]", false),
        ("in_part", "select claim_id as id, lawyer from @claims", "[{unique: {config: {where: 'id <> 2'}}}]", false),
    ];
    let after = "select claim_id, (select count(*) from @way) as n from @claims";
    let written: Vec<(String, String)> = WAYS
        .iter()
        .flat_map(|(name, sql, ..)| [(name.to_string(), sql.to_string()), (format!("after_{name}"), after.replace("way", name))])
        .collect();
    let models: Vec<(&str, &str, &str, &str)> = written.iter().map(|(name, sql)| (name.as_str(), "", "", sql.as_str())).collect();
    let tests: String = WAYS
        .iter()
        .map(|(name, _, tests, _)| {
            format!("  - {{name: {name}, columns: [{{name: id, data_tests: {tests}}}]}}\n  - {{name: after_{name}, columns: [{{name: claim_id, data_tests: [unique]}}]}}\n")
        })
        .collect();
    let claims = "  - create or replace table raw.claims as select 1 as claim_id, 1 as order_id, false as urgent, 'a' as lawyer, date '2026-01-01' as paid_at\nmodels:\n";
    let sources = format!("sources: [{{name: raw, tables: [{{name: claims}}]}}]\nmodels:\n{tests}");
    let [project, _] = before_and_after(&models, &[("dbt_project.yml", "models:\n", claims), ("models/more.yml", "", &sources)]);
    let said = json(&project, &["check"]);
    for (name, .., never) in WAYS {
        let (model, about) = (format!("after_{name}"), format!("unique_after_{name}_claim_id"));
        let claim = list(named(&said, &model), "claims").iter().find(|c| c["about"] == about).unwrap();
        assert_eq!(claim["answer"] == "holds", never, "{name}: {claim}");
    }
}

/// What the pages show is what sin says now, and what is in the files.
#[test]
fn the_pages_show_what_sin_says() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let pages = std::fs::read_dir(root.join("docs"))
        .unwrap()
        .map(|e| format!("docs/{}", e.unwrap().file_name().to_str().unwrap()))
        .filter(|p| p.ends_with(".md"));
    let mut shown = 0;
    for page in pages.chain(["README.md".to_string()]) {
        for (command, block) in blocks(&page, "sin") {
            let words: Vec<&str> = command.split_whitespace().collect();
            shows(&page, &block, &sin(&ready(words[0], &[]), &words[1..]).out);
            shown += 1;
        }
        for (file, block) in blocks(&page, "file") {
            assert_eq!(std::fs::read_to_string(root.join(&file)).unwrap(), block, "{page} shows {file}");
        }
    }
    assert!(shown > 3, "{shown}");
}

/// The table of the README: each of the seven models goes wrong in the way that stands next to it.
#[test]
fn the_seven_sins_are_as_bad_as_the_readme_says() {
    let done = sin(&ready("examples/sins", &[]), &["check"]);
    let page = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md")).unwrap();
    let mut told = 0;
    for row in page.lines().filter(|line| line.contains("](examples/sins/models/")) {
        let cells: Vec<&str> = row.split(" | ").collect();
        let (model, sign) =
            (row.split("examples/sins/models/").nth(1).unwrap().split(".sql").next().unwrap(), cells[3].trim_end_matches(" |"));
        let when = cells[2]
            .to_lowercase()
            .replace(". rows", ": rows")
            .replace(" date:", " sold_at:")
            .replace("same date", "same sold_at")
            .replace("the joined table", "raw.customers")
            .replace(", for ever", "");
        let said = done.out.split("\n\n").find(|said| said.starts_with(&format!("{model}  "))).unwrap_or_default();
        assert!(said.contains(&format!("{sign} {when}\n")), "{model}: {sign} {when}\n{said}");
        assert_eq!(said.contains("✗"), sign == "✗", "{said}");
        told += 1;
    }
    assert_eq!((told, done.code), (7, 2));
}

/// The table of what the examples of the dbt documentation survive is what the script prints, and each of its rows links to a model.
#[test]
fn the_examples_of_the_documentation_survive_what_the_page_says() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = ready(PATTERNS, &[]);
    let done = run(&python(), root, &["evidence/patterns.py", folder.to_str().unwrap()], &[("SIN", env!("CARGO_BIN_EXE_sin"))]);
    let page = std::fs::read_to_string(root.join("evidence/patterns.md")).unwrap();
    assert!(done.code == 0 && page.contains(&format!("\n{}\n", done.out)), "{}{}", done.out, done.err);
    let models = models(&folder);
    assert!(done.out.lines().count() == models.len() + 2 && models.len() == 27, "{}", models.len());
    assert!(models.keys().all(|model| page.contains(&format!("](patterns/models/{model}.sql) | ["))));
}

/// Two authors, one request: the smallest rows on which they differ, and the same as a unit test of dbt that somebody completes.
#[test]
fn two_versions_are_the_same_or_there_are_rows_that_say_no() {
    let other = "with paid as (select * from {{ ref('orders') }} where not status = 'cancelled')
select country, sum(amount) as revenue, sum((select sum(litres) from {{ source('raw', 'barrels') }} b where b.order_id = paid.order_id)) as litres
from paid join {{ source('raw', 'customers') }} using (customer_id)
where order_id in (select order_id from {{ source('raw', 'barrels') }})
group by all";
    let slime = own("two_authors", SLIME, &[("models/other_words.sql", "", other)]);
    let done = sin(&slime, &["same", "revenue_by_country", "revenue_by_country_2"]);
    assert!(done.code == 2 && done.out.contains("≠ other values in revenue than revenue_by_country_2"), "{}", done.out);
    let done = sin(&slime, &["same", "revenue_by_country_2", "other_words"]);
    assert!(done.code == 0 && done.out.contains("· the same rows as other_words in "), "{}", done.out);

    let attic = ready(ATTIC, &[]);
    for (a, b, differs) in [
        ("strangers", "strangers_too", true),
        ("sales_per_day", "sales_per_day_twice", true),
        ("way_1", "way_2", false),
        // another type and the same numbers; a double is what it is to the twelfth digit, and a decimal is exact
        ("plain", "as_doubles", false),
        ("plain", "by_less", false),
        ("plain", "by_a_hair", true),
        // they differ only for numbers that a double cannot hold, and 1.0 and 2.5 are none
        ("slowest_quarter", "slowest_quarter_exact", true),
        // a text that is no number is not NULL
        ("no_number", "no_number_either", true),
        // either of them takes one of two equals, and not always the same one
        ("last_amount", "last_amount_too", false),
        // each of them takes three of four equals, and there are more than two ways to do that
        ("cheapest_three", "cheapest_three_too", false),
        ("never", "plain", true),
        // the last second of a day is not over when it begins
        ("until_midnight", "until_the_last_second", true),
        // two rows of one group and a third one beside them, and more words than anybody tries in vain
        ("first_tool", "any_tool", true),
        // one of them reads no data at all
        ("nobody_counted", "nobody", false),
        ("nobody", "nobody_counted", false),
        ("last_amount", "nobody", true),
    ] {
        let done = sin(&attic, &["same", a, b]);
        let end = if differs { ": they differ\n" } else { ": no difference\n" };
        assert!(done.code == if differs { 2 } else { 0 } && done.out.ends_with(end), "{a} {b}\n{}", done.out);
    }
    let crossed = json(&attic, &["same", "switches", "crossed"]);
    assert_eq!(named(&crossed, "switches")["moved"]["columns"].to_string(), r#"["b","c","first_on","last_on"]"#);
    // where both take either of two rows nothing differs, and that must not hide where they do not
    let versions = json(&attic, &["same", "version_by_room", "version_by_price"]);
    assert_eq!(
        named(&versions, "version_by_room")["moved"]["columns"].to_string(),
        r#"["state","room","floor","price","booked_by"]"#
    );

    // the second answer is right: the model of the first author fails the test, the other one passes it
    let question = sin(&slime, &["same", "revenue_by_country", "revenue_by_country_2", "--yaml"]);
    assert_eq!(question.code, 2);
    let (rest, answer) = question.out.split_at(question.out.rfind("    # expect:").unwrap());
    let answered = rest.to_string()
        + &answer.replacen("# expect:", "expect:", 1).replace("    #   rows", "      rows").replace("    #     -", "        -");
    for (model, code) in [("revenue_by_country", 1), ("revenue_by_country_2", 0)] {
        std::fs::write(
            slime.join("models/question.yml"),
            answered.replace("model: revenue_by_country\n", &format!("model: {model}\n")),
        )
        .unwrap();
        let done = dbt(&slime, &["test", "--select", "test_type:unit"]);
        assert_eq!(done.code, code, "{model}\n{answered}\n{}", done.out);
    }
}

/// Mistakes that no test notices, and unit tests that notice them.
#[test]
fn planted_mistakes_become_unit_tests() {
    let slime = own("mistakes", SLIME, &[]);
    let said = json(&slime, &["mutate", "orders"]);
    let model = named(&said, "orders");
    let mistakes = |key: &str| {
        list(model, key).iter().map(|m| (m["now"].as_str().unwrap(), m["mistake"].as_str().unwrap())).collect::<Vec<_>>()
    };
    assert!(
        mistakes("noticed").contains(&("row_number()", "rank()"))
            && mistakes("silent").contains(&("updated_at desc", "updated_at asc")),
        "{model:#}"
    );

    let done = sin(&slime, &["mutate", "--yaml"]);
    assert_eq!(done.code, 2);
    std::fs::write(slime.join("models/unit.yml"), &done.out).unwrap();
    let tests = dbt(&slime, &["test", "--select", "test_type:unit"]);
    assert_eq!(tests.code, 0, "{}\n{}", done.out, tests.out);
    let file = slime.join("models/revenue_by_day.sql");
    std::fs::write(&file, std::fs::read_to_string(&file).unwrap().replace("sum(amount)", "max(amount)")).unwrap();
    assert_eq!(dbt(&slime, &["test", "--select", "test_type:unit"]).code, 1);
}

/// Whatever the columns are made of, dbt gets the same rows as sin and finds the same result. A test that depends on the order of its rows says
/// so, and what a unit test cannot say is a remark.
#[test]
fn every_unit_test_that_it_writes_passes_in_dbt() {
    let attic = own("units", ATTIC, &[]);
    let done = sin(&attic, &["mutate", "--yaml", "--jobs", "8"]);
    for remark in [
        "# renamed reads sales_renamed, which is ephemeral, and a unit test of dbt takes no rows for that, only SQL",
        "# synced asks the clock, and a unit test of dbt cannot stop it",
        "# priced reads prices.csv, and a unit test of dbt cannot say what is in a file",
    ] {
        assert!(done.out.lines().any(|line| line.trim() == remark), "{remark}\n{}{}", done.out, done.err);
    }
    std::fs::write(attic.join("models/sin_units.yml"), &done.out).unwrap();
    let lines: Vec<&str> = done.out.lines().collect();
    let loose: Vec<&str> =
        lines.windows(2).filter(|l| l[0].contains("# another order of these rows")).map(|l| l[1].trim_start()).collect();
    let tests = dbt(&attic, &["test", "--select", "test_type:unit"]);
    let failed = tests.out.split("in unit_test ").skip(1).map(|said| said.split_whitespace().next().unwrap());
    let bad: Vec<&str> = failed.filter(|name| !loose.contains(&format!("- name: {name}").as_str())).collect();
    assert!(bad.is_empty() && lines.iter().filter(|l| l.starts_with("  - name: ")).count() > 150, "{bad:?}\n{}", tests.out);
}

/// A planted mistake can be noticed by a unit test, or by a test that reads other models as well. One that shows only for contents that the
/// models before never give is no mistake that anybody could miss.
#[test]
fn every_test_that_can_is_asked_about_a_mistake() {
    let twice = "select order_id from (select order_id from {{ ref('dear') }} union all select order_id from {{ ref('cheap') }}) group by all having count(*) > 1";
    let units = "unit_tests:
  - name: dear_as_rows
    model: dear
    given: [{input: ref('orders'), rows: [{order_id: 1, amount: 2}, {order_id: 2, amount: 1.99}, {order_id: 3, amount: null}]}]
    expect: {rows: [{order_id: 1, amount: 2}]}
  - name: names_as_csv
    model: names
    given: [{input: \"source('raw', 'customers')\", format: csv, rows: \"customer_id,country\\n1,x\\n2,y\\n3,\"}]
    expect: {format: csv, rows: \"yes,a:b\\n2,y\"}
  - name: still_dear_1
    model: still_dear
    given: [{input: ref('dear'), format: sql, rows: \"select 1 as order_id, 5.00 as amount union all select 2, 1.00\"}]
    expect: {format: sql, rows: \"select 1 as order_id, 10.00 as twice\"}
  - name: cheap_with_a_variable
    model: cheap
    overrides: {vars: {all: true}}
    given: [{input: ref('orders'), rows: [{order_id: 1, amount: 2}]}]
    expect: {rows: [{order_id: 1, amount: 2}]}
";
    let slime = own(
        "asked",
        SLIME,
        &[
            ("models/dear.sql", "", "select order_id, amount, status as \"on\" from {{ ref('orders') }} where amount >= 2"),
            (
                "models/cheap.sql",
                "",
                "select order_id, amount from {{ ref('orders') }} where amount < 2 {{ 'or true' if var('all', false) }}",
            ),
            ("models/still_dear.sql", "", "select order_id, amount * 2 as twice from {{ ref('dear') }} where amount > 1"),
            ("models/really_dear.sql", "", "select order_id, \"on\" from {{ ref('dear') }} where \"on\" <> 'paid'"),
            (
                "models/names.sql",
                "",
                "select customer_id as \"yes\", country as \"a:b\" from {{ source('raw', 'customers') }} where country <> 'x'",
            ),
            ("tests/none_is_there_twice.sql", "", twice),
            ("models/units.yml", "", units),
        ],
    );
    let said = json(&slime, &["mutate", "dear", "cheap", "still_dear", "names"]);
    let mistakes = |model: &str, key: &str| {
        list(named(&said, model), key).iter().map(|m| m["mistake"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    for (model, noticed, silent, never) in [
        ("dear", &["true", "amount > 2", "amount >= 3"][..], &[][..], 0),
        ("cheap", &["true", "amount <= 2", "amount < 3"], &[], 0),
        ("still_dear", &["amount / 2", "amount * 3", "true", "amount >= 1"], &["amount > 2"], 0),
        ("names", &["true", "country = 'x'", "country <> 'xx'"], &[], 0),
    ] {
        let said = named(&said, model);
        assert_eq!((mistakes(model, "noticed"), mistakes(model, "silent")), (texts(noticed), texts(silent)), "{said:#}");
        assert_eq!(said["never_led_to"], never, "{said:#}");
    }
    assert_eq!(
        named(&said, "cheap")["not_asked"].to_string(),
        r#"[{"test":"cheap_with_a_variable","why":"it changes variables"}]"#
    );

    // without the unit test, only what can come from the sources counts
    let units = slime.join("models/units.yml");
    let text = std::fs::read_to_string(&units).unwrap();
    let (first, rest) = text.split_once("  - name: still_dear_1\n").unwrap();
    std::fs::write(&units, format!("{first}  - name: cheap_with{}", rest.split_once("  - name: cheap_with").unwrap().1)).unwrap();
    assert_eq!(dbt(&slime, &["docs", "generate"]).code, 0);
    let still = json(&slime, &["mutate", "still_dear"]);
    let still = named(&still, "still_dear");
    assert_eq!((list(still, "silent").len(), &still["never_led_to"]), (3, &Value::from(2)), "{still:#}");

    // the names of the new unit tests and of the columns are ones that dbt can read
    let new = [&["dear", "cheap", "still_dear", "really_dear", "names"][..], &["names"]]
        .map(|models| sin(&slime, &[&["mutate", "--yaml"], models].concat()));
    assert_eq!(new.each_ref().map(|done| (done.out == "unit_tests: []\n", done.code)), [(false, 2), (true, 0)]);
    for done in new {
        std::fs::write(slime.join("models/more.yml"), &done.out).unwrap();
        let tests = dbt(&slime, &["test", "--select", "test_type:unit"]);
        assert_eq!(tests.code, 0, "{}\n{}", done.out, tests.out);
    }
}

fn texts(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

/// What cannot work is said in one line, with what to do about it.
#[test]
fn it_says_what_is_missing() {
    let slime = ready(SLIME, &[]);
    let attic = ready(ATTIC, &[]);
    let nowhere = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for (folder, args, says) in [
        (slime.as_path(), &["chekc"][..], "unknown command chekc"),
        (&slime, &["check", "--fast"], "unknown option --fast"),
        (&slime, &["check", "--states"], "--states needs a value"),
        (&slime, &["check", "--states", "many"], "--states needs a number, not many"),
        (&slime, &["check", "ordres"], "there is no model ordres in the project"),
        (&slime, &["check", "--only", "orders"], "--only needs --against"),
        (&slime, &["check", "--against", "target", "--only", "ordres.tax"], "--only: there is no model ordres in the project"),
        (&slime, &["check", "--against", "target", "--only", "orders.txa"], "--only: orders has no column txa"),
        (&slime, &["same", "orders"], "sin same needs two models"),
        (&attic, &["check", "sales_renamed"], "sales_renamed is ephemeral: its SQL is checked in the models that read it"),
        (
            &attic,
            &["same", "sales_renamed", "renamed"],
            "sin same needs two models, and sales_renamed is ephemeral: make it a view to compare it",
        ),
        (
            nowhere,
            &["check"],
            "cannot read target/manifest.json: No such file or directory (os error 2)\nRun `dbt docs generate` (with dbt 2: `dbt compile --write-catalog`) in your project",
        ),
    ] {
        let done = sin(folder, args);
        assert!(done.code == 1 && done.out.is_empty() && done.err.starts_with(says), "{args:?}\n{}{}", done.out, done.err);
    }
    assert_eq!((sin(&slime, &["--help"]).code, sin(&slime, &[]).code), (0, 1));
    let done = run(env!("CARGO_BIN_EXE_sin"), &slime, &["check"], &[("DUCKDB", "no_such_duckdb")]);
    assert!(done.code == 1 && done.err.starts_with("cannot start `no_such_duckdb`"), "{}", done.err);
}

/// dbt writes only what the last command needs, so some of it can be missing.
#[test]
fn it_says_which_dbt_command_is_missing() {
    let slime = own("commands", SLIME, &[]);
    std::fs::remove_file(slime.join("target/full/manifest.json")).unwrap();
    let done = sin(&slime, &["check", "revenue_by_day"]);
    assert!(done.out.contains("not checked: it is incremental, and the SQL of its full refresh is not there. Run `dbt compile --full-refresh --target-path target/full`"), "{}", done.out);
    assert_eq!(dbt(&slime, &["run"]).code, 0);
    let done = sin(&slime, &["check"]);
    assert!(done.code == 1 && done.err.contains("Run `dbt docs generate`"), "{}", done.err);
}

/// What somebody knows about the data stands in `meta`, and a slip there is no secret.
#[test]
fn meta_says_what_never_happens() {
    let with = |meta: &str| {
        ready(
            KIOSK,
            &[(
                "models/sources.yml",
                "- name: sales\n",
                &format!("- name: sales\n        config: {{meta: {{heresy: {{{meta}}}}}}}\n"),
            )],
        )
    };
    let said = json(&with("never: [late, silent], late: 2 days"), &["check", "merge_newer", "lookback"]);
    for name in ["merge_newer", "lookback"] {
        let events: Vec<&str> = list(&named(&said, name)["runs"], "events").iter().filter_map(|e| e["event"].as_str()).collect();
        assert!(events.contains(&"same") && !events.contains(&"late") && !events.contains(&"silent"), "{name}: {events:?}");
    }
    let said = json(&with("late: 2 days"), &["check", "merge_newer", "lookback"]);
    assert_eq!(
        (&event(named(&said, "merge_newer"), "late")["level"], &event(named(&said, "lookback"), "late")["level"]),
        (&Value::from("open"), &Value::from("survives"))
    );
    for (slip, says) in [
        ("nevre: [late]", "it knows `never`, `late` and `fixed`, not `nevre`"),
        ("engine: ReplacingMergeTree", "it knows `never`, `late` and `fixed`, not `engine`"),
        ("never: [later]", "`never` is a list of first, same, late, undated, behind, change, silent, delete, not [\"later\"]"),
        ("late: soon", "`late` is a time like `3 days`, not \"soon\""),
    ] {
        let done = sin(&with(slip), &["check"]);
        assert!(done.code == 1 && done.err.contains(says), "{slip}\n{}", done.err);
    }
}

/// Databases and runs, drawn by lot: does dbt build the same tables, and do the same tests fail?
#[test]
fn dbt_agrees() {
    let replayed = |project| {
        // dbt 2 brings an older DuckDB. It stops at the logarithm of 0, and of two conditions it looks at another one first. A merge stops
        // there if it gives a new column, and if a run stops halfway, the rows that it has deleted are gone
        let others = [
            ("models/stops/logs.sql", "ln(amount)", "amount"),
            ("models/later/too_much.sql", "error('too much')", "true"),
            ("models/later/more_columns_merged.sql", "is_incremental()", "false"),
            ("models/later/fewer_columns.sql", "not is_incremental()", "true"),
        ];
        let folder = ready(project, if two() && project == ATTIC { &others } else { &[] });
        let args = ["tests/replay.py", folder.to_str().unwrap(), "1"];
        let done = run(&python(), Path::new(env!("CARGO_MANIFEST_DIR")), &args, &[("SIN", env!("CARGO_BIN_EXE_sin"))]);
        assert!(done.code == 0 && done.out.trim_end().ends_with("dbt disagrees 0 times"), "{project}\n{}{}", done.out, done.err);
    };
    std::thread::scope(|all| {
        for project in [SLIME, KIOSK, PATTERNS, ATTIC] {
            all.spawn(move || replayed(project));
        }
    });
}
