//! What dbt already knows: models with their compiled SQL, tables with their types, and tests, which are the promises.
use crate::clickhouse::{self, BLANK, LAST, WHY, WHY_LATER};
use crate::engine::{Engine, Res};
use crate::sql::{Kind, Sql, quote, unquote};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Column {
    pub name: String,
    pub kind: String,
    pub blank: Option<String>, // it never has NULL, because its type has no room for that: what stands there instead, as SQL
}

pub struct Node {
    pub id: String,
    pub name: String,              // `orders`, `raw.orders`, or `orders.v2`
    pub version: Option<String>,   // of a model that has more than one
    pub table: String,             // what stands for it in the SQL: a name in the database, or a file that is read
    pub tags: Vec<String>,         // the same as tokens that can be compared
    pub sql: Res<String>,          // what builds the whole table, or why there is no such thing
    pub again: Option<Res<Again>>, // for an incremental model: what every later run does, or why that is not known
    pub columns: Res<Vec<Column>>, // or why they are not known
    pub parents: Vec<usize>,
    pub fixed: bool,        // reads no data at all, as a calendar does, so it always contains the same
    pub own: bool,          // belongs to this project and not to a package
    pub never: Vec<String>, // what does not happen to its rows, says its `meta: {heresy: {never: […]}}`
    pub late: Option<f64>,  // and how late they can be, in seconds
    pub history: Option<History>,
    pub copies: Vec<String>, // the ephemeral models that it reads: dbt has copied their SQL into it
    pub code: Code,
}

/// What is only good for seeing that something has changed where sin cannot compute it: in a snapshot, a Python model, or later runs of a
/// strategy that it does not know.
#[derive(Clone, Default)]
pub struct Code {
    text: String,                     // what dbt runs, with the same names for the same tables
    how: Vec<(&'static str, String)>, // what the project says about how dbt writes it
    reads: Vec<usize>,
    file: Option<PathBuf>, // of a seed: where its rows are
    stale: bool,           // they are no longer those that dbt has read, of which the text above is the checksum
}

impl Code {
    /// Is it not known which rows a seed had before the change? For a large file dbt writes down no checksum, only where it is.
    fn lost(&self, now: &Code) -> bool {
        self.stale || self.text.starts_with("path ") && self.file.is_some() && self.file == now.file
    }
}

impl Node {
    /// The name without the version, and the version.
    pub fn versioned(&self) -> (&str, Option<&str>) {
        let plain = self.version.as_ref().and_then(|v| self.name.strip_suffix(v.as_str())?.strip_suffix(".v"));
        (plain.unwrap_or(&self.name), self.version.as_deref())
    }

    /// The column that always has the same value as this one. As a rule that is itself, but not in a snapshot.
    pub fn twin(&self, column: usize) -> usize {
        let (Some(history), Ok(columns)) = (&self.history, &self.columns) else { return column };
        let named = |name: &String| columns.iter().position(|c| c.name.eq_ignore_ascii_case(name));
        let same = history.same.iter().any(|name| named(name) == Some(column));
        named(&history.from).filter(|_| same).unwrap_or(column)
    }

    /// What a later run does, with other names for the tables that it reads and for its own.
    fn later(&self, tables: &[(&[String], String)], this: &str) -> Option<Again> {
        let again = self.again.as_ref()?.as_ref().ok()?;
        let tables = [tables, &[(self.tags.as_slice(), this.to_string())]].concat();
        Some(Again { sql: words(&Sql::new(&again.sql).redirect(&tables)).join(" "), ..again.clone() })
    }
}

/// What a line that is about no model alone says.
#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Note,
    Open, // something can go wrong that could not before
    Wrong,
    Missed,
}

/// What is different from an earlier state of the project.
pub struct Change {
    pub pairs: Vec<(usize, usize)>,    // models that may give something else, and their earlier versions
    pub touched: Vec<usize>,           // these models, the new ones, and those with new tests
    pub beside: Vec<(Weight, String)>, // what else is gone, or asks for less than before, or is computed by something else than SQL
    pub gone: Vec<String>,             // the models that are no longer there
    pub bared: Vec<usize>,             // the models behind such a test, which it may have kept something from
}

/// A snapshot has a row for each version of a thing, and the columns that say from when until when it was true.
#[derive(Clone)]
pub struct History {
    pub key: Vec<String>,
    pub from: String,
    pub to: String,
    pub same: Vec<String>,    // the columns in which dbt writes what is in `from`
    pub open: Option<String>, // SQL for the end of the version of today, if that is not NULL
    pub kept: bool,           // what is no longer in the source stays as it was, so every version but the last one has a next one
    pub checked: Vec<String>, // a new version differs in one of these columns; empty if that is not known
    pub dated: bool,          // a version starts when the source says, and not when dbt runs
    pub promises: Vec<Promise>,
    pub taken: Option<(String, usize)>, // the SQL that says what it is taken of, if that is one table
}

impl History {
    /// Does the column say from when or to when a version is true?
    pub fn says(&self, column: &str) -> bool {
        column.eq_ignore_ascii_case(&self.from) || column.eq_ignore_ascii_case(&self.to)
    }
}

/// A later run of an incremental model.
#[derive(Clone, PartialEq)]
pub struct Again {
    pub sql: String,
    pub strategy: String, // append, delete+insert or merge; and with ClickHouse legacy or insert_overwrite
    pub key: Vec<String>, // for insert_overwrite, what tells the partitions apart
    pub list: bool,       // the config has the key as a list, and dbt then compares column by column
    pub others: String,   // what dbt does if its columns are others than those of the table
    pub last: Option<[String; 2]>, // of the rows that agree in the first the table keeps only one, by the order in the second
}

impl Again {
    /// What tells one row from the others.
    pub fn rows(&self) -> &[String] {
        if self.strategy == "insert_overwrite" { &[] } else { &self.key }
    }
}

/// A promise of a kind that everybody knows. Columns are names in lower case.
#[derive(Clone, PartialEq, Debug)]
pub enum Promise {
    NotNull { column: String },
    Unique { columns: Vec<String>, nulls: bool }, // the flag: two NULLs count as the same
    Accepted { column: String, values: Vec<String> },
    Never { column: String, values: Vec<String> },
    Related { columns: Vec<String>, to: usize, fields: Vec<String> },
    Fixed { by: Vec<String>, column: String }, // rows that agree in `by` agree in `column`
    Compared { column: String, sign: &'static str, other: String }, // with a value or with another column, wherever neither is NULL
    Joined { to: usize, on: String, once: Option<Vec<String>> }, // every row finds a partner there, or never two that agree in these
    Apart { columns: Vec<String>, from: usize, fields: Vec<String> }, // what is here is not there
    // the model makes this of the columns, whatever is in them, by this expression: one of the values, or anything if there are none
    Gives { columns: Vec<String>, what: String, how: String, values: Vec<String> },
    Filled, // the table has rows
    Passes, // the same test that the model has to pass
}

impl Promise {
    /// Everything in it that names columns.
    pub fn texts(&self) -> Vec<&str> {
        match self {
            Promise::NotNull { column } | Promise::Accepted { column, .. } | Promise::Never { column, .. } => vec![column],
            Promise::Unique { columns, .. } | Promise::Gives { columns, .. } => columns.iter().map(String::as_str).collect(),
            Promise::Related { columns, fields, .. } | Promise::Apart { columns, fields, .. } => {
                columns.iter().chain(fields).map(String::as_str).collect()
            }
            Promise::Fixed { by, column } => by.iter().chain([column]).map(String::as_str).collect(),
            Promise::Compared { column, other, .. } => vec![column, other],
            Promise::Joined { on, .. } => vec![on],
            Promise::Filled | Promise::Passes => vec![],
        }
    }

