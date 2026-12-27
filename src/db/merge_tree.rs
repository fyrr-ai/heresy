//! How rows lie on the disk of ClickHouse, in its own words: partitions, sorting, indexes, projections, codecs, time to live.
//! ClickHouse knows what they mean. Looked at here is only what would make a number wrong.

use super::Kept;
use crate::ast::Own;
use crate::fault::{Fault, Result};
use crate::native::{Name, Storage, names, split, storage, without_quotes};
use crate::show::fingerprint;

const FIX: &str = "`stored click\"\"\"PARTITION BY toYYYYMM(day) ORDER BY (day, id); ADD INDEX by_shop shop TYPE set(100)\"\"\"`";

/// `(day, id)` or `day`: its parts.
fn elements(clause: &str) -> Vec<&str> {
    let bare = clause.strip_prefix("tuple").map_or(clause, str::trim_start);
    // the parenthesis that opens first closes last
    let whole = bare.starts_with('(') && matches!(split(bare, b')')[..], [_, ""]);
    split(if whole { &bare[1..bare.len() - 1] } else { clause }, b',').into_iter().map(str::trim).filter(|e| !e.is_empty()).collect()
}

/// Rows that are gone after a while: `day + INTERVAL 1 YEAR`, with the condition behind WHERE.
fn deletes(ttl: &str) -> Vec<(String, Option<String>)> {
    let mut out = vec![];
    for one in split(ttl, b',') {
        let words = names(one, true);
        let word = |w: &str| words.iter().find(|n| !n.quoted && n.name.eq_ignore_ascii_case(w));
        // moved to another disk or packed tighter: still there
        if word("TO").is_some() || word("RECOMPRESS").is_some() {
            continue;
        }
        let end = word("DELETE").or(word("WHERE")).or(word("GROUP")).map_or(one.len(), |n| n.from);
        out.push((one[..end].trim().to_string(), word("WHERE").map(|n| one[n.to..].trim().to_string())));
    }
    out
}

/// It is written for something that keeps every table in one way.
pub fn nothing_to_choose(own: &Own) -> Fault {
    Fault::new(own.span, format!("`{}` has nothing to choose here", own.engine)).rule("stored").fix(format!("{FIX}; DuckDB leaves it out"))
}

/// What it says, if nothing in it can make a number wrong. `thing`: these rows are read by other numbers.
pub fn read(own: &Own, key: &[String], thing: Option<&str>) -> Result<Storage> {
    let no = |what: String| Fault::new(own.span, what).rule("stored");
    if own.pieces.iter().any(|p| !matches!(p, crate::ast::Piece::Text(_))) {
        return Err(no("no `{ }` here: write the names of the columns".into()).fix(FIX.to_string()));
    }
    let s = storage(&own.text()).map_err(|e| no(e).fix(FIX.to_string()))?;
    if let Some(engine) = s.clause("ENGINE").map(|e| e.split('(').next().unwrap_or_default().trim())
        && !engine.ends_with("ReplacingMergeTree")
    {
        return Err(no(format!("`{engine}` does not know which version of a row is the last one"))
            .why("a refresh writes only what changed, as a new version of the row")
            .fix("a table of the family of ReplacingMergeTree; for any other engine write an `object` that reads this table"));
    }
    if let Some(order) = s.clause("ORDER BY") {
        let parts: Vec<String> = elements(order).into_iter().map(without_quotes).collect();
        if let Some(k) = key.iter().find(|k| !parts.contains(k)) {
            return Err(no(format!("`{k}` is missing in ORDER BY"))
                .why("rows with the same sorting key are versions of one row for the engine: all but one would vanish")
                .fix(format!("ORDER BY ({})", elements(order).into_iter().map(str::to_string).chain([k.clone()]).collect::<Vec<_>>().join(", "))));
        }
    }
    for a in &s.after {
        let word = a.split_whitespace().next().unwrap_or_default().to_uppercase();
        if !matches!(word.as_str(), "ADD" | "MODIFY" | "MATERIALIZE" | "COMMENT") {
            return Err(no(format!("`{word}` is nothing that a new table needs")).fix("behind the first `;` stand ADD INDEX, ADD PROJECTION, ADD CONSTRAINT, MODIFY COLUMN, MODIFY SETTING"));
        }
    }
    if let Some(name) = thing {
        let ttl = s.clause("TTL").map(deletes).unwrap_or_default();
        let later = s.after.iter().any(|a| names(a, true).iter().any(|n| !n.quoted && n.name.eq_ignore_ascii_case("TTL")));
        if !ttl.is_empty() || later {
            return Err(no(format!("rows of `{name}` that are gone would be missing in every number made of them"))
                .why("a day that changes again would be added up from what is left of it")
                .fix("say TTL at the tables that people read; here only `TTL ... TO VOLUME` or `RECOMPRESS`"));
        }
    }
    Ok(s)
}

