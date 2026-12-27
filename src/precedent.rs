//! Approved examples. Each is a tiny database with the answer a person agreed to; all of them are replayed in one query.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::ast::*;
use crate::card::Card;
use crate::engine::Engine;
use crate::db::Db;
use crate::sql::{Gen, q};
use crate::world::{clock, escapes, given, output_touches, own_value, refused, sources_of, tables};

fn constant(x: &X) -> String {
    match &x.e {
        E::Num(n) => n.clone(),
        E::Neg(a) => format!("-{}", constant(a)),
        E::Text(t) if t.len() >= 16 && t.as_bytes()[4] == b'-' && t.as_bytes()[13] == b':' => format!("TIMESTAMP '{t}{}'", if t.len() == 16 { ":00" } else { "" }),
        E::Text(t) => format!("'{}'", t.replace('\'', "''")),
        E::Date(d) => format!("DATE '{d}'"),
        E::Bool(b) => b.to_string(),
        _ => "NULL".into(),
    }
}

/// Does a value of the engine say the same as the constant in the example? `own`: what the engine makes of its own texts.
fn agrees(got: &Value, want: &X, own: &BTreeMap<String, Value>) -> bool {
    match (&want.e, got) {
        (E::Null, v) => v.is_null(),
        (E::Num(_) | E::Neg(_), v) => {
            let w: f64 = constant(want).parse().unwrap_or(f64::NAN);
            v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).is_some_and(|g| (g - w).abs() <= 1e-9 * w.abs().max(1.0))
        }
        (E::Bool(b), v) => v.as_bool().or_else(|| v.as_i64().map(|i| i != 0)) == Some(*b),
        (E::Date(d), v) => v.as_str() == Some(d),
        (E::Text(t), Value::String(s)) => s == t || (t.len() >= 16 && s.starts_with(t.as_str())),
        (E::Call(k), v) => own.get(&k.text.join("")).is_some_and(|w| alike(v, w)),
        _ => false,
    }
}

/// Two values of the engine: numbers by what they are worth, not by how they are written.
fn alike(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| alike(a, b)),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| alike(a, b))),
        _ => a == b || number(a).zip(number(b)).is_some_and(|(a, b)| (a - b).abs() <= 1e-9 * b.abs().max(1.0)),
    }
}

fn shown(row: &[(String, X)]) -> String {
    row.iter().map(|(c, x)| format!("{c} {}", crate::show::show(x))).collect::<Vec<_>>().join(", ")
}

/// `'title': orders order_id 1, amount 100 -> mart.daily orders 1`
pub fn text(e: &Example) -> String {
    let given: Vec<String> = e.given.iter().map(|(s, r)| format!("{s} {}", shown(r))).collect();
    let then: Vec<String> = e.then.iter().map(|(o, r)| format!("{o} {}", r.as_ref().map_or("nothing".into(), |r| shown(r)))).collect();
    format!("'{}': {} → {}", e.title, given.join("; "), then.join("; "))
}