    /// The second table that it is about.
    pub fn other(&self) -> Option<usize> {
        match self {
            Promise::Related { to: other, .. } | Promise::Joined { to: other, .. } | Promise::Apart { from: other, .. } => {
                Some(*other)
            }
            _ => None,
        }
    }
}

pub struct Test {
    pub name: String,
    pub node: Option<usize>, // the model that it is written under, or the last one that it reads
    pub home: Option<usize>, // the model that is asked about it: the same one, unless only a change of another one can make it fail
    pub reads: Vec<usize>,
    pub promise: Option<Promise>, // nothing for a test in SQL of its own, or with thresholds of its own
    pub narrow: Option<Promise>,  // what it promises of some of the rows, those with its `where`
    pub sql: String,
    pub fails: String,         // what is counted, `count(*)` as a rule
    pub wrong: String,         // which count is an error, `!= 0` as a rule
    pub limit: Option<u64>,    // how many rows dbt looks at
    pub error: bool,           // or only a warning
    pub unfit: Option<String>, // why sin cannot run its SQL
}

/// A unit test of dbt: a few rows for the tables that a model reads, and the rows that have to come out.
pub struct Unit {
    pub name: String,
    pub node: Option<usize>,
    pub given: Vec<(usize, Value)>, // the rows as a list, or as SQL that gives them
    pub expect: Value,
    pub unfit: Option<String>, // why only dbt can run it
    asks: String,              // everything that somebody wrote down
}

pub struct Project {
    pub nodes: Vec<Node>,
    pub copied: Vec<String>, // the ephemeral models, whose SQL dbt copies into those that read them
    pub tests: Vec<Test>,
    pub units: Vec<Unit>,
    pub strays: Vec<String>, // why some of the tests are a question to no model
}

/// This writes manifest.json with the SQL of all models, and catalog.json with their columns.
const DOCS: &str = "`dbt docs generate` (with dbt 2: `dbt compile --write-catalog`)";

impl Project {
    pub fn read(target: &Path) -> Res<Project> {
        let file = |name: &str| {
            let path = target.join(name);
            let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            serde_json::from_str::<Value>(&text).map_err(|e| format!("{} is not JSON: {e}", path.display()))
        };
        let help = format!("Run {DOCS} in your project.");
        let mut manifest = file("manifest.json").map_err(|e| format!("{e}\n{help}"))?;
        let mut catalog = file("catalog.json").map_err(|e| format!("{e}\n{help}"))?;
        let mut whole = file("full/manifest.json").ok();
        let adapter = text(&manifest["metadata"]["adapter_type"]);
        let clickhouse = adapter == "clickhouse";
        match adapter.as_str() {
            "duckdb" => {}
            "clickhouse" => clickhouse::adapt(&mut manifest, whole.as_mut(), &mut catalog)?,
            other => {
                return Err(format!("This project runs on {other}. Heresy checks projects that run on DuckDB or ClickHouse."));
            }
        }
        let project = text(&manifest["metadata"]["project_name"]);

        let mut raw: Vec<(&String, &Value)> = vec![];
        for list in ["sources", "nodes"] {
            raw.extend(
                manifest[list]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(_, n)| n["relation_name"].is_string() || n["resource_type"] == "model"),
            );
        }
        let copied = |n: &Value| n["resource_type"] == "model" && n["config"]["materialized"] == "ephemeral";
        let own = |n: &Value| n["package_name"] == project.as_str();
        let copies = raw.iter().filter(|(_, n)| copied(n) && own(n)).map(|(_, n)| text(&n["name"])).collect();
        let hidden: HashMap<&str, String> =
            raw.iter().filter(|(_, n)| copied(n)).map(|(id, n)| (id.as_str(), text(&n["name"]))).collect();
        raw.retain(|(_, n)| n["resource_type"] != "test" && !copied(n));
        // dbt lists the files as the disk does, and the answer has to be the same everywhere
        raw.sort_by_cached_key(|(_, n)| (n["resource_type"] != "source", text(&n["original_file_path"])));
        let index: HashMap<&str, usize> = raw.iter().enumerate().map(|(i, (id, _))| (id.as_str(), i)).collect();
        let nodes = raw.iter().map(|(id, n)| {
            let known = [&catalog["nodes"][*id], &catalog["sources"][*id]].into_iter().find(|c| c.is_object());
            let written = n["columns"].as_object().into_iter().flatten().filter(|(_, c)| c["data_type"].is_string());
            let columns: Vec<Column> = match known {
                Some(c) => {
                    let mut list: Vec<&Value> = c["columns"].as_object().into_iter().flatten().map(|(_, c)| c).collect();
                    list.sort_by_key(|c| c["index"].as_i64());
                    let blank = |c: &Value| c[BLANK].as_str().map(str::to_string);
                    list.into_iter()
                        .map(|c| Column { name: text(&c["name"]), kind: text(&c["type"]), blank: blank(c) })
                        .collect()
                }
                None => written.map(|(name, c)| Column { name: name.clone(), kind: text(&c["data_type"]), blank: None }).collect(),
            };
            let (sql, again) = built(n, whole.as_ref().map(|w| &w["nodes"][*id]), clickhouse);
            let vows = vows(n, clickhouse && n["resource_type"] == "source")?;
            let history = history(n, &columns);
            let version = said(&n["version"]);
            let name = match &version {
                _ if n["resource_type"] == "source" => format!("{}.{}", text(&n["source_name"]), text(&n["name"])),
                Some(v) => format!("{}.v{v}", text(&n["name"])),
                None => text(&n["name"]),
            };
            Ok(Node {
                id: id.to_string(),
                table: text(&n["relation_name"]),
                tags: tags(&text(&n["relation_name"])),
                sql,
                again,
                columns: if columns.is_empty() {
                    Err(format!(
                        "the columns of {name} are not known: it was not there when dbt wrote catalog.json, maybe because `dbt build` had stopped before it"
                    ))
                } else {
                    Ok(columns)
                },
                name,
                version,
                parents: vec![],
                fixed: false,
                never: vows.never,
                late: vows.late,
                history,
                own: n["resource_type"] == "model" && own(n),
                copies: before(n).filter_map(|id| hidden.get(id).cloned()).collect(),
                code: code(n),
            })
        });
        let mut nodes = nodes.collect::<Res<Vec<Node>>>()?;
        // What a model reads is what its compiled SQL names: an ephemeral model has been copied into it by then. Two sources can be one table,
        // and then the first of them stands for both, or the model that makes it.
        let mut places: HashMap<Vec<String>, usize> = HashMap::new();
        for i in 0..nodes.len() {
            let first = *places.entry(nodes[i].tags.clone()).or_insert(i);
            if nodes[first].id.starts_with("source.") && !nodes[i].id.starts_with("source.") {
                places.insert(nodes[i].tags.clone(), i);
            }
            let (never, late) = (nodes[i].never.clone(), nodes[i].late);
            if first != i {
                nodes[first].never.extend(never);
                nodes[first].late = nodes[first].late.or(late);
            }
        }
        for i in 0..nodes.len() {
            let later = nodes[i].again.as_ref().and_then(|a| a.as_ref().ok()).map(|a| a.sql.clone());
            for text in nodes[i].sql.clone().ok().into_iter().chain(later) {
                let sql = Sql::new(&text);
                for (from, to) in sql.tables() {
                    let tags = sql.tags(from, to);
                    if sql.reads_file(from) && !places.contains_key(&tags) {
                        places.insert(tags.clone(), nodes.len());
                        nodes.push(untold(&sql, from, to));
                    }
                    if let Some(p) = places.get(&tags).filter(|p| **p != i && !nodes[i].parents.contains(p)) {
                        let p = *p;
                        nodes[i].parents.push(p);
                    }
                }
            }
            nodes[i].parents.sort_unstable();
            let Some((_, n)) = raw.get(i) else { continue };
            let mut reads: Vec<usize> = before(n).filter_map(|id| index.get(id).copied()).collect();
            if let Some(sql) = n["compiled_code"].as_str() {
                let known = Sql::new(sql);
                let tables: Vec<(Vec<String>, usize)> = known
                    .tables()
                    .into_iter()
                    .filter_map(|(from, to)| Some((known.tags(from, to), *places.get(&known.tags(from, to))?)))
                    .collect();
                if let Some(history) = &mut nodes[i].history {
                    history.taken = tables.first().filter(|_| tables.len() == 1).map(|one| (sql.to_string(), one.1));
                }
                if nodes[i].code.text == sql {
                    let names: Vec<(&[String], String)> =
                        tables.iter().map(|(tags, t)| (tags.as_slice(), quote(&nodes[*t].id))).collect();
                    nodes[i].code.text = words(&known.redirect(&names)).join(" ");
                }
                reads.extend(tables.iter().map(|t| t.1));
            }
            nodes[i].code.reads = reads;
        }
        let mut tests: Vec<&Value> = manifest["nodes"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(_, n)| n)
            .filter(|n| n["resource_type"] == "test" && n["config"]["enabled"] != false)
            .collect();
        tests.sort_by_cached_key(|n| text(&n["original_file_path"]));
        let mute = tests.iter().filter(|n| !n["compiled_code"].is_string()).count();
        if mute > 0 {
            return Err(format!("The SQL of {mute} tests is not in {}. {help}", target.join("manifest.json").display()));
        }
        for sql in tests.iter().filter_map(|n| n["compiled_code"].as_str()).map(Sql::new) {
            for (from, to) in sql.tables().into_iter().filter(|t| sql.reads_file(t.0)) {
                places.entry(sql.tags(from, to)).or_insert_with(|| {
                    nodes.push(untold(&sql, from, to));
                    nodes.len() - 1
                });
            }
        }
        call_files(&mut nodes);
        let root = Some(target.join("..")).filter(|r| r.join("dbt_project.yml").exists()).unwrap_or(".".into());
        describe(&mut nodes, &root)?;
        // where there are real sources, a seed is a list that somebody wrote; without any, the seeds stand for the sources
        let reads_source = |n: &Value| n["resource_type"] == "model" && before(n).any(|id| id.starts_with("source."));
        let sourced = nodes.len() > raw.len() || raw.iter().any(|(_, n)| reads_source(n));
        let mut engine = None;
        for (i, (_, n)) in raw.iter().enumerate().filter(|(_, (_, n))| n["resource_type"] == "seed") {
            if !vows(n, false)?.fixed.unwrap_or(sourced) {
                continue;
            }
            let file = text(&n["original_file_path"]);
            let places = [Path::new(&text(&n["root_path"])), root.as_path()].map(|r| r.join(&file));
            // nothing if it is not there or too large to be such a list
            let file = places.into_iter().find(|p| std::fs::metadata(p).is_ok_and(|m| m.len() < 4_000_000));
            let engine = match &mut engine {
                Some(engine) => engine,
                none => none.insert(Engine::open(&root)?),
            };
            let rows = file.as_ref().zip(nodes[i].columns.as_ref().ok());
            if let Some(sql) = rows.and_then(|(file, columns)| planted(engine, n, columns, file)) {
                nodes[i].sql = Ok(sql);
            }
            let [name, sum] = ["name", "checksum"].map(|key| text(&n["checksum"][key]));
            nodes[i].code.stale = name == "sha256" && file.as_ref().is_some_and(|file| !checksums(engine, file).contains(&sum));
            nodes[i].code.file = file.and_then(|f| f.canonicalize().ok());
            nodes[i].code.text = format!("{name} {sum}");
        }
        // without a version, `ref` means the latest one
        let mut called: HashMap<String, usize> = nodes.iter().enumerate().map(|(i, n)| (n.name.clone(), i)).collect();
        for (i, (_, n)) in
            raw.iter().enumerate().filter(|(_, (_, n))| !n["version"].is_null() && n["version"] == n["latest_version"])
        {
            called.insert(text(&n["name"]), i);
        }
        let units = units(&manifest, &nodes, &places, &called);
        let mut project = Project { nodes, copied: copies, tests: vec![], units, strays: vec![] };
        let mut place = vec![0; project.nodes.len()];
        for (i, n) in project.order().into_iter().enumerate() {
            place[n] = i;
            project.nodes[n].fixed =
                project.nodes[n].sql.is_ok() && project.nodes[n].parents.iter().all(|p| project.nodes[*p].fixed);
        }
        let mut strays = vec![];
        let tests = tests.into_iter().filter_map(|n| {
            let sql = n["compiled_code"].as_str()?.trim().trim_end_matches(';').to_string();
            let known = Sql::new(&sql);
            let mut reads: Vec<usize> =
                known.tables().into_iter().filter_map(|(from, to)| places.get(&known.tags(from, to)).copied()).collect();
            reads.sort_by_key(|r| place[*r]);
            reads.dedup();
            // dbt says for a test on a model where it is written, and for one on a source only in the text of its first argument
            let named = Sql::new(n["test_metadata"]["kwargs"]["model"].as_str().unwrap_or_default());
            let named: Vec<String> =
                (0..named.tokens.len()).filter(|i| named.kind(*i) == Some(Kind::Text)).map(|i| unquote(named.raw(i))).collect();
            let attached = n["attached_node"].as_str().and_then(|id| index.get(id)).copied();
            let attached = attached.or_else(|| called.get(&named.join(".")).copied());
            let attached = attached.and_then(|n| places.get(&project.nodes[n].tags).copied()).filter(|n| reads.contains(n));
            let fails = n["config"]["fail_calc"].as_str().unwrap_or("count(*)").to_string();
            let wrong = n["config"]["error_if"].as_str().unwrap_or("!= 0").to_string();
            let never = n["config"]["limit"].as_u64() == Some(0);
            let plain = fails == "count(*)" && wrong == "!= 0" && !never;
            let whole = n["config"]["where"].is_null();
            let own = |r: &usize| project.nodes[*r].own;
            let last = reads.iter().rev().copied().find(own).or(reads.last().copied());
            // one next to a source can say something about a model, as `relationships` does, and then it is a question to that model
            let home = attached.filter(own).or(last);
            let hidden = n["attached_node"].as_str().and_then(|id| hidden.get(id));
            match hidden {
                Some(name) if !home.is_some_and(|h| own(&h)) => {
                    strays.push(format!("the test {} is not checked: {name} is ephemeral, so it has no table", text(&n["name"])));
                }
                _ if reads.is_empty() => {
                    strays.push(format!("the test {} is not checked: it reads nothing that dbt knows", text(&n["name"])))
                }
                _ => {}
            }
            let unfit = n[WHY].as_str().map(str::to_string);
            let asks = attached.filter(|_| plain && unfit.is_none()).and_then(|node| promise(n, node, &reads));
            let (promise, narrow) = if whole { (asks, None) } else { (None, asks) };
            Some(Test {
                name: text(&n["name"]),
                node: attached.or(last),
                home,
                promise,
                narrow,
                reads,
                sql,
                fails,
                wrong,
                limit: n["config"]["limit"].as_u64(),
                error: !text(&n["config"]["severity"]).eq_ignore_ascii_case("warn"),
                unfit,
            })
        });
        project.tests = tests.collect();
        project.strays = strays;
        Ok(project)
    }