/// The columns that it speaks of. `has`: is there a column of this name?
pub fn columns(own: &Own, has: &dyn Fn(&str) -> bool) -> Vec<String> {
    let text = own.text();
    let mut out: Vec<String> = vec![];
    for n in names(&text, true) {
        let name = without_quotes(&n.name);
        if is_column(&text, &n) && has(&name) && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn is_column(text: &str, n: &Name) -> bool {
    n.quoted || !text[n.to..].trim_start().starts_with('(')
}

/// `name`: what this column is called in the table; `key`: the sorting key if none is written.
pub fn kept(own: &Own, key: &[String], name: &dyn Fn(&str) -> Option<String>) -> Kept {
    let text = own.text();
    let mut said = String::new();
    let mut from = 0;
    for n in names(&text, true) {
        if let Some(to) = Some(without_quotes(&n.name)).filter(|_| is_column(&text, &n)).and_then(|w| name(&w)) {
            said += &text[from..n.from];
            said += &to;
            from = n.to;
        }
    }
    said += &text[from..];
    let s = storage(&said).expect("read before");
    let engine = s.clause("ENGINE").unwrap_or("ReplacingMergeTree");
    let (engine, args) = engine.split_once('(').map_or((engine, ""), |(e, a)| (e.trim(), a.trim_end().trim_end_matches(')').trim()));
    let args: Vec<&str> = split(args, b',').into_iter().map(str::trim).filter(|a| !a.is_empty() && !matches!(*a, "_v" | "_gone")).chain(["_v", "_gone"]).collect();
    let mut make = String::new();
    let order = if key.is_empty() { "tuple()".to_string() } else { format!("({})", key.join(", ")) };
    for c in ["PARTITION BY", "PRIMARY KEY", "ORDER BY", "SAMPLE BY", "TTL"] {
        if let Some(v) = s.clause(c).or((c == "ORDER BY").then_some(order.as_str())) {
            make += &format!(" {c} {v}");
        }
    }
    let settings = s.clause("SETTINGS").unwrap_or_default();
    make += &format!(" SETTINGS {}", [settings, if settings.contains("allow_nullable_key") { "" } else { "allow_nullable_key = 1" }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
    if let Some(c) = s.clause("COMMENT") {
        make += &format!(" COMMENT {c}");
    }
    let own: Vec<&str> = args.iter().filter(|a| !matches!(**a, "_v" | "_gone")).copied().collect();
    let whole = format!("ENGINE = {}({}){make}", engine.replace("Replacing", ""), own.join(", "));
    make = format!("ENGINE = {engine}({}){make}", args.join(", "));
    Kept { whole, print: fingerprint(&format!("{make};{}", s.after.join(";"))), make, after: s.after }
}

/// The rows that may be gone already, as a condition.
pub fn gone(own: &Own) -> Option<String> {
    let s = storage(&own.text()).ok()?;
    let all: Vec<String> = deletes(s.clause("TTL")?).into_iter().map(|(at, only)| format!("({at}) <= now(){}", only.map(|c| format!(" AND ({c})")).unwrap_or_default())).collect();
    (!all.is_empty()).then(|| all.join(" OR "))
}

/// An empty table with the columns of `rows`, which is a SELECT.
pub fn table(k: &Kept, name: &str, rows: &str) -> String {
    let after: String = k.after.iter().map(|a| format!("ALTER TABLE {name} {a};\n")).collect();
    format!("CREATE TABLE {name} {} EMPTY AS {rows};\n{after}", k.make)
}
