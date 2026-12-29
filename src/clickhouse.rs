//! A dbt project that runs on ClickHouse. The check always runs in DuckDB, so all of its SQL is written down again for DuckDB before anything
//! else reads it, and the columns get the types that DuckDB has for those of ClickHouse. What has no exact counterpart is not checked, and the
//! reason is told.
mod calls;
mod fits;
mod functions;
pub mod kinds;
mod parse;
mod translate;

use crate::engine::Res;
use kinds::{Kind, Type};
use parse::Expr;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use translate::{Columns, Last, Relation, Writer};

/// What `adapt` writes beside a query that has no counterpart: the reason. For a later run of an incremental model it is another key.
pub const WHY: &str = "sin cannot say";
pub const WHY_LATER: &str = "sin cannot say later";
/// What it writes beside the type of a column that never has NULL: what ClickHouse puts there instead.
pub const BLANK: &str = "blank";
/// And beside the later SQL: how the rows are told apart of which the table keeps only the last one, and which one that is.
pub const LAST: &str = "keeps the last";

struct Tables {
    known: HashMap<Vec<String>, Relation>, // by the name that ClickHouse has for them
    ids: HashMap<String, Vec<String>>,
}

/// Which rows ClickHouse drops when it merges the parts of a table: all but the last one of those that agree in the sorting key.
struct Merge {
    last: Last,
    parts: Vec<Expr>, // what lies in two partitions is never merged
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// Rewrites what dbt has written about a project: every query, the names of the tables, and the types of their columns.
pub fn adapt(manifest: &mut Value, mut whole: Option<&mut Value>, catalog: &mut Value) -> Res<()> {
    let mut tables = tables(manifest, catalog)?;
    let order = order(manifest);
    let nulls = nulls(manifest, whole.as_deref(), &tables, &order);
    // a model that is not in the database yet has the columns that its SQL gives
    for id in &order {
        let node = &manifest["nodes"][id];
        if tables.known[&tables.ids[id]].columns.is_empty()
            && let Ok((_, columns)) = written(node, full(node, whole.as_deref()), &tables, nulls)
        {
            tables.known.get_mut(&tables.ids[id]).unwrap().columns = columns;
        }
    }
    for id in &order {
        for (key, value) in model(&manifest["nodes"][id], whole.as_deref(), &tables, nulls) {
            match (key.as_str(), value, &mut whole) {
                ("config", Value::Object(all), _) => {
                    all.into_iter().for_each(|(key, value)| manifest["nodes"][id]["config"][key] = value)
                }
                ("full_code", value, Some(whole)) => whole["nodes"][id]["compiled_code"] = value,
                (_, value, _) => manifest["nodes"][id][key] = value,
            }
        }
    }
    for (_, node) in manifest["nodes"].as_object_mut().into_iter().flatten() {
        if node["resource_type"] == "test" || node["resource_type"] == "snapshot" {
            others(node, &tables, nulls);
        }
    }
    for (_, unit) in manifest["unit_tests"].as_object_mut().into_iter().flatten() {
        rows(unit, &tables, nulls);
    }
    for list in ["sources", "nodes"] {
        for (id, node) in manifest[list].as_object_mut().into_iter().flatten() {
            let Some(path) = tables.ids.get(id) else { continue };
            let relation = &tables.known[path];
            node["relation_name"] = relation.name.iter().map(|part| crate::sql::quote(part)).collect::<Vec<_>>().join(".").into();
            let columns = relation.columns.iter().enumerate().map(|(i, (name, of))| {
                let plain = opaque(of);
                let mut column = json!({"name": name, "index": i + 1, "type": plain.duck().unwrap_or("VARCHAR".into())});
                if !of.null {
                    column[BLANK] = plain.blank().unwrap_or("''".into()).into();
                }
                (name.clone(), column)
            });
            let columns: Map<String, Value> = columns.collect();
            if !columns.is_empty() {
                catalog[list][id] = json!({"columns": columns});
            }
        }
    }
    Ok(())
}

/// The type for a column of which sin only knows that it has values: they are taken for texts that nobody looks into.
fn opaque(of: &Type) -> Type {
    let inside = |of: &Type| Box::new(opaque(of));
    let kind = match &of.kind {
        Kind::Other(_) | Kind::Interval(_) => Kind::Text,
        Kind::Array(one) => Kind::Array(inside(one)),
        Kind::Map(key, value) => Kind::Map(inside(key), inside(value)),
        Kind::Tuple(parts) => Kind::Tuple(parts.iter().map(|(name, of)| (name.clone(), opaque(of))).collect()),
        kind => kind.clone(),
    };
    Type { kind, ..of.clone() }
}

/// Every table that dbt knows, with its columns: those in the database, or else those that somebody has written down.
fn tables(manifest: &Value, catalog: &Value) -> Res<Tables> {
    let mut tables = Tables { known: HashMap::new(), ids: HashMap::new() };
    let mut low = HashSet::new();
    for list in ["nodes", "sources"] {
        for (id, node) in manifest[list].as_object().into_iter().flatten() {
            let Some(name) = node["relation_name"].as_str() else { continue };
            let path: Vec<String> = parse::Lexed::new(name).tokens.into_iter().map(|t| t.text).filter(|t| t != ".").collect();
            if path.is_empty() || path.iter().any(String::is_empty) {
                return Err(format!("{id} has an empty relation name"));
            }
            tables.ids.insert(id.clone(), path.clone());
            let mut columns: Vec<(i64, String, Type)> = catalog[list][id]["columns"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(_, c)| {
                    (c["index"].as_i64().unwrap_or_default(), text(&c["name"]).to_string(), Type::read(text(&c["type"])))
                })
                .collect();
            columns.sort_by_key(|c| c.0);
            let mut columns: Columns = columns.into_iter().map(|(_, name, of)| (name, of)).collect();
            if columns.is_empty() {
                let said = node["columns"].as_object().into_iter().flatten();
                let said = said.filter_map(|(name, c)| Some((name.clone(), Type::read(c["data_type"].as_str()?))));
                columns = said.collect();
            }
            // a source can be a table that a model makes, and then what is said of the model counts
            if tables.known.get(&path).is_some_and(|other| !other.columns.is_empty()) {
                continue;
            }
            // DuckDB takes `Orders` and `orders` for the same table
            let mut own = path.clone();
            while !low.insert(own.join(".").to_lowercase()) {
                own.last_mut().unwrap().push('_');
            }
            let last = if list == "sources" {
                merge(node).map_err(|why| format!("{id}: {why}"))?
            } else {
                // A model with an unsupported engine gets its own reason in `model`.
                merge(node).ok().flatten()
            }
            .map(|merge| merge.last);
            let outside = node["resource_type"] == "source" && !text(&node["database"]).is_empty();
            tables.known.insert(path, Relation { name: own, columns, last, outside });
        }
    }
    Ok(tables)
}

/// What the engine of a table does to rows with the same sorting key. A source says it as a model does, in its `meta: {heresy: …}`.
fn merge(node: &Value) -> Res<Option<Merge>> {
    let config = if node["resource_type"] == "source" { said(node) } else { &node["config"] };
    let Some(engine) = config["engine"].as_str().filter(|engine| !engine.trim().is_empty()) else { return Ok(None) };
    let odd = || format!("sin cannot read its engine `{engine}`");
    let (name, args) = match parse::list(engine).map_err(|_| odd())?.pop() {
        Some(Expr::Call(call)) => (call.name.clone(), call.args.clone()),
        Some(Expr::Name(path)) if path.len() == 1 => (path[0].clone(), vec![]),
        _ => return Err(odd()),
    };
    let plain = name.trim_start_matches("Replicated").trim_start_matches("Shared");
    match plain {
        "MergeTree" | "Memory" | "Log" | "TinyLog" | "StripeLog" => return Ok(None),
        "ReplacingMergeTree" => {}
        _ => return Err(format!("the engine {plain} is not supported yet")),
    }
    // `ReplicatedReplacingMergeTree('/tables/orders', '{replica}', version)`
    let mut args = args.into_iter().filter(|arg| !matches!(arg, Expr::Text(_)));
    let mut column = || match args.next() {
        None => Ok(None),
        Some(Expr::Name(path)) if path.len() == 1 => Ok(Some(path[0].clone())),
        _ => Err(odd()),
    };
    let (version, deleted) = (column()?, column()?);
    if args.next().is_some() {
        return Err(odd());
    }
    if node["resource_type"] == "source" && config["order_by"].is_null() {
        return Err("a ReplacingMergeTree source needs its sorting key in `meta.heresy.order_by`".into());
    }
    Ok(Some(Merge {
        last: Last { key: listed(&config["order_by"])?, version, deleted },
        parts: listed(&config["partition_by"])?,
    }))
}

/// What somebody wrote about a node for sin.
fn said(node: &Value) -> &Value {
    [&node["config"]["meta"]["heresy"], &node["meta"]["heresy"]].into_iter().find(|m| !m.is_null()).unwrap_or(&Value::Null)
}

/// The expressions in a config like `order_by`, which is a list, or a text with commas and maybe brackets around it.
fn listed(config: &Value) -> Res<Vec<Expr>> {
    let text = match config {
        Value::String(text) => text.clone(),
        Value::Array(list) => list.iter().map(text).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    };
    if text.trim().is_empty() {
        return Ok(vec![]);
    }
    let flat = |expr: Expr| match expr {
        Expr::Call(call) if call.name == "tuple" => call.args.clone(),
        other => vec![other],
    };
    Ok(parse::list(&text)?.into_iter().flat_map(flat).collect())
}

/// The models, those that others read first.
fn order(manifest: &Value) -> Vec<String> {
    fn visit(nodes: &Value, id: &str, seen: &mut HashSet<String>, order: &mut Vec<String>) {
        let node = &nodes[id];
        if node.is_null() || !seen.insert(id.to_string()) {
            return;
        }
        for before in node["depends_on"]["nodes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            visit(nodes, before, seen, order);
        }
        if node["resource_type"] == "model" && node["relation_name"].is_string() {
            order.push(id.to_string());
        }
    }
    let (mut seen, mut order) = (HashSet::new(), vec![]);
    for (id, _) in manifest["nodes"].as_object().into_iter().flatten() {
        visit(&manifest["nodes"], id, &mut seen, &mut order);
    }
    order
}

/// The SQL that builds the whole table.
fn full<'a>(node: &'a Value, whole: Option<&'a Value>) -> Option<&'a str> {
    if incremental(node) {
        whole.and_then(|w| w["nodes"][text(&node["unique_id"])]["compiled_code"].as_str())
    } else {
        node["compiled_code"].as_str()
    }
}

fn incremental(node: &Value) -> bool {
    text(&node["config"]["materialized"]).ends_with("incremental")
}

/// Whether a missing row of a join gives NULL everywhere, says the config of a model.
fn asked(node: &Value) -> Option<bool> {
    match &node["config"]["query_settings"]["join_use_nulls"] {
        Value::Null => None,
        Value::Bool(yes) => Some(*yes),
        Value::Number(n) => Some(n.as_i64() != Some(0)),
        other => Some(!["0", "false"].contains(&text(other))),
    }
}

/// The same for the whole project. It stands in no file that dbt writes, but the types of the tables show it.
fn nulls(manifest: &Value, whole: Option<&Value>, tables: &Tables, order: &[String]) -> bool {
    let mut votes = 0;
    for node in order.iter().map(|id| &manifest["nodes"][id]) {
        let Some(sql) = full(node, whole).filter(|sql| asked(node).is_none() && sql.to_ascii_lowercase().contains("join")) else {
            continue;
        };
        let Some(path) = tables.ids.get(text(&node["unique_id"])) else { continue };
        let known = &tables.known[path].columns;
        let fits = |nulls: bool| {
            let found = written(node, Some(sql), tables, nulls);
            !known.is_empty() && found.is_ok_and(|(_, found)| unlike(&found, known).is_none())
        };
        votes += i32::from(fits(true)) - i32::from(fits(false));
    }
    votes > 0
}

/// One query for DuckDB, and its columns.
fn written(node: &Value, sql: Option<&str>, tables: &Tables, nulls: bool) -> Res<(String, Columns)> {
    let sql = sql.ok_or("it has no compiled SQL")?;
    let find = |path: &[String]| tables.known.get(path);
    Writer::new(&find, asked(node).unwrap_or(nulls)).query(&parse::query(sql)?, true)
}

/// What is different between the columns that sin reads from the SQL and those that the table has.
fn unlike(found: &Columns, known: &Columns) -> Option<String> {
    let has = |all: &Columns, name: &str| all.iter().any(|c| c.0 == name);
    if let Some((name, _)) = found.iter().find(|c| !has(known, &c.0)) {
        return Some(format!("its SQL gives a column {name}, and its table in ClickHouse has none"));
    }
    if let Some((name, _)) = known.iter().find(|c| !has(found, &c.0)) {
        return Some(format!("its table in ClickHouse has a column {name}, and sin does not find it in its SQL"));
    }
    let other = |(name, of): &(String, Type)| {
        known.iter().find(|c| c.0 == *name).filter(|c| !c.1.like(of)).map(|c| (name.clone(), of.clone(), c.1.clone()))
    };
    let (name, of, there) = found.iter().find_map(other)?;
    Some(format!("sin takes its column {name} for {}, and in ClickHouse it is {}", of.name(), there.name()))
}

/// What changes in a model.
fn model(node: &Value, whole: Option<&Value>, tables: &Tables, nulls: bool) -> Map<String, Value> {
    let mut new = Map::new();
    let kind = match text(&node["config"]["materialized"]) {
        "distributed_table" => "table",
        "distributed_incremental" => "incremental",
        "materialized_view" => {
            let whole = node["config"]["refreshable"].is_object() && node["config"]["refreshable"]["append"] != true;
            if !whole {
                new.insert(
                    WHY.into(),
                    "it is a materialized view, which works on each insert alone, and that is not supported yet".into(),
                );
                return new;
            }
            "table"
        }
        kind @ ("view" | "table" | "incremental") => kind,
        // which materializations there are is told elsewhere
        _ => return new,
    };
    new.insert("config".into(), json!({"materialized": kind}));
    let Some(path) = tables.ids.get(text(&node["unique_id"])) else {
        new.insert(WHY.into(), "its manifest entry has no matching unique_id".into());
        return new;
    };
    let relation = &tables.known[path];
    let stale = "Build it again. If it is up to date, that is a mistake in sin: please report it";
    let first = full(node, whole);
    let made = merge(node).and_then(|merge| {
        let (sql, columns) = written(node, first, tables, nulls)?;
        match unlike(&columns, &relation.columns) {
            Some(what) => Err(format!("{what}. {stale}")),
            None => Ok((merge, sql)),
        }
    });
    let (merge, sql) = match made {
        Ok(made) => made,
        // that it is not there is told elsewhere
        Err(why) => {
            new.extend(first.map(|_| (WHY.to_string(), why.into())));
            return new;
        }
    };
    let find = |path: &[String]| tables.known.get(path);
    let keeps = merge.map(|merge| {
        let own: Vec<String> = [merge.last.key, merge.parts]
            .concat()
            .iter()
            .map(|e| Writer::new(&find, false).alone(e, &relation.columns))
            .collect::<Res<_>>()?;
        let newest = merge.last.version.map_or(String::new(), |v| format!("{} desc", translate::ident(&v)));
        Ok::<_, String>((own.join(", "), newest))
    });
    let sql = match &keeps {
        None => Ok(sql),
        Some(Ok((by, newest))) => {
            let by = if by.is_empty() { String::new() } else { format!("partition by {by}") };
            let newest = if newest.is_empty() { String::new() } else { format!(" order by {newest}") };
            Ok(format!("select * from ({sql}) qualify row_number() over ({}) = 1", format!("{by}{newest}").trim()))
        }
        Some(Err(why)) => Err(why.clone()),
    };
    match sql {
        Err(why) => drop(new.insert(WHY.into(), why.into())),
        Ok(sql) if !incremental(node) => drop(new.insert("compiled_code".into(), sql.into())),
        Ok(sql) => {
            new.insert("full_code".into(), sql.into());
            match again(node, tables, relation, nulls) {
                Err(why) => drop(new.insert(WHY_LATER.into(), why.into())),
                Ok((sql, config)) => {
                    new.insert("compiled_code".into(), sql.into());
                    config.into_iter().for_each(|(key, value)| new["config"][key] = value);
                    if let Some(Ok((by, newest))) = keeps {
                        new.insert(LAST.into(), json!([by, newest]));
                    }
                }
            }
        }
    }
    new
}

/// What a later run of an incremental model does: its SQL, and the strategy as sin knows it.
fn again(node: &Value, tables: &Tables, relation: &Relation, nulls: bool) -> Res<(String, Vec<(&'static str, Value)>)> {
    let config = &node["config"];
    let named = text(&config["incremental_strategy"]).replace('+', "_");
    let key = listed(&config["unique_key"])?;
    let strategy = match named.as_str() {
        _ if config["inserts_only"] == true => "append",
        "" | "default" if key.is_empty() => "append",
        // `use_lw_deletes` in the profile makes this one delete+insert. For a key without NULL both do the same
        "" | "default" | "legacy" => "legacy",
        "delete_insert" => "delete+insert",
        "append" | "insert_overwrite" => named.as_str(),
        _ => return Err(format!("the strategy {} is not supported yet", text(&config["incremental_strategy"]))),
    };
    if key.is_empty() && ["legacy", "delete+insert"].contains(&strategy) {
        return Err(format!("its strategy {strategy} needs a unique_key"));
    }
    let by = if strategy == "insert_overwrite" { listed(&config["partition_by"])? } else { key };
    if by.is_empty() && strategy == "insert_overwrite" {
        return Err("its strategy insert_overwrite needs a partition_by".into());
    }
    let find = |path: &[String]| tables.known.get(path);
    let plain = by.iter().all(|e| matches!(e, Expr::Name(path) if path.len() == 1));
    let by: Vec<String> = by.iter().map(|e| Writer::new(&find, false).alone(e, &relation.columns)).collect::<Res<_>>()?;
    if !plain && by.len() > 1 {
        return Err("a unique_key or a partition_by with several expressions is not supported yet".into());
    }
    let key = if plain { json!(by) } else { json!(by.concat()) };
    let (sql, columns) = written(node, node["compiled_code"].as_str(), tables, nulls)?;
    let sql = fill(sql, &columns, &relation.columns, strategy == "append")?;
    Ok((sql, vec![("incremental_strategy", strategy.into()), ("unique_key", key)]))
}

/// The rows of a later run as the table takes them: a column that has no room for NULL gets what ClickHouse writes there. A column that is
/// not there gets the same, but only `append` gives the names of its columns.
fn fill(sql: String, found: &Columns, table: &Columns, named: bool) -> Res<String> {
    if let Some((name, _)) = found.iter().find(|c| named && !table.iter().any(|t| t.0 == c.0)) {
        return Err(format!("a later run gives a column {name}, which the table does not have, so ClickHouse refuses it"));
    }
    let of = |name: &str| table.iter().find(|c| c.0 == name).map(|c| &c.1);
    let blank = |of: &Type| of.blank().map_err(|what| parse::missing(&format!("the type {what}")));
    let tight = |c: &&(String, Type)| c.1.null && of(&c.0).is_some_and(|there| !there.null);
    let mut items = vec![];
    let changed: Vec<String> = found
        .iter()
        .filter(tight)
        .map(|(name, _)| Ok(format!("coalesce({0}, {1}) as {0}", translate::ident(name), blank(of(name).unwrap())?)))
        .collect::<Res<_>>()?;
    items.push(if changed.is_empty() { "*".to_string() } else { format!("* replace ({})", changed.join(", ")) });
    for (name, of) in table.iter().filter(|t| named && !found.iter().any(|c| c.0 == t.0)) {
        items.push(format!("{} as {}", blank(of)?, translate::ident(name)));
    }
    Ok(if items == ["*"] { sql } else { format!("select {} from ({sql})", items.join(", ")) })
}

/// What changes in a test or a snapshot.
fn others(node: &mut Value, tables: &Tables, nulls: bool) {
    match written(node, node["compiled_code"].as_str(), tables, nulls) {
        Ok((sql, _)) => node["compiled_code"] = sql.into(),
        Err(why) if node["resource_type"] == "test" => {
            if node["compiled_code"].is_string() {
                node[WHY] = why.into();
            }
        }
        Err(_) => node["compiled_code"] = Value::Null,
    }
    // the end of the version of today
    if let Some(open) = node["config"]["dbt_valid_to_current"].as_str() {
        let find = |path: &[String]| tables.known.get(path);
        let sql = parse::list(open).and_then(|all| Writer::new(&find, false).alone(all.first().unwrap_or(&Expr::Null), &vec![]));
        match sql {
            Ok(sql) => node["config"]["dbt_valid_to_current"] = sql.into(),
            // without its key, a snapshot is a table like any other
            Err(_) => node["config"]["unique_key"] = Value::Null,
        }
    }
}

/// The rows of a unit test that are written as SQL.
fn rows(unit: &mut Value, tables: &Tables, nulls: bool) {
    let mut why = None;
    let mut one = |rows: &mut Value| {
        if let Some(sql) = rows.as_str() {
            match written(&Value::Null, Some(sql), tables, nulls) {
                Ok((sql, _)) => *rows = sql.into(),
                Err(e) => why = Some(e),
            }
        }
    };
    unit["given"].as_array_mut().into_iter().flatten().for_each(|given| one(&mut given["rows"]));
    one(&mut unit["expect"]["rows"]);
    if let Some(why) = why {
        unit[WHY] = why.into();
    }
}