    /// Puts the earlier version beside every model whose SQL has changed, and beside all that are made from one. Where nothing has changed,
    /// both read the same tables. What only a later run does differently moves nothing in the models behind it.
    pub fn compare(&mut self, old: &Project) -> Change {
        let mut change = Change { pairs: vec![], touched: vec![], beside: vec![], gone: vec![], bared: vec![] };
        let present = self.nodes.len();
        let same = |now: &Project, id: &str| now.nodes[..present].iter().position(|n| n.id == id);
        let mut at = vec![0; old.nodes.len()]; // what stands here for a node of the old project
        for o in old.order() {
            let before = &old.nodes[o];
            let tables: Vec<(&[String], String)> =
                before.parents.iter().map(|p| (old.nodes[*p].tags.as_slice(), self.nodes[at[*p]].table.clone())).collect();
            let sql = before.sql.as_ref().map(|sql| Sql::new(sql).redirect(&tables)).map_err(String::clone);
            let table = format!("\"sin before\".{}", quote(&before.id));
            at[o] = self.nodes.len();
            if let Some(now) = same(self, &before.id) {
                let (Ok(old), Ok(new), false) = (&sql, &self.nodes[now].sql, before.code.lost(&self.nodes[now].code)) else {
                    at[o] = now;
                    continue;
                };
                let new = Sql::new(new).redirect(&self.own_names(now));
                if words(old) == words(&new) {
                    at[o] = now;
                    let after = &self.nodes[now];
                    let later = [before.later(&tables, "this"), after.later(&self.own_names(now), "this")];
                    let known = later.iter().any(Option::is_some) || before.again.is_none();
                    if later[0] == later[1] && (known || before.code.text == after.code.text && before.code.how == after.code.how)
                    {
                        continue;
                    }
                }
                self.nodes[now].sql = Ok(new); // now both have the same names for the same tables
                change.pairs.push((now, self.nodes.len()));
            }
            let mut parents: Vec<usize> = before.parents.iter().map(|p| at[*p]).collect();
            parents.sort_unstable();
            self.nodes.push(Node {
                id: format!("{} before", before.id),
                name: format!("{} before", before.name),
                version: None,
                tags: tags(&table),
                again: before.later(&tables, &table).map(Ok),
                table,
                sql,
                columns: before.columns.clone(),
                fixed: before.fixed,
                parents,
                own: false,
                never: before.never.clone(),
                late: before.late,
                history: before.history.clone(),
                copies: vec![],
                code: Code::default(),
            });
        }
        // a test that is gone or asks for less notices less
        let asks = |project: &Project, t: &Test| {
            let tables: Vec<(&[String], String)> =
                t.reads.iter().map(|r| (project.nodes[*r].tags.as_slice(), quote(&project.nodes[*r].id))).collect();
            (words(&Sql::new(&t.sql).redirect(&tables)), t.fails.clone(), t.wrong.clone(), t.limit)
        };
        let mut weaker = vec![];
        for t in &old.tests {
            // it may have another name now
            if self.tests.iter().any(|now| (now.error || !t.error) && asks(self, now) == asks(old, t)) {
                continue;
            }
            let what = match self.tests.iter().find(|now| now.name == t.name) {
                None if t.error => "is gone",
                None => "is gone, but it only warned",
                Some(now) if t.error && !now.error => "only warns now",
                _ => "asks for something else now",
            };
            let weight = if t.error { Weight::Open } else { Weight::Note };
            change.beside.push((weight, format!("the test {} {what}", t.name)));
            weaker.extend(t.node.filter(|_| t.error).and_then(|n| same(self, &old.nodes[n].id)));
        }
        let behind: HashSet<usize> = weaker.into_iter().flat_map(|n| self.below(n)).collect();
        change.bared = behind.into_iter().filter(|n| self.nodes[*n].own).collect();
        for u in &old.units {
            let (gone, what) = match self.units.iter().find(|now| now.name == u.name) {
                None => (Weight::Open, "is gone"),
                Some(now) if now.asks != u.asks => (Weight::Note, "asks for something else now"),
                _ => continue,
            };
            change.beside.push((gone, format!("the unit test {} {what}", u.name)));
        }
        let mut other = vec![];
        for before in &old.nodes {
            let Some(now) = same(self, &before.id) else {
                change.gone.extend(before.own.then(|| before.name.clone()));
                continue;
            };
            let after = &self.nodes[now];
            let lost = before.code.lost(&after.code);
            if before.sql.is_ok() && after.sql.is_ok() && !lost {
                continue;
            }
            let kind = before.id.split('.').next().unwrap_or("model");
            let how: Vec<&str> = after.code.how.iter().filter(|a| !before.code.how.contains(a)).map(|a| a.0).collect();
            let (weight, what) = if !how.is_empty() {
                (Weight::Open, format!("has another {} now", how.join(", ")))
            } else if before.code.text != after.code.text && (kind != "seed" || !before.code.text.is_empty()) {
                (Weight::Missed, format!("has other {} now", if kind == "seed" { "rows" } else { "SQL" }))
            } else if lost && !before.code.stale {
                (Weight::Missed, "may have other rows now, of which dbt says nothing because its file is so large".to_string())
            } else if before.code.reads.iter().any(|p| at[*p] >= present) {
                (Weight::Missed, "reads something that has changed".to_string())
            } else {
                continue;
            };
            other.push(now);
            let mut moved = vec![now];
            loop {
                let more = |n: &usize| self.nodes[*n].parents.iter().chain(&self.nodes[*n].code.reads).any(|p| moved.contains(p));
                let next: Vec<usize> = (0..present).filter(|n| !moved.contains(n) && more(n)).collect();
                if next.is_empty() {
                    break;
                }
                moved.extend(next);
            }
            let names: Vec<&str> =
                moved[1..].iter().filter(|n| self.nodes[**n].own).map(|n| self.nodes[*n].name.as_str()).collect();
            let behind = match names.len() {
                0 => String::new(),
                1..=8 => format!(" and in {}", names.join(", ")),
                n => format!(" and in {} and {} more models", names[..8].join(", "), n - 8),
            };
            let why = before.sql.as_ref().err().filter(|_| after.sql.is_ok());
            let why = why.map_or(String::new(), |why| format!(". Of the earlier version it is not known, because {why}"));
            let why = if kind == "seed" {
                ". The rows of before are not there: compare with a target folder that is still beside its seeds".to_string()
            } else {
                why
            };
            change
                .beside
                .push((weight, format!("the {kind} {} {what}: what that moves in it{behind} is not checked{why}", before.name)));
        }
        for (now, before) in &change.pairs {
            let told = |file: &str| format!("{} reads {file} with other options now", self.nodes[*now].name);
            change.beside.extend(self.apart(*now, *before, told));
        }
        let fresh = self
            .tests
            .iter()
            .filter(|t| !old.tests.iter().any(|o| o.name == t.name && o.error == t.error && asks(old, o) == asks(self, t)))
            .filter_map(|t| t.node);
        let new = (0..present).filter(|n| !old.nodes.iter().any(|o| o.id == self.nodes[*n].id));
        let all = change.pairs.iter().map(|p| p.0).chain(fresh).chain(new).chain(other);
        change.touched = all.filter(|n| self.nodes[*n].own).collect();
        change
    }

