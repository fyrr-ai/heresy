//! An expression as text: one spelling for one meaning, so that equal things can be found.

use crate::ast::*;

/// `sum(distinct a, b)`, `click"""a {b} c"""`
pub fn head(c: &Call, args: &[String]) -> String {
    if c.text.is_empty() {
        return format!("{}({}{})", c.name, if c.distinct { "distinct " } else { "" }, args.join(", "));
    }
    let inside: String = c.text.iter().enumerate().map(|(i, t)| t.clone() + &args.get(i).map(|a| format!("{{{a}}}")).unwrap_or_default()).collect();
    format!("{}\"\"\"{inside}\"\"\"", c.native().map_or("sql", |n| n.0))
}

/// One level of an expression. What stands inside of it is written by `part`.
pub fn written(x: &X, part: &dyn Fn(&X) -> String) -> String {
    let list = |v: &[X]| v.iter().map(part).collect::<Vec<_>>().join(", ");
    match &x.e {
        E::Path(p) => p.iter().filter(|w| !w.is_empty()).map(|w| if w == "*" || crate::native::is_plain(w) { w.clone() } else { format!("\"{w}\"") }).collect::<Vec<_>>().join("."),
        E::Num(n) => n.clone(),
        E::Text(t) => format!("'{}'", t.replace('\'', "''")),
        E::Date(d) => d.clone(),
        E::Bool(b) => b.to_string(),
        E::Null => "null".into(),
        E::Not(a) => format!("not ({})", part(a)),
        E::Neg(a) => format!("-({})", part(a)),
        E::Bin(op, a, b) => format!("({} {op} {})", part(a), part(b)),
        E::Else(a, b) => format!("({} else {})", part(a), part(b)),
        E::Until(a, d, b, _) => format!("({} until {d} then {})", part(a), part(b)),
        E::Case(w, o) => format!(
            "case {}{} end",
            w.iter().map(|(c, v)| format!("when {} then {}", part(c), part(v))).collect::<Vec<_>>().join(" "),
            o.as_ref().map(|o| format!(" else {}", part(o))).unwrap_or_default()
        ),
        E::In(a, l, not, _) => {
            let mut v: Vec<String> = l.iter().map(part).collect();
            v.sort();
            format!("({}{} in ({}))", part(a), if *not { " not" } else { "" }, v.join(", "))
        }
        E::Between(a, b, c) => format!("({} between {} and {})", part(a), part(b), part(c)),
        E::IsNull(a, not) => format!("({} is{} null)", part(a), if *not { " not" } else { "" }),
        E::Like(a, b, not) => format!("({}{} like {})", part(a), if *not { " not" } else { "" }, part(b)),
        E::Call(c) => {
            let mut s = head(c, &c.args.iter().map(part).collect::<Vec<_>>());
            if let Some((t, per)) = &c.at_last {
                s += &format!(" at last {} per ({})", part(t), list(per));
            }
            if c.at_every {
                s += " at every day";
            }
            if let Some((per, by)) = &c.per {
                s += &format!(" per ({})", list(per));
                if !by.is_empty() {
                    s += &format!(" by {}", by.iter().map(|(x, d)| format!("{}{}", part(x), if *d { " desc" } else { "" })).collect::<Vec<_>>().join(", "));
                }
            }
            if let Some(f) = &c.filter {
                s += &format!(" where {}", part(f));
            }
            s
        }
    }
}

/// As a person wrote it.
pub fn show(x: &X) -> String {
    match &x.e {
        E::In(a, l, true, rest) if rest.iter().any(|t| t == OTHER) => {
            let side = |v: Vec<String>| v.join(", ");
            format!("({} in ({}) not ({}))", show(a), side(rest.iter().map(|t| if t == OTHER { "other".to_string() } else { format!("'{t}'") }).collect()), side(l.iter().map(show).collect()))
        }
        E::In(a, l, not, rest) if !rest.is_empty() => {
            let s = written(&X { e: E::In(a.clone(), l.clone(), *not, vec![]), span: x.span }, &show);
            format!("{} not ({}))", &s[..s.len() - 1], rest.iter().map(|t| if t == OTHER { "other".to_string() } else { format!("'{t}'") }).collect::<Vec<_>>().join(", "))
        }
        _ => written(x, &show),
    }
}

/// Order of `and`, `or`, `+`, `*` and of the sides of `=` does not change a meaning.
pub fn canon(x: &X) -> String {
    match &x.e {
        E::Bin(op @ ("and" | "or" | "+" | "*" | "="), ..) => {
            let mut parts = vec![];
            flat(x, op, &mut parts);
            parts.sort();
            format!("({})", parts.join(&format!(" {op} ")))
        }
        E::Until(a, d, b, t) => format!("({} until {d} of {} then {})", canon(a), canon(t), canon(b)),
        _ => written(x, &canon),
    }
}

fn flat(x: &X, op: &str, out: &mut Vec<String>) {
    match &x.e {
        E::Bin(o, a, b) if *o == op && op != "=" => {
            flat(a, op, out);
            flat(b, op, out);
        }
        E::Bin(o, a, b) if *o == op => {
            out.push(canon(a));
            out.push(canon(b));
        }
        _ => out.push(canon(x)),
    }
}

/// A short stable fingerprint (FNV-1a, 64 bit).
pub fn fingerprint(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}