/// Every example that this program answers differently, with both answers.
pub fn broken(g: &mut Gen, engine: &Engine) -> Result<Vec<String>, String> {
    let p = g.p;
    if p.examples.is_empty() {
        return Ok(vec![]);
    }
    g.world = true;
    let asked: BTreeSet<&String> = p.examples.iter().flat_map(|e| e.then.iter().map(|t| &t.0)).collect();
    let (blind, outputs): (Vec<&Output>, Vec<&Output>) = p.outputs.iter().filter(|o| asked.contains(&o.name)).partition(|o| crate::world::untried(p, &o.question).is_some());
    let mut out: Vec<String> = asked.iter().filter(|a| !outputs.iter().chain(&blind).any(|o| o.name == ***a)).map(|a| format!("an example speaks of `{a}`, which is not there any more")).collect();
    out.extend(blind.iter().map(|o| format!("the examples of `{}` cannot be tried: {}", o.name, crate::world::untried(p, &o.question).unwrap_or_default())));
    let mut used = BTreeSet::new();
    for o in &outputs {
        used.extend(sources_of(p, &output_touches(p, o)));
    }
    used.extend(p.examples.iter().flat_map(|e| e.given.iter().map(|r| r.0.clone())));
    let all = tables(&[p], &used, false, engine.d);
    let mut data: BTreeMap<String, Vec<(usize, BTreeMap<String, String>)>> = BTreeMap::new();
    for (w, e) in p.examples.iter().enumerate() {
        for (source, row) in &e.given {
            let of = |c: &String| p.source(source).and_then(|s| s.columns.iter().find(|k| k.name == *c)).map_or(String::new(), |k| crate::world::type_name(&k.ty, engine.d));
            data.entry(source.clone()).or_default().push((w, row.iter().map(|(c, x)| (c.clone(), if let E::Call(k) = &x.e { own_value(&k.text.join(""), &of(c)) } else { constant(x) })).collect()));
        }
    }
    let mut script = given(&all, &data, engine.d) + &clock(&[p], &all, engine.d) + &escapes(&[p], &all, p.examples.len(), engine.d);
    for (i, o) in outputs.iter().enumerate() {
        let a = g.question(&o.question, None).map_err(|f| f.title)?;
        let cols = a.dims.iter().chain(&a.numbers).map(|c| q(c)).collect::<Vec<_>>().join(", ");
        script += &format!("{}\n{};\nSELECT {i} AS output__, w__ AS world__, {cols} FROM e{i} ORDER BY w__;\n", engine.d.temp(&format!("e{i}")), a.sql);
    }
    let never = refused(g, &all);
    for (n, (_, sql)) in never.iter().enumerate() {
        script += &format!("SELECT DISTINCT {n} AS refused__, w__ AS of__ FROM ({sql}) AS r;\n");
    }
    let texts: BTreeSet<String> = p.examples.iter().flat_map(|e| e.then.iter().flat_map(|t| t.1.iter().flatten())).filter_map(|(_, x)| if let E::Call(k) = &x.e { Some(k.text.join("")) } else { None }).collect();
    texts.iter().enumerate().for_each(|(n, t)| script += &format!("SELECT {n} AS asked__, {t} AS value__;\n"));
    let rows = engine.run(&script)?;
    let own: BTreeMap<String, Value> = texts.into_iter().enumerate().filter_map(|(n, t)| rows.iter().find(|r| r["asked__"] == n).map(|r| (t, r["value__"].clone()))).collect();
    for (w, e) in p.examples.iter().enumerate() {
        // rows that no refresh lets in show nothing about what will happen
        for r in rows.iter().filter(|r| r["refused__"].is_number() && r["of__"] == w) {
            out.push(format!("'{}'\n    a refresh would stop at these rows: {}", e.title, never[r["refused__"].as_u64().unwrap_or(0) as usize].0));
        }
        for (i, o) in outputs.iter().enumerate() {
            let want: Vec<&Vec<(String, X)>> = e.then.iter().filter(|t| t.0 == o.name).filter_map(|t| t.1.as_ref()).collect();
            if !e.then.iter().any(|t| t.0 == o.name) {
                continue;
            }
            let mut got: Vec<&Value> = rows.iter().filter(|r| r["output__"] == i && r["world__"] == w).collect();
            let mut lost = vec![];
            for row in &want {
                match got.iter().position(|r| row.iter().all(|(c, x)| agrees(&r[c], x, &own))) {
                    Some(n) => {
                        got.remove(n);
                    }
                    None => lost.push(shown(row)),
                }
            }
            if !lost.is_empty() || !got.is_empty() {
                let now: Vec<String> = got
                    .iter()
                    .map(|r| {
                        let names: Vec<&String> = want.first().map(|w| w.iter().map(|c| &c.0).collect()).unwrap_or_default();
                        let all: Vec<String> = r.as_object().map(|o| o.keys().filter(|k| !matches!(k.as_str(), "output__" | "world__")).cloned().collect()).unwrap_or_default();
                        let names: Vec<&String> = if names.is_empty() { all.iter().collect() } else { names };
                        crate::card::row_text(r, &names)
                    })
                    .collect();
                // a column that did not matter when this was agreed
                let matters = output_touches(p, o);
                let mut silent = BTreeSet::new();
                for (source, row) in &e.given {
                    for c in all.iter().filter(|t| t.name == *source).flat_map(|t| &t.cells).filter(|c| !c.clock && matters.contains(&(source.clone(), c.name.clone())) && !row.iter().any(|(n, _)| *n == c.name)) {
                        silent.insert(format!("{source}.{} (taken as {})", c.name, c.values[0].replace('\'', "")));
                    }
                }
                let silent = if silent.is_empty() { String::new() } else { format!("\n    {}  it does not say {}", " ".repeat(o.name.len()), silent.into_iter().collect::<Vec<_>>().join(", ")) };
                out.push(format!(
                    "'{}'\n    {}  agreed   {}\n    {}  now      {}{silent}",
                    e.title,
                    o.name,
                    if lost.is_empty() { "nothing".into() } else { lost.join("; ") },
                    " ".repeat(o.name.len()),
                    if now.is_empty() { "nothing".into() } else { now.join("; ") }
                ));
            }
        }
    }
    g.world = false;
    Ok(out)
}