    /// The files that both read, but with other options. The rows are made up once for each way of reading, so the two can see different ones.
    pub fn apart(&self, node: usize, other: usize, told: impl Fn(&str) -> String) -> Vec<(Weight, String)> {
        let files = |n: usize| self.nodes[n].parents.iter().filter_map(|p| Some((*p, path(&self.nodes[*p].id)?)));
        let apart = |(p, file): &(usize, Vec<String>)| files(other).all(|o| o.0 != *p) && files(other).any(|o| o.1 == *file);
        let line = |(p, _): (usize, _)| {
            let told = told(&self.nodes[p].name);
            let what = format!("{told}. To sin these are two files, so a difference that it shows may not exist");
            (Weight::Missed, what)
        };
        files(node).filter(apart).map(line).collect()
    }

    /// A changed model can break the test of one that it has nothing to do with, but that reads both. Then it is asked there.
    pub fn adopt(&mut self, asked: &[usize], pairs: &[(usize, usize)]) {
        for test in self.tests.iter_mut().filter(|t| t.node.is_none_or(|n| !asked.contains(&n))) {
            test.home = test.reads.iter().rev().copied().find(|r| asked.contains(r) && pairs.iter().any(|p| p.0 == *r));
        }
    }

    /// The version of a model before the change, if it is another one.
    pub fn earlier(&self, node: usize) -> Option<usize> {
        let id = format!("{} before", self.nodes[node].id);
        self.nodes.iter().position(|n| n.id == id)
    }

    /// The models that are made from this one.
    pub fn below(&self, node: usize) -> Vec<usize> {
        let mut found = vec![];
        for n in self.order() {
            if self.nodes[n].parents.iter().any(|p| *p == node || found.contains(p)) {
                found.push(n);
            }
        }
        found
    }

    /// The tables of a model under their own names, written the way `compare` writes them.
    fn own_names(&self, node: usize) -> Vec<(&[String], String)> {
        self.nodes[node].parents.iter().map(|p| (self.nodes[*p].tags.as_slice(), self.nodes[*p].table.clone())).collect()
    }

    /// Parents before children.
    pub fn order(&self) -> Vec<usize> {
        fn visit(nodes: &[Node], i: usize, seen: &mut [bool], order: &mut Vec<usize>) {
            if !std::mem::replace(&mut seen[i], true) {
                nodes[i].parents.iter().for_each(|p| visit(nodes, *p, seen, order));
                order.push(i);
            }
        }
        let (mut seen, mut order) = (vec![false; self.nodes.len()], vec![]);
        (0..self.nodes.len()).for_each(|i| visit(&self.nodes, i, &mut seen, &mut order));
        order
    }
}

/// The tokens of a query, without its layout and its comments.
fn words(sql: &str) -> Vec<String> {
    let sql = Sql::new(sql);
    (0..sql.tokens.len()).map(|i| sql.raw(i).to_string()).collect()
}

fn tags(table: &str) -> Vec<String> {
    let sql = Sql::new(table);
    sql.tags(0, sql.tokens.len())
}

/// A file that a model reads without telling dbt about it.
fn untold(sql: &Sql, from: usize, to: usize) -> Node {
    let table = &sql.text[sql.tokens[from].a..sql.tokens[to - 1].b];
    let path = (from..to).find(|i| sql.kind(*i) == Some(Kind::Text)).map_or_else(|| sql.low(from), |i| unquote(sql.raw(i)));
    Node {
        id: format!("file {table}"),
        name: path,
        version: None,
        table: table.to_string(),
        tags: sql.tags(from, to),
        sql: Err("it is a file".into()),
        again: None,
        columns: Err(String::new()),
        parents: vec![],
        fixed: false,
        own: false,
        never: vec![],
        late: None,
        history: None,
        copies: vec![],
        code: Code::default(),
    }
}