/// An approved card, as text of the language. `new`: what is agreed is the side after the change, else the side before.
pub fn write(title: &str, card: &Card, new: bool, d: Db) -> String {
    let engine = d.about().word;
    let plain = |v: &str| {
        if let Some(t) = v.strip_prefix("TIMESTAMP ") {
            return t.strip_suffix(":00'").map_or(t.to_string(), |t| format!("{t}'"));
        }
        // a value of a type that only the engine has: as the engine reads it
        if let Some(t) = v.strip_prefix("CAST(").and_then(|t| t.rsplit_once(" AS ")) {
            return format!("{engine}\"\"\"{}\"\"\"", t.0);
        }
        v.strip_prefix("DATE '").map_or(if v == "NULL" { "null".into() } else { v.to_string() }, |d| d.trim_end_matches('\'').to_string())
    };
    let mut s = format!("example '{}' {{\n", title.replace('\'', "''"));
    for (t, r) in &card.rows {
        s += &format!("  given {t}  {}\n", r.iter().map(|(c, v)| format!("{} {}", q(c), plain(v))).collect::<Vec<_>>().join(", "));
    }
    for o in &card.outputs {
        let (name, rows) = (&o.name, if new { &o.new } else { &o.old });
        let cols: Vec<&String> = o.dims.iter().chain(&o.numbers).collect();
        if rows.is_empty() {
            s += &format!("  then {name} nothing\n");
        }
        for r in rows {
            // a decimal comes as text from one engine
            let number = |c: &str, s: &str| o.numbers.iter().any(|n| n == c) && s.parse::<f64>().is_ok();
            let one = |c: &str, v: &Value| match v {
                Value::Null => "null".to_string(),
                Value::String(s) if number(c, s) => if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.clone() },
                Value::String(s) if s.len() == 10 && s.as_bytes()[4] == b'-' => s.clone(),
                Value::String(s) => format!("'{}'", s.replace('\'', "''")),
                Value::Array(_) | Value::Object(_) => format!("{engine}\"\"\"{}\"\"\"", d.own_value(v)),
                v => v.to_string().trim_end_matches(".0").to_string(),
            };
            s += &format!("  then {name}  {}\n", cols.iter().map(|c| format!("{} {}", q(c), one(c, &r[c.as_str()]))).collect::<Vec<_>>().join(", "));
        }
    }
    s + "}\n"
}