/// Which files are read: `'orders.csv'`, or `['a.csv', 'b.csv']` of `read_csv(['a.csv', 'b.csv'], header = true)`.
fn path(id: &str) -> Option<Vec<String>> {
    let sql = Sql::new(id.strip_prefix("file ")?);
    if !sql.is(1, "(") {
        return Some(sql.tags(0, 1));
    }
    let end = sql.close(1);
    Some(sql.tags(2, (2..end).find(|i| sql.is(*i, ",") && sql.tokens[*i].depth == sql.tokens[2].depth).unwrap_or(end)))
}

/// A file is called by the end of its path, if that tells it from the others: `orders.csv`, or `new/orders.csv` next to `old/orders.csv`, or
/// `orders/*.parquet`.
fn call_files(nodes: &mut [Node]) {
    let files: Vec<usize> = (0..nodes.len()).filter(|n| nodes[*n].id.starts_with("file ")).collect();
    let paths: Vec<String> = files.iter().map(|n| format!("/{}", nodes[*n].name)).collect();
    for (n, path) in files.into_iter().zip(&paths) {
        let enough = |end: &&str| !end.starts_with("/*") && paths.iter().all(|p| p == path || !p.ends_with(end));
        if let Some(end) = path.rmatch_indices('/').map(|(i, _)| &path[i..]).find(enough) {
            nodes[n].name = end[1..].to_string();
        }
    }
}

/// What dbt knows that a node reads.
fn before(n: &Value) -> impl Iterator<Item = &str> {
    n["depends_on"]["nodes"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// What dbt writes down as the checksum of a file: that of its text without the space around it. Some versions take every end of a line for
/// the same one, and others do not.
fn checksums(engine: &mut Engine, file: &Path) -> Vec<String> {
    let blank = "' ' || array_to_string([chr(c) for c in [9, 10, 11, 12, 13, 28, 29, 30, 31, 133, 160]], '')";
    let lines = "replace(replace(content, chr(13) || chr(10), chr(10)), chr(13), chr(10))";
    let sum = |of: &str| format!("sha256(trim({of}, {blank}))");
    let file = crate::sql::text(&file.to_string_lossy());
    let rows = engine.ask(&format!("select [{}, {}] as sums from read_text({file})", sum("content"), sum(lines)));
    rows.iter().flatten().flat_map(|row| row["sums"].as_array().into_iter().flatten().map(text)).collect()
}

/// The rows of a seed as SQL, read the way dbt-duckdb reads them.
fn planted(engine: &mut Engine, n: &Value, columns: &[Column], file: &Path) -> Option<String> {
    let read = format!(
        "select * from read_csv({}, header = true, all_varchar = true, delim = {}, nullstr = ['', 'null', 'NULL', 'Null'])",
        crate::sql::text(&file.to_string_lossy()),
        crate::sql::text(n["config"]["delimiter"].as_str().unwrap_or(","))
    );
    let mut rows = engine.ask(&read).ok()?;
    for row in &mut rows {
        *row = row.as_object()?.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.clone())).collect();
        if columns.iter().any(|c| row.get(c.name.to_ascii_lowercase()).is_none()) {
            return None;
        }
    }
    let cell = |v: &Value| v.as_str().map_or("null".to_string(), crate::sql::text);
    let row = |row: &Value| {
        format!("({})", columns.iter().map(|c| cell(&row[c.name.to_ascii_lowercase()])).collect::<Vec<_>>().join(", "))
    };
    let names: Vec<String> = (0..columns.len()).map(|i| format!("_sin_c{i}")).collect();
    let typed = |(c, n): (&Column, &String)| {
        let value = format!("cast({n} as {})", c.kind);
        let value = c.blank.as_ref().map_or(value.clone(), |blank| format!("coalesce({value}, {blank})"));
        format!("{value} as {}", quote(&c.name))
    };
    let casts: Vec<String> = columns.iter().zip(&names).map(typed).collect();
    let (all, none) = if rows.is_empty() {
        (vec![format!("({})", vec!["null"; columns.len()].join(", "))], " where false")
    } else {
        (rows.iter().map(row).collect(), "")
    };
    Some(format!("select {} from (values {}) _sin_t({}){none}", casts.join(", "), all.join(", "), names.join(", ")))
}

/// Asks DuckDB for the columns of the files. Paths start where the project is.
fn describe(nodes: &mut [Node], root: &Path) -> Res<()> {
    let mut engine = None;
    let file = |n: &&mut Node| n.tags.first().is_some_and(|t| t.starts_with('\'')) || n.tags.get(1).is_some_and(|t| t == "(");
    for node in nodes.iter_mut().filter(|n| n.columns.is_err()).filter(file) {
        if engine.is_none() {
            engine = Some(Engine::open(root)?);
        }
        let rows = engine.as_mut().unwrap().ask(&format!("describe select * from {}", node.table));
        let columns = |rows: Vec<Value>| {
            let column = |c: &Value| Column { name: text(&c["column_name"]), kind: text(&c["column_type"]), blank: None };
            rows.iter().map(column).collect()
        };
        node.columns =
            rows.map(columns).map_err(|e| format!("DuckDB cannot read {}: {}", node.name, e.lines().next().unwrap_or_default()));
    }
    Ok(())
}

/// What `meta: {heresy: {…}}` says about a table.
#[derive(Default)]
struct Vows {
    never: Vec<String>,
    late: Option<f64>,
    fixed: Option<bool>, // a seed: whether its rows are always those of its file
}

fn vows(n: &Value, clickhouse_source: bool) -> Res<Vows> {
    const NEVER: [&str; 8] = ["first", "same", "late", "undated", "behind", "change", "silent", "delete"];
    let said = [&n["config"]["meta"]["heresy"], &n["meta"]["heresy"]].into_iter().find(|m| !m.is_null()).unwrap_or(&Value::Null);
    let mut vows = Vows::default();
    let not = |what: String| Err(format!("`meta: {{heresy: …}}` of {}: {what}", text(&n["name"])));
    for (key, value) in said.as_object().into_iter().flatten() {
        match key.as_str() {
            "never" => {
                vows.never = value.as_array().into_iter().flatten().map(text).collect();
                if vows.never.is_empty() || vows.never.iter().any(|v| !NEVER.contains(&v.as_str())) {
                    return not(format!("`never` is a list of {}, not {value}", NEVER.join(", ")));
                }
            }
            "late" => match value.as_str().and_then(crate::values::seconds) {
                Some(seconds) => vows.late = Some(seconds),
                None => return not(format!("`late` is a time like `3 days`, not {value}")),
            },
            "fixed" if value.is_boolean() => vows.fixed = value.as_bool(),
            "fixed" => return not(format!("`fixed` is true or false, not {value}")),
            // what ClickHouse does to the rows of a source
            "engine" | "order_by" | "partition_by" if clickhouse_source => {}
            _ if clickhouse_source => {
                return not(format!("it knows `never`, `late`, `fixed`, `engine`, `order_by` and `partition_by`, not `{key}`"));
            }
            _ => return not(format!("it knows `never`, `late` and `fixed`, not `{key}`")),
        }
    }
    Ok(vows)
}

/// The SQL that builds a table from nothing, and what a later run of an incremental model does.
fn built(n: &Value, whole: Option<&Value>, clickhouse: bool) -> (Res<String>, Option<Res<Again>>) {
    let kind = text(&n["config"]["materialized"]);
    let sql = n["compiled_code"].as_str().map(str::to_string);
    let not = |why: &str| (Err(why.to_string()), None);
    match (text(&n["resource_type"]).as_str(), kind.as_str()) {
        ("model", _) if n["language"] == "python" => return not("it is a Python model"),
        ("model", _) if n[WHY].is_string() => return not(&text(&n[WHY])),
        ("model", "incremental") => {}
        ("model", _) if hooked(n).is_some() => return not(&hooked(n).unwrap()),
        ("model", "view" | "table" | "external" | "materialized_view") => {
            return (sql.ok_or_else(|| format!("it has no compiled SQL. Run {DOCS}")), None);
        }
        ("model", _) => return not(&format!("the materialization {kind} is not supported yet")),
        (kind, _) => return not(&format!("it is a {kind}")),
    }
    if let Some(why) = hooked(n) {
        return not(&why);
    }
    // dbt compiles only one of the two forms at a time
    let Some(first) = whole.and_then(|w| w["compiled_code"].as_str()) else {
        return not(
            "it is incremental, and the SQL of its full refresh is not there. Run `dbt compile --full-refresh --target-path target/full`",
        );
    };
    let config = &n["config"];
    if config["full_refresh"] == false {
        return not("its config says that it is never rebuilt, so nobody can say what it should contain");
    }
    if config["full_refresh"] == true {
        return (Ok(first.to_string()), None);
    }
    let (key, list) = key(config);
    let strategy = match config["incremental_strategy"].as_str().unwrap_or("default") {
        "default" if key.is_empty() => "append",
        "default" => "delete+insert",
        named => named,
    };
    const SPECIAL: [&str; 9] = [
        "incremental_predicates",
        "predicates",
        "merge_clauses",
        "merge_update_columns",
        "merge_exclude_columns",
        "merge_update_condition",
        "merge_insert_condition",
        "merge_on_using_columns",
        "merge_update_set_expressions",
    ];
    let empty = [Value::Null, Value::Array(vec![]), Value::Object(serde_json::Map::new())];
    let strategies = if clickhouse {
        &["append", "delete+insert", "legacy", "insert_overwrite"][..]
    } else {
        &["append", "delete+insert", "merge"][..]
    };
    let again = match (sql, SPECIAL.into_iter().find(|key| !empty.contains(&config[*key]))) {
        (None, _) => Err("it has no compiled SQL".to_string()),
        (_, Some(key)) => Err(format!("its config has {key}, which is not supported yet")),
        _ if n[WHY_LATER].is_string() => Err(text(&n[WHY_LATER])),
        _ if !strategies.contains(&strategy) => Err(format!("the strategy {strategy} is not supported yet")),
        (Some(again), _) if again == first && text(&n["raw_code"]).contains("is_incremental") => {
            let run = format!("run `dbt build` and then {DOCS}. If a test stops `dbt build` before it, `dbt run` makes it");
            Err(format!("the table did not exist when dbt compiled it: {run}"))
        }
        (Some(again), _) => {
            let others = config["on_schema_change"].as_str().unwrap_or("ignore").to_string();
            let last = n[LAST].as_array().map(|two| [text(&two[0]), text(&two[1])]);
            Ok(Again { sql: again, strategy: strategy.to_string(), key, list, others, last })
        }
    };
    (Ok(first.to_string()), Some(again))
}

/// What tells the rows apart, and whether the config has it as a list.
fn key(config: &Value) -> (Vec<String>, bool) {
    match &config["unique_key"] {
        Value::String(key) => (vec![key.clone()], false),
        Value::Array(keys) => (keys.iter().map(text).collect(), true),
        _ => (vec![], false),
    }
}

fn history(n: &Value, columns: &[Column]) -> Option<History> {
    let config = (n["resource_type"] == "snapshot").then_some(&n["config"])?;
    let key = key(config).0.iter().map(|k| names(k)).collect::<Option<Vec<_>>>()?.concat();
    let called = |name: &str| config["snapshot_meta_column_names"][name].as_str().unwrap_or(name).to_ascii_lowercase();
    let [from, to, updated, id, deleted] =
        ["dbt_valid_from", "dbt_valid_to", "dbt_updated_at", "dbt_scd_id", "dbt_is_deleted"].map(called);
    let told = config["hard_deletes"] == "new_record"; // that something is gone, in a version of its own
    let mut same = vec![updated];
    if config["strategy"] == "timestamp" && !told {
        same.extend(config["updated_at"].as_str().map(str::to_ascii_lowercase));
    }
    let own = [&from, &to, &same[0], &id];
    let mut checked: Vec<String> = match &config["check_cols"] {
        _ if config["strategy"] != "check" => vec![],
        Value::Array(list) => list.iter().map(|c| text(c).to_ascii_lowercase()).collect(),
        _ => columns.iter().map(|c| c.name.to_ascii_lowercase()).filter(|c| !key.contains(c) && !own.contains(&c)).collect(),
    };
    if told && !checked.is_empty() && !checked.contains(&deleted) {
        checked.push(deleted);
    }
    let kept = config["hard_deletes"] != "invalidate" && config["invalidate_hard_deletes"] != true;
    let open = config["dbt_valid_to_current"].as_str().map(str::to_string);
    let promises = vec![Promise::NotNull { column: id.clone() }, Promise::Unique { columns: vec![id], nulls: false }];
    let dated = config["strategy"] == "timestamp";
    (!key.is_empty()).then_some(History { key, from, to, same, open, kept, checked, dated, promises, taken: None })
}

/// What somebody wrote about a node, as far as it decides what dbt puts into its table.
fn code(n: &Value) -> Code {
    const HOW: [&str; 27] = [
        "materialized",
        "engine",
        "order_by",
        "partition_by",
        "strategy",
        "unique_key",
        "updated_at",
        "check_cols",
        "hard_deletes",
        "invalidate_hard_deletes",
        "dbt_valid_to_current",
        "snapshot_meta_column_names",
        "incremental_strategy",
        "on_schema_change",
        "full_refresh",
        "event_time",
        "batch_size",
        "lookback",
        "begin",
        "pre-hook",
        "post-hook",
        "incremental_predicates",
        "merge_update_columns",
        "merge_exclude_columns",
        "merge_clauses",
        "merge_update_condition",
        "merge_insert_condition",
    ];
    let how = HOW.map(|key| (key, n["config"][key].to_string())).to_vec();
    // dbt compiles one of the two forms of an incremental model, and writes more than the model into a Python one
    let [written, made] = ["raw_code", "compiled_code"].map(|key| text(&n[key]));
    let plain = n["language"] != "python" && n["config"]["materialized"] != "incremental" && !made.is_empty();
    Code { text: if plain { made } else { written }, how, reads: vec![], file: None, stale: false }
}

/// What a hook does to the rows, if it does more than grant rights or build an index. One that runs before the model may also change what its
/// SQL means, as `set timezone` does.
fn hooked(n: &Value) -> Option<String> {
    const CHANGE: [&str; 8] = ["insert", "update", "delete", "merge", "truncate", "alter", "drop", "replace"];
    const IDLE: [&str; 6] = ["threads", "worker_threads", "memory_limit", "max_memory", "temp_directory", "enable_progress_bar"];
    let hooks = ["pre-hook", "post-hook"]
        .into_iter()
        .flat_map(|key| n["config"][key].as_array().into_iter().flatten().map(move |h| (key, h)));
    let mut hooks = hooks.filter_map(|(key, hook)| Some((key, Sql::new(hook["sql"].as_str().or(hook.as_str())?))));
    hooks.find_map(|(key, sql)| {
        if sql.says("this") && CHANGE.into_iter().any(|word| sql.says(word)) {
            return Some("a hook changes its rows, and sin does not run hooks".to_string());
        }
        let sets = sql.says("set") && !sql.says("update") || sql.says("pragma");
        let sets = key == "pre-hook" && sets && !IDLE.into_iter().any(|word| sql.says(word));
        sets.then(|| "a hook changes a setting before it runs, and sin does not run hooks".to_string())
    })
}

/// The unit tests of dbt. One that changes more than the rows of the tables is only known by its name.
fn units(manifest: &Value, nodes: &[Node], places: &HashMap<Vec<String>, usize>, called: &HashMap<String, usize>) -> Vec<Unit> {
    let named = |name: &str| places.get(&nodes[*called.get(name)?].tags).copied();
    // `source('raw', 'orders')`, `ref('orders')`, or `ref('orders', v=2)`
    let input = |text: &str| {
        let sql = Sql::new(text);
        let version = (2..sql.tokens.len()).find(|i| sql.is(i - 1, "=") && (sql.is(i - 2, "v") || sql.is(i - 2, "version")));
        let said = (0..version.unwrap_or(sql.tokens.len())).filter(|i| matches!(sql.kind(*i), Some(Kind::Text | Kind::Quoted)));
        let said: Vec<String> = said.map(|i| unquote(sql.raw(i))).collect();
        let name = if sql.is(0, "source") { said.join(".") } else { said.last()?.clone() };
        named(&version.map_or(name.clone(), |i| format!("{name}.v{}", unquote(sql.raw(i)))))
    };
    let unit = |n: &Value| {
        let changed = |what: &str| n["overrides"][what].as_object().into_iter().flatten().collect::<Vec<_>>();
        let tables: Vec<(String, Value)> =
            n["given"].as_array().into_iter().flatten().map(|g| (text(&g["input"]), g["rows"].clone())).collect();
        let unfit = if n[WHY].is_string() {
            Some(text(&n[WHY]))
        } else if changed("macros").iter().any(|(name, value)| *name != "is_incremental" || **value != false) {
            Some("it changes what a macro says".to_string())
        } else if !changed("vars").is_empty() || !changed("env_vars").is_empty() {
            Some("it changes variables".to_string())
        } else {
            tables.iter().find(|t| input(&t.0).is_none()).map(|t| format!("it gives rows to {}", t.0))
        };
        Unit {
            name: text(&n["name"]),
            node: named(&said(&n["version"]).map_or(text(&n["model"]), |v| format!("{}.v{v}", text(&n["model"])))),
            given: tables.into_iter().filter_map(|(name, rows)| Some((input(&name)?, rows))).collect(),
            expect: n["expect"]["rows"].clone(),
            unfit,
            asks: [&n["model"], &n["given"], &n["expect"], &n["overrides"]].map(Value::to_string).join("\n"),
        }
    };
    let all = manifest["unit_tests"].as_object().into_iter().flatten().map(|(_, n)| n);
    let mut all: Vec<Unit> = all.filter(|n| n["config"]["enabled"] != false).map(unit).collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

/// The four tests that come with dbt, and the well known one for several columns.
fn promise(n: &Value, node: usize, reads: &[usize]) -> Option<Promise> {
    let meta = &n["test_metadata"];
    let given = |key: &str| meta["kwargs"][key].as_str().or(meta["kwargs"]["arguments"][key].as_str()).map(str::to_string);
    let list = |key: &str| {
        let values = meta["kwargs"][key].as_array().or(meta["kwargs"]["arguments"][key].as_array())?;
        Some(values.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect::<Vec<_>>())
    };
    let columns = names(&given("column_name").or(n["column_name"].as_str().map(str::to_string)).unwrap_or_default())?;
    let one = || if columns.len() == 1 { Some(columns[0].clone()) } else { None };
    match meta["name"].as_str()? {
        "not_null" => Some(Promise::NotNull { column: one()? }),
        "unique" if !columns.is_empty() => Some(Promise::Unique { columns, nulls: false }),
        "unique_combination_of_columns" => {
            let columns = list("combination_of_columns")?.iter().map(|c| names(c)).collect::<Option<Vec<_>>>()?;
            Some(Promise::Unique { columns: columns.into_iter().flatten().collect(), nulls: true })
        }
        // dbt puts them between quotes as they are, so somebody has written `it''s`
        "accepted_values" => {
            let values = list("values")?.into_iter().map(|v| v.replace("''", "'")).collect();
            Some(Promise::Accepted { column: one()?, values })
        }
        "relationships" => {
            let to = reads.iter().copied().find(|r| *r != node).unwrap_or(node);
            Some(Promise::Related { columns: vec![one()?], to, fields: vec![names(&given("field")?)?.pop()?] })
        }
        _ => None,
    }
}

/// `order_id` or `order_id || '-' || line_no`: the columns, or nothing when it is more than columns glued together.
fn names(text: &str) -> Option<Vec<String>> {
    let sql = Sql::new(text);
    let mut names = vec![];
    for i in 0..sql.tokens.len() {
        match sql.kind(i) {
            Some(Kind::Word) if i % 2 == 0 => names.push(sql.low(i)),
            Some(Kind::Quoted) if i % 2 == 0 => names.push(unquote(sql.raw(i)).to_ascii_lowercase()),
            Some(Kind::Text) if i % 2 == 0 => {}
            _ if i % 2 == 1 && sql.is(i, "||") => {}
            _ => return None,
        }
    }
    Some(names)
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// A version, which can be a number or a word.
fn said(version: &Value) -> Option<String> {
    Some(version).filter(|v| !v.is_null()).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
}
