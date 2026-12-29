//! What the operators, the aggregates and the special forms of ClickHouse are in DuckDB. Plain functions are in `functions`.
use super::functions::{self, How, convert};
use super::kinds::*;
use super::parse::*;
use super::translate::*;
use crate::engine::Res;

/// Does the expression put rows together?
pub fn folds(expr: &Expr) -> bool {
    match expr {
        Expr::Named(of, _) | Expr::Cast(of, _) | Expr::Interval(of, _) => folds(of),
        Expr::Call(c) => c.over.is_none() && aggregate(&c.name.to_ascii_lowercase()).is_some() || c.args.iter().any(folds),
        Expr::Case { of, when, other } => {
            of.iter().chain(other).any(|e| folds(e)) || when.iter().any(|(a, b)| folds(a) || folds(b))
        }
        _ => false,
    }
}

/// A condition as the number that ClickHouse has for it.
pub fn number(piece: Piece) -> Piece {
    if !matches!(piece.of.kind, Kind::Truth | Kind::Bool) {
        return piece;
    }
    match piece.sql.as_str() {
        "true" => figure("1"),
        "false" => figure("0"),
        _ => piece.cast("INTEGER", UINT8.room(32).or_null(piece.of.null)),
    }
}

/// The aggregates that sin knows, and the endings behind their names.
const AGGREGATES: [&str; 48] = [
    "count",
    "countdistinct",
    "sum",
    "sumkahan",
    "sumwithoverflow",
    "avg",
    "min",
    "max",
    "any",
    "any_value",
    "anylast",
    "first_value",
    "last_value",
    "argmin",
    "argmax",
    "uniq",
    "uniqexact",
    "uniqcombined",
    "uniqcombined64",
    "uniqhll12",
    "uniqtheta",
    "grouparray",
    "array_agg",
    "groupuniqarray",
    "median",
    "quantile",
    "quantiles",
    "quantileexact",
    "medianexact",
    "quantileexactinclusive",
    "quantiletdigest",
    "quantiletiming",
    "stddevpop",
    "stddevsamp",
    "varpop",
    "varsamp",
    "stddev_pop",
    "stddev_samp",
    "var_pop",
    "var_samp",
    "covarpop",
    "covarsamp",
    "corr",
    "string_agg",
    "groupconcat",
    "groupbitand",
    "groupbitor",
    "groupbitxor",
];
/// Others, of which it only knows that they are aggregates.
const UNKNOWN: [&str; 21] = [
    "anyheavy",
    "topk",
    "topkweighted",
    "summap",
    "minmap",
    "maxmap",
    "entropy",
    "skewpop",
    "skewsamp",
    "kurtpop",
    "kurtsamp",
    "groupbitmap",
    "grouparraysample",
    "grouparraysorted",
    "grouparraymovingsum",
    "grouparraymovingavg",
    "windowfunnel",
    "retention",
    "sequencematch",
    "sequencecount",
    "simplelinearregression",
];
const ENDINGS: [&str; 13] = [
    "if",
    "ornull",
    "ordefault",
    "distinct",
    "array",
    "foreach",
    "state",
    "simplestate",
    "merge",
    "mergestate",
    "map",
    "resample",
    "argmin",
];

/// `sumIfOrNull` is `sum` with two endings.
fn aggregate(name: &str) -> Option<(&str, Vec<&'static str>)> {
    if AGGREGATES.contains(&name) || UNKNOWN.contains(&name) || name.starts_with("quantile") && name.len() < 30 {
        let ends = ENDINGS.iter().any(|e| name.strip_suffix(e).is_some_and(|rest| AGGREGATES.contains(&rest)));
        if !ends || AGGREGATES.contains(&name) {
            return Some((name, vec![]));
        }
    }
    ENDINGS.into_iter().find_map(|ending| {
        let (base, mut endings) = aggregate(name.strip_suffix(ending).filter(|rest| !rest.is_empty())?)?;
        endings.push(ending);
        Some((base, endings))
    })
}

/// A part of a tuple, by its place or its name.
pub fn element(tuple: &Piece, which: &Expr) -> Res<Piece> {
    let parts = match (&tuple.of.kind, which) {
        (Kind::Tuple(parts), _) => parts,
        // `prices.keys`, and the same part of all tuples in an array
        (Kind::Map(..), Expr::Text(which)) if ["keys", "values"].contains(&which.as_str()) => {
            return functions::plain(&format!("map{which}"), std::slice::from_ref(tuple))?
                .ok_or_else(|| missing("a part of a map"));
        }
        (Kind::Array(of), _) if matches!(of.kind, Kind::Tuple(_)) => {
            let part = element(&Piece::new("_sin_e", (**of).clone()), which)?;
            return Ok(Piece::new(
                format!("list_transform({}, lambda _sin_e: {})", tuple.sql, part.sql),
                Kind::Array(Box::new(part.of)),
            ));
        }
        _ => return Err(missing(&format!("a part of {}", tuple.of.name()))),
    };
    let place = match which {
        Expr::Number(n) => n.parse::<usize>().ok().and_then(|n| n.checked_sub(1)),
        Expr::Text(name) => {
            parts.iter().position(|p| p.0.as_ref() == Some(name)).or(name.parse::<usize>().ok().and_then(|n| n.checked_sub(1)))
        }
        _ => None,
    };
    let Some((i, (name, of))) = place.and_then(|i| Some((i, parts.get(i)?))) else {
        return Err(missing("a part of a tuple that is computed"));
    };
    if let Some(part) = tuple.inside.get(i) {
        return Ok(part.clone());
    }
    let name = name.clone().unwrap_or(format!("{}", i + 1));
    Ok(Piece::new(format!("{}[{}]", tuple.at(ATOM), crate::sql::text(&name)), of.clone()))
}

/// Several values as one of ClickHouse's tuples.
fn tuple(parts: Vec<Piece>) -> Piece {
    let named = parts.iter().enumerate().map(|(i, p)| format!("'{}': {}", i + 1, p.sql)).collect::<Vec<_>>().join(", ");
    let of = Kind::Tuple(parts.iter().map(|p| (None, p.of.clone())).collect());
    Piece { inside: parts, ..Piece::new(format!("{{{named}}}"), of) }
}

/// The same values with one type that fits them all.
pub fn unify(mut pieces: Vec<Piece>) -> Res<(Vec<Piece>, Type)> {
    let mut of = pieces.first().map_or(Kind::Nothing.into(), |p| p.of.clone());
    for piece in pieces.iter().skip(1) {
        of = of.both(&piece.of).ok_or_else(|| mixed(&of, &piece.of))?;
    }
    for piece in &mut pieces {
        match (&piece.of.kind, &of.kind) {
            (a, b) if a == b => {}
            (Kind::Truth | Kind::Bool, Kind::Int { .. } | Kind::Decimal(..) | Kind::Float(_)) => *piece = number(piece.clone()),
            (Kind::Int { .. }, Kind::Bool) => *piece = truth(piece),
            (Kind::Enum(_), Kind::Text) => *piece = piece.cast("VARCHAR", Kind::Text.or_null(piece.of.null)),
            _ => {}
        }
    }
    // a number that is written down takes the size of the others
    let rooms = pieces.iter().filter(|p| p.fixed.is_none() && p.of.kind != Kind::Nothing).map(|p| p.of.room);
    let least = if pieces.iter().any(|p| p.of.bits().0 > 32) { 64 } else { 32 };
    of.room = if !of.whole() || rooms.clone().any(|room| room == 0) { 0 } else { rooms.max().unwrap_or(least) };
    Ok((pieces, of))
}

/// The parts of two tuples, side by side, if DuckDB cannot compare the tuples as they are: to it a NULL in them is a value like any other.
fn pairs(a: &Piece, b: &Piece) -> Res<Option<Vec<(Piece, Piece)>>> {
    let (Kind::Tuple(x), Kind::Tuple(y)) = (&a.of.kind, &b.of.kind) else { return Ok(None) };
    let written = !a.inside.is_empty() && !b.inside.is_empty();
    if x.len() != y.len() || !written && !x.iter().chain(y).any(|p| p.1.null) {
        return Ok(None);
    }
    let part = |of: &Piece, i: usize| element(of, &Expr::Number((i + 1).to_string()));
    (0..x.len()).map(|i| Ok((part(a, i)?, part(b, i)?))).collect::<Res<Vec<_>>>().map(Some)
}

/// A tuple to look for the largest one with: a NULL in it is smaller than all values, and to DuckDB it is larger.
fn rising(of: &Piece) -> Res<Piece> {
    let Kind::Tuple(parts) = &of.of.kind else { return Ok(of.clone()) };
    if !parts.iter().any(|p| p.1.null) {
        return Ok(of.clone());
    }
    let mut keys = vec![];
    for (i, (_, kind)) in parts.iter().enumerate() {
        let part = element(of, &Expr::Number((i + 1).to_string()))?;
        if kind.null {
            keys.push(Piece::bound(format!("{} is not null", part.at(COMPARE)), Kind::Truth, IS));
        }
        keys.push(part);
    }
    Ok(tuple(keys))
}

/// A number as a condition, which it is unless it is zero.
fn truth(of: &Piece) -> Piece {
    match &of.fixed {
        Some(n) => Piece::new((!n.trim_matches(['0', '.', '-']).is_empty()).to_string(), Kind::Bool),
        None => Piece::bound(format!("{} != 0", of.at(IN)), Kind::Bool.or_null(of.of.null), COMPARE),
    }
}

/// Two times or days that ClickHouse compares: a text next to them is a time in their zone.
fn beside(a: &Piece, b: &Piece) -> Res<Piece> {
    match (&a.of.kind, &b.of.kind, &a.fixed) {
        (Kind::Text, Kind::Time { zone: Some(_), .. }, Some(_)) => convert(a.clone(), &b.of.clone().or_null(false), How::Plain),
        (Kind::Text, Kind::Time { .. } | Kind::Date | Kind::Date32, None) => {
            convert(a.clone(), &b.of.kind.clone().or_null(a.of.null), How::Plain)
        }
        _ => Ok(a.clone()),
    }
}

impl Writer<'_> {
    pub fn expr(&mut self, expr: &Expr) -> Res<Piece> {
        match expr {
            Expr::Named(of, name) => self.named(of, name),
            Expr::Name(path) => match path[0].to_ascii_lowercase().as_str() {
                "nan" | "inf" | "infinity" if path.len() == 1 => {
                    let low = path[0].to_ascii_lowercase();
                    self.name(path).or_else(|_| Ok(Piece::new(format!("'{low}'::DOUBLE"), DOUBLE).nan(low == "nan")))
                }
                _ => self.name(path),
            },
            Expr::Number(n) => Ok(figure(n)),
            Expr::Text(t) => Ok(literal(t)),
            Expr::Null => Ok(Piece::new("null", Kind::Nothing.or_null(true))),
            Expr::Flag(yes) => Ok(Piece::new(yes.to_string(), Kind::Bool)),
            Expr::Cast(of, to) => {
                let piece = self.expr(of)?;
                convert(piece, to, How::Cast)
            }
            Expr::Interval(by, unit) => {
                let by = self.expr(by)?;
                functions::interval(by, unit)
            }
            Expr::Case { of, when, other } => self.case(of.as_deref(), when, other.as_deref()),
            Expr::Query(query) => {
                let (sql, columns) = self.apart(|w| w.query(query, false))?;
                match columns.as_slice() {
                    [(_, of)] => {
                        let piece = Piece::new(format!("({sql})"), of.clone().or_null(true));
                        if piece.of.null { Ok(piece) } else { piece.filled() }
                    }
                    _ => Err(missing("a subquery with several columns as one value")),
                }
            }
            Expr::Lambda(..) => Err(missing("a lambda in this place")),
            Expr::Star(..) => Err(missing("a `*` in this place")),
            Expr::Call(c) => self.call(c),
        }
    }

    /// A condition. If it only decides which rows stay, then NULL is as good as false, and the SQL can be simpler.
    pub fn test(&mut self, expr: &Expr, loose: bool) -> Res<Piece> {
        let piece = match expr {
            Expr::Named(of, _) => return self.test(of, loose),
            Expr::Call(c) if c.over.is_none() => match c.name.to_ascii_lowercase().as_str() {
                name @ ("and" | "or") => {
                    let (word, bind) = if name == "and" { ("and", AND) } else { ("or", OR) };
                    let parts = c.args.iter().map(|a| self.test(a, loose)).collect::<Res<Vec<_>>>()?;
                    let null = parts.iter().any(|p| p.of.null);
                    let sql = parts.iter().map(|p| p.at(bind)).collect::<Vec<_>>().join(&format!(" {word} "));
                    return Ok(Piece::bound(sql, Kind::Truth, bind).or_null(null));
                }
                "in" | "globalin" if c.args.len() == 2 => return self.within(&c.args[0], &c.args[1], false, loose),
                "notin" | "globalnotin" if c.args.len() == 2 => return self.within(&c.args[0], &c.args[1], true, loose),
                "not" if c.args.len() == 1 => return self.not(&c.args[0]),
                _ => self.expr(expr)?,
            },
            _ => self.expr(expr)?,
        };
        Ok(match piece.of.kind {
            Kind::Truth | Kind::Bool | Kind::Nothing => piece,
            _ if piece.of.number() => {
                let truth = truth(&piece);
                Piece { of: Kind::Truth.or_null(truth.of.null), ..truth }
            }
            _ => return Err(missing(&format!("{} as a condition", piece.of.name()))),
        })
    }

    fn not(&mut self, of: &Expr) -> Res<Piece> {
        let of = match of {
            Expr::Named(of, _) => of,
            of => of,
        };
        if let Expr::Call(c) = of {
            let turned = match (c.name.to_ascii_lowercase().as_str(), c.args.as_slice()) {
                ("isnull", [_]) => "isNotNull",
                ("isnotnull", [_]) => "isNull",
                ("in", [_, _]) => "notIn",
                ("notin", [_, _]) => "in",
                ("not", [one]) => return self.test(one, false),
                ("like", [_, _]) => "notLike",
                ("ilike", [_, _]) => "notILike",
                ("between", [_, _, _]) => "notBetween",
                _ => "",
            };
            if !turned.is_empty() {
                return self.expr(&call(turned, c.args.clone()));
            }
        }
        let test = self.test(of, false)?;
        Ok(Piece::bound(format!("not {}", test.at(IS)), Kind::Truth, NOT).or_null(test.of.null))
    }

    fn case(&mut self, of: Option<&Expr>, when: &[(Expr, Expr)], other: Option<&Expr>) -> Res<Piece> {
        let mut tests = vec![];
        for (test, _) in when {
            tests.push(match of {
                Some(of) => self.equal(of, test)?,
                None => self.test(test, true)?,
            });
        }
        let mut values = when.iter().map(|w| self.expr(&w.1)).collect::<Res<Vec<_>>>()?;
        values.push(self.expr(other.unwrap_or(&Expr::Null))?);
        // `case status when 'paid' then …` can stay as it is
        let subject = match of {
            Some(of) if when.iter().all(|w| matches!(w.0, Expr::Text(_) | Expr::Number(_))) => {
                Some(self.expr(of)?).filter(|p| p.bind == ATOM)
            }
            _ => None,
        };
        if let Some(subject) = subject {
            tests = when.iter().map(|w| self.expr(&w.0)).collect::<Res<Vec<_>>>()?;
            return cases(Some(subject), tests, values, other.is_some());
        }
        cases(None, tests, values, other.is_some())
    }

    /// `case x when null` is true for NULL.
    fn equal(&mut self, a: &Expr, b: &Expr) -> Res<Piece> {
        if *b == Expr::Null { self.expr(&call("isNull", vec![a.clone()])) } else { self.compare("equals", a, b) }
    }

    fn compare(&mut self, name: &str, a: &Expr, b: &Expr) -> Res<Piece> {
        let sign = match name {
            "equals" => "=",
            "notequals" => "!=",
            "less" => "<",
            "greater" => ">",
            "lessorequals" => "<=",
            "greaterorequals" => ">=",
            "isdistinctfrom" => "is distinct from",
            _ => "is not distinct from",
        };
        let is = sign.starts_with("is");
        let (a, b) = (self.expr(a)?, self.expr(b)?);
        if let Some(pairs) = pairs(&a, &b)?.filter(|_| !is) {
            let null = pairs.iter().any(|(a, b)| a.of.null || b.of.null);
            if ["=", "!="].contains(&sign) {
                let all: Vec<String> = pairs.iter().map(|(a, b)| format!("{} = {}", a.at(IN), b.at(IN))).collect();
                let all = Piece::bound(all.join(" and "), Kind::Truth, AND).or_null(null);
                return Ok(if sign == "=" {
                    all
                } else {
                    Piece::bound(format!("not ({})", all.sql), Kind::Truth, NOT).or_null(null)
                });
            }
            if !null {
                let row = |of: Vec<&Piece>| of.iter().map(|p| p.sql.as_str()).collect::<Vec<_>>().join(", ");
                let (a, b) = (row(pairs.iter().map(|p| &p.0).collect()), row(pairs.iter().map(|p| &p.1).collect()));
                return Ok(Piece::bound(format!("({a}) {sign} ({b})"), Kind::Truth, COMPARE));
            }
            // the first part that differs decides
            let mut sql = String::new();
            for (i, (a, b)) in pairs.iter().enumerate().rev() {
                let (a, b) = (a.at(IN), b.at(IN));
                sql = match i + 1 == pairs.len() {
                    true => format!("{a} {sign} {b}"),
                    false => format!("({a} {} {b} or {a} = {b} and {sql})", &sign[..1]),
                };
            }
            return Ok(Piece::new(sql, Kind::Truth).or_null(true));
        }
        let null = !is && (a.of.null || b.of.null);
        // `is_paid = 1` is the condition itself
        for (test, value) in [(&a, &b), (&b, &a)] {
            let yes = match value.fixed.as_deref().unwrap_or(&value.sql) {
                "1" | "true" => true,
                "0" | "false" => false,
                _ => continue,
            };
            if matches!(test.of.kind, Kind::Truth | Kind::Bool)
                && test.fixed.is_none()
                && ["=", "!="].contains(&sign)
                && value.of.number()
            {
                let truth = Piece { of: Kind::Truth.or_null(null), ..test.clone() };
                return Ok(if yes == (sign == "=") {
                    truth
                } else {
                    Piece::bound(format!("not {}", test.at(IS)), Kind::Truth, NOT).or_null(null)
                });
            }
        }
        let truth = |p: &Piece| matches!(p.of.kind, Kind::Truth | Kind::Bool);
        let (a, b) = if truth(&a) != truth(&b) { (number(a), number(b)) } else { (a, b) };
        let (a, b) = (beside(&a, &b)?, beside(&b, &a)?);
        let plain = |one: &Piece, other: &Piece| match &one.fixed {
            Some(n) if one.of.kind == DOUBLE && other.of.kind == DOUBLE => n.clone(),
            _ => one.at(IN),
        };
        let sql = format!("{} {sign} {}", plain(&a, &b), plain(&b, &a));
        // `nan` is not larger than anything, and DuckDB finds it larger than all
        let large = match sign {
            "<" | "<=" => vec![&b],
            ">" | ">=" => vec![&a],
            "=" | "!=" if a.of.nan && b.of.nan => vec![&a, &b],
            _ => vec![],
        };
        let word = if sign == "!=" { "or" } else { "and not" };
        let guards: String = large.iter().filter(|p| p.of.nan).map(|p| format!(" {word} isnan({})", p.sql)).collect();
        let bind = if guards.is_empty() {
            if is { IS } else { COMPARE }
        } else if sign == "!=" {
            OR
        } else {
            AND
        };
        Ok(Piece::bound(sql + &guards, Kind::Truth, bind).or_null(null))
    }

    /// `x in (…)`. In ClickHouse a NULL among the values is not there at all.
    fn within(&mut self, left: &Expr, set: &Expr, not: bool, loose: bool) -> Res<Piece> {
        let word = if not { "not in" } else { "in" };
        let x = self.expr(left)?;
        let query = match set {
            Expr::Query(query) => Some(self.apart(|w| w.query(query, false))?),
            Expr::Name(path) if self.name(path).is_err() => Some(self.listed(path)?),
            _ => None,
        };
        let known = Kind::Truth.or_null(x.of.null);
        if let Some((sql, columns)) = query {
            if x.inside.len() == columns.len() && columns.len() > 1 {
                let names: Vec<String> = (1..=columns.len()).map(|i| format!("c{i}")).collect();
                let pairs = x.inside.iter().zip(&names).map(|(p, name)| format!("_sin_set.{name} = {}", p.at(IN)));
                let found = format!(
                    "exists (select 1 from ({sql}) as _sin_set({}) where {})",
                    names.join(", "),
                    pairs.collect::<Vec<_>>().join(" and ")
                );
                return Ok(if not {
                    Piece::bound(format!("not {found}"), Kind::Truth, NOT)
                } else {
                    Piece::new(found, Kind::Truth)
                });
            }
            let [(_, of)] = columns.as_slice() else { return Err(missing("`in` with a tuple that is computed")) };
            let plain = format!("{} {word} ({sql})", x.at(OTHER));
            let holes = of.null && (not || !loose);
            let test =
                if holes { Piece::new(format!("coalesce({plain}, {not})"), known) } else { Piece::bound(plain, known, IN) };
            return Ok(match (x.of.null, loose) {
                (true, true) if not => {
                    Piece { bind: AND, sql: format!("{} is not null and {}", x.at(OTHER), test.at(AND)), ..test }
                }
                (true, false) => Piece::new(format!("case when {} is not null then {} end", x.at(OTHER), test.sql), test.of),
                _ => test,
            });
        }
        let values = match set {
            Expr::Call(c) if (c.name == "tuple" || c.name == "array") && c.over.is_none() => {
                // `x in ([1, 2])` and `x in ((1, 2))` have the values one level deeper
                let deeper = match c.args.as_slice() {
                    [Expr::Call(d)] if d.name == "array" || d.name == "tuple" && x.inside.is_empty() => Some(&d.args),
                    _ => None,
                };
                deeper.unwrap_or(&c.args).iter().map(|e| self.expr(e)).collect::<Res<Vec<_>>>()?
            }
            set => {
                let set = self.expr(set)?;
                match &set.of.kind {
                    Kind::Array(_) if set.inside.is_empty() => {
                        let sql = format!("{}list_contains({}, {})", if not { "not " } else { "" }, set.sql, x.sql);
                        return Ok(Piece::bound(sql, known, if not { NOT } else { ATOM }));
                    }
                    Kind::Array(_) | Kind::Tuple(_) if !set.inside.is_empty() => set.inside,
                    Kind::Tuple(parts) => {
                        (0..parts.len()).map(|i| element(&set, &Expr::Number((i + 1).to_string()))).collect::<Res<Vec<_>>>()?
                    }
                    _ => vec![set],
                }
            }
        };
        let values: Vec<Piece> = values.into_iter().filter(|v| v.of.kind != Kind::Nothing).collect();
        if values.is_empty() {
            return Ok(Piece::new(not.to_string(), known));
        }
        if x.inside.len() > 1 {
            let mut any = vec![];
            for value in &values {
                if value.inside.len() != x.inside.len() {
                    return Err(missing("`in` with a tuple that is computed"));
                }
                let all = x.inside.iter().zip(&value.inside).map(|(a, b)| format!("{} = {}", a.at(IN), b.at(IN)));
                any.push(all.collect::<Vec<_>>().join(" and "));
            }
            let null = x.inside.iter().any(|p| p.of.null);
            let list = |p: &Piece| format!("({})", p.inside.iter().map(|p| p.sql.as_str()).collect::<Vec<_>>().join(", "));
            if !null {
                let sql = format!("{} {word} ({})", list(&x), values.iter().map(list).collect::<Vec<_>>().join(", "));
                return Ok(Piece::bound(sql, Kind::Truth, IN));
            }
            let found = format!("coalesce({}, false)", any.iter().map(|a| format!("({a})")).collect::<Vec<_>>().join(" or "));
            return Ok(if not { Piece::bound(format!("not {found}"), Kind::Truth, NOT) } else { Piece::new(found, Kind::Truth) });
        }
        let truth = matches!(x.of.kind, Kind::Truth | Kind::Bool);
        let x = if truth { number(x) } else { x };
        let list = values.into_iter().map(|v| if truth { Ok(number(v)) } else { beside(&v, &x) }).collect::<Res<Vec<_>>>()?;
        let list =
            list.iter().map(|v| if v.of.kind == DOUBLE { v.fixed.clone().unwrap_or(v.sql.clone()) } else { v.sql.clone() });
        Ok(Piece::bound(format!("{} {word} ({})", x.at(OTHER), list.collect::<Vec<_>>().join(", ")), known, IN))
    }

    fn call(&mut self, c: &Call) -> Res<Piece> {
        let name = c.name.to_ascii_lowercase();
        if name != "count" && c.args.iter().any(|a| matches!(a, Expr::Star(..))) {
            // `tuple(*)` takes all columns
            let mut args = vec![];
            for arg in &c.args {
                match arg {
                    Expr::Star(table, like, changes) => {
                        args.extend(self.star(table, like.as_deref(), changes)?.into_iter().map(|item| item.0))
                    }
                    arg => args.push(arg.clone()),
                }
            }
            return self.call(&Call { args, ..c.clone() });
        }
        if let Some(window) = &c.over {
            return self.over(c, &name, window);
        }
        if let Some((base, endings)) = aggregate(&name) {
            return self.aggregate(c, base, &endings, None, false);
        }
        let whole = |w: &mut Self| w.test(&Expr::Call(Box::new(c.clone())), false);
        match (name.as_str(), c.args.as_slice()) {
            ("and" | "or" | "in" | "notin" | "globalin" | "globalnotin", _) | ("not", [_]) => return whole(self),
            (
                "equals" | "notequals" | "less" | "greater" | "lessorequals" | "greaterorequals" | "isdistinctfrom"
                | "isnotdistinctfrom",
                [a, b],
            ) => {
                return self.compare(&name, a, b);
            }
            ("getsetting", [Expr::Text(setting)]) if setting == "join_use_nulls" => {
                return Ok(Piece::new(self.nulls.to_string(), Kind::Bool));
            }
            ("if", [test, yes, no]) => {
                let test = self.test(test, true)?;
                let values = vec![self.expr(yes)?, self.expr(no)?];
                return cases(None, vec![test], values, true);
            }
            ("multiif", args) if args.len() % 2 == 1 => {
                let (mut tests, mut values) = (vec![], vec![]);
                for pair in args.chunks(2) {
                    if let [test, value] = pair {
                        tests.push(self.test(test, true)?);
                        values.push(self.expr(value)?);
                    } else {
                        values.push(self.expr(&pair[0])?);
                    }
                }
                return cases(None, tests, values, true);
            }
            ("exists", [Expr::Query(query)]) => {
                let (sql, _) = self.apart(|w| w.query(query, false))?;
                return Ok(Piece::new(format!("exists ({sql})"), Kind::Truth));
            }
            ("tupleelement", [of, which]) => {
                let of = self.expr(of)?;
                return element(&of, which);
            }
            ("tuple", args) => return Ok(tuple(args.iter().map(|a| self.expr(a)).collect::<Res<Vec<_>>>()?)),
            ("array", args) => {
                let (parts, of) = unify(args.iter().map(|a| self.expr(a)).collect::<Res<Vec<_>>>()?)?;
                let sql = format!("[{}]", parts.iter().map(|p| p.sql.as_str()).collect::<Vec<_>>().join(", "));
                return Ok(Piece { inside: parts, ..Piece::new(sql, Kind::Array(Box::new(of))) });
            }
            ("arrayjoin", [of]) => {
                let array = self.apart(|w| w.expr(of))?;
                let (sql, element) = match array.of.kind.clone() {
                    Kind::Array(of) => (array.sql, *of),
                    _ => return Err(missing(&format!("`arrayJoin` with {}", array.of.name()))),
                };
                // over groups there is no table left to stand beside
                if folds(of) {
                    return Ok(Piece::new(format!("unnest({sql})"), element));
                }
                return Ok(Piece::new(self.joined(&sql), element));
            }
            ("hex", [Expr::Call(sum)])
                if ["md5", "sha1", "sha256"].contains(&sum.name.to_ascii_lowercase().as_str()) && sum.args.len() == 1 =>
            {
                let of = self.expr(&sum.args[0])?;
                let null = of.of.null;
                let of = functions::words(&of)?;
                return Ok(Piece::new(format!("upper({}({}))", sum.name.to_ascii_lowercase(), of.sql), Kind::Text).or_null(null));
            }
            ("trim", [Expr::Text(side), _, _]) if ["both", "leading", "trailing"].contains(&side.as_str()) => {
                let (chars, of) = (self.expr(&c.args[1])?, self.expr(&c.args[2])?);
                let name = ["trim", "ltrim", "rtrim"][["both", "leading", "trailing"].iter().position(|s| s == side).unwrap()];
                return Ok(Piece::new(format!("{name}({}, {})", of.sql, chars.sql), Kind::Text).or_null(of.of.null));
            }
            ("grouping", args) => {
                let keys = args.iter().map(|a| self.expr(a)).collect::<Res<Vec<_>>>()?;
                // the key itself, and not what stands in its place where it is missing
                let bare = |p: &Piece| {
                    p.sql.strip_prefix("coalesce(").and_then(|s| s.rsplit_once(", ")).map_or(p.sql.clone(), |s| s.0.to_string())
                };
                let list = keys.iter().map(bare).collect::<Vec<_>>().join(", ");
                return Ok(Piece::new(format!("grouping({list})"), UINT64.room(64)));
            }
            _ => {}
        }
        if let Some(Expr::Lambda(names, body)) = c.args.first() {
            return self.higher(&name, names, body, &c.args[1..]);
        }
        let mut args = vec![];
        for (i, arg) in c.args.iter().enumerate() {
            // the unit of `dateDiff(day, …)` is a word
            args.push(match arg {
                Expr::Name(word)
                    if i == 0
                        && word.len() == 1
                        && functions::unit(&word[0]).is_some()
                        && functions::DATED.contains(&name.as_str()) =>
                {
                    literal(&word[0])
                }
                arg => self.expr(arg)?,
            });
        }
        functions::plain(&name, &args)?.ok_or_else(|| missing(&format!("the function `{}`", c.name)))
    }

    /// A function that takes a lambda and one or more arrays.
    fn higher(&mut self, name: &str, names: &[String], body: &Expr, rest: &[Expr]) -> Res<Piece> {
        let mut arrays = rest.iter().map(|a| self.expr(a)).collect::<Res<Vec<_>>>()?;
        let fold = name == "arrayfold";
        let start = if fold { arrays.pop() } else { None };
        let mut elements: Vec<Type> = vec![];
        for array in &arrays {
            match &array.of.kind {
                Kind::Array(of) => elements.push((**of).clone()),
                Kind::Map(key, value) => elements.extend([(**key).clone(), (**value).clone()]),
                _ => return Err(missing(&format!("`{name}` with {}", array.of.name()))),
            }
        }
        let map = arrays.first().is_some_and(|a| matches!(a.of.kind, Kind::Map(..)));
        let before = self.lambdas.len();
        // several arrays are one array of tuples in DuckDB
        let several = elements.len() > 1;
        let pair = format!("_sin_p{before}");
        let mut own = names.to_vec();
        if let Some(start) = &start {
            self.lambdas.push((own.remove(0), Piece::new("_sin_sum", start.of.clone())));
        }
        if own.len() != elements.len() {
            return Err(missing(&format!("`{name}` with other names than arrays")));
        }
        for (i, (one, of)) in own.iter().zip(&elements).enumerate() {
            let sql = match (several, map) {
                (false, _) => ident(one),
                (true, true) => format!("{pair}.{}", ["\"key\"", "\"value\""][i.min(1)]),
                (true, false) => format!("{pair}[{}]", i + 1),
            };
            self.lambdas.push((one.clone(), Piece::new(sql, of.clone())));
        }
        let list = match arrays.as_slice() {
            [one] if map => format!("map_entries({})", one.sql),
            [one] => one.sql.clone(),
            many => format!("list_zip({})", many.iter().map(|a| a.sql.as_str()).collect::<Vec<_>>().join(", ")),
        };
        if ["arrayfill", "arrayreversefill"].contains(&name) {
            // each element that fails the test becomes the nearest one before (or behind) it that does not
            for (i, array) in arrays.iter().enumerate() {
                self.lambdas[before + i].1.sql = format!("{}[_sin_k]", array.at(ATOM));
            }
            let test = self.apart(|w| w.test(body, true));
            self.lambdas.truncate(before);
            let (test, all) = (test?.sql, format!("len({})", arrays[0].sql));
            let (from, near, end) = if name == "arrayfill" {
                ("2, _sin_i + 1".to_string(), "list_max", "1")
            } else {
                (format!("_sin_i, {all}"), "list_min", all.as_str())
            };
            let place = format!("coalesce({near}(list_filter(range({from}), lambda _sin_k: {test})), {end})");
            let sql = format!("list_transform(range(1, {all} + 1), lambda _sin_i: {}[{place}])", arrays[0].at(ATOM));
            return Ok(Piece::new(sql, arrays[0].of.clone()));
        }
        let value = self.apart(|w| w.expr(body));
        let test = self.apart(|w| w.test(body, true));
        self.lambdas.truncate(before);
        let value = value?;
        let one = if several { pair.clone() } else { ident(&own[0]) };
        let first =
            |list: String| if several && !map { format!("list_transform({list}, lambda {pair}: {pair}[1])") } else { list };
        let of = elements[0].clone();
        let array = |of: &Type| Type::from(Kind::Array(Box::new(of.clone())));
        let lambda = format!("lambda {one}: {}", value.sql);
        let kept = || test.as_ref().map(|t| format!("list_filter({list}, lambda {one}: {})", t.sql)).map_err(String::clone);
        let filled = |sql: String, of: &Type| {
            let piece = Piece::new(sql, of.clone().or_null(true));
            if of.null { Ok(piece) } else { Piece { of: of.clone(), ..piece }.filled() }
        };
        if let Some(start) = start {
            let step = format!("lambda _sin_sum, {one}: {}", value.sql);
            return Ok(Piece::new(format!("list_reduce({list}, {step}, {})", start.sql), start.of));
        }
        Ok(match name {
            "arraymap" => Piece::new(format!("list_transform({list}, {lambda})"), array(&value.of)),
            "arrayfilter" => Piece::new(first(kept()?), array(&of)),
            "arraycount" => Piece::new(format!("len({})", kept()?), Kind::Int { bits: 32, signed: false }.room(64)),
            "arrayexists" => Piece::bound(format!("len({}) > 0", kept()?), Kind::Truth, COMPARE),
            "arrayall" => Piece::bound(format!("len({}) = len({list})", kept()?), Kind::Truth, COMPARE),
            "arrayfirst" | "arraylast" => {
                filled(format!("{}[{}]", first(kept()?), if name == "arrayfirst" { "1" } else { "-1" }), &of)?
            }
            "arrayfirstornull" | "arraylastornull" => Piece::new(
                format!("{}[{}]", first(kept()?), if name == "arrayfirstornull" { "1" } else { "-1" }),
                of.or_null(true),
            ),
            "arrayfirstindex" | "arraylastindex" => {
                let which = if name == "arrayfirstindex" { "min" } else { "max" };
                let places = format!("list_transform({list}, lambda {one}, _sin_i: case when {} then _sin_i end)", test?.sql);
                Piece::new(format!("coalesce(list_{which}({places}), 0)"), Kind::Int { bits: 32, signed: false }.room(64))
            }
            "arraysum" | "arraymin" | "arraymax" | "arrayavg" => {
                let mapped = Piece::new(format!("list_transform({list}, {lambda})"), array(&number(value.clone()).of));
                functions::plain(name, &[mapped])?.ok_or_else(|| missing(&format!("`{name}` with a lambda")))?
            }
            "arraysort" | "arrayreversesort" => {
                let sort = if name == "arraysort" { "list_sort" } else { "list_reverse_sort" };
                let own = if several { format!("{one}[1]") } else { one.clone() };
                let back = if name == "arraysort" { "" } else { "-" };
                let keyed = format!(
                    "{sort}(list_transform({list}, lambda {one}, _sin_i: {{'k': {}, 'i': {back}_sin_i, 'v': {own}}}))",
                    value.sql
                );
                Piece::new(format!("list_transform({keyed}, lambda _sin_s: _sin_s.v)"), array(&of))
            }
            "mapfilter" => Piece::new(format!("map_from_entries({})", kept()?), arrays[0].of.clone()),
            "mapapply" => {
                let Kind::Tuple(parts) = &value.of.kind else { return Err(missing("this `mapApply`")) };
                let [(_, key), (_, of)] = parts.as_slice() else { return Err(missing("this `mapApply`")) };
                let kind = Kind::Map(Box::new(key.clone()), Box::new(of.clone()));
                let (k, v) = (element(&value, &Expr::Number("1".into()))?, element(&value, &Expr::Number("2".into()))?);
                Piece::new(
                    format!("map_from_entries(list_transform({list}, lambda {one}: {{'key': {}, 'value': {}}}))", k.sql, v.sql),
                    kind,
                )
            }
            _ => return Err(missing(&format!("`{name}` with a lambda"))),
        })
    }

    fn aggregate(&mut self, c: &Call, base: &str, endings: &[&str], over: Option<&str>, holes: bool) -> Res<Piece> {
        if let Some(ending) = endings.iter().find(|e| !["if", "ornull", "ordefault", "distinct", "array"].contains(e)) {
            return Err(missing(&format!("`{}` (the ending `-{ending}`)", c.name)));
        }
        if UNKNOWN.contains(&base) || !AGGREGATES.contains(&base) && !base.starts_with("quantile") {
            return Err(missing(&format!("the function `{}`", c.name)));
        }
        let mut args: Vec<Expr> = c.args.clone();
        let mut tests: Vec<Expr> = c.filter.iter().cloned().collect();
        if endings.contains(&"if") {
            tests.extend(args.pop());
        }
        args.retain(|a| !matches!(a, Expr::Star(..)));
        let (a, tests) = self.apart(|w| {
            let args = args.iter().map(|a| w.expr(a)).collect::<Res<Vec<_>>>()?;
            let tests = tests.iter().map(|t| w.test(t, true)).collect::<Res<Vec<_>>>()?;
            Ok((args, tests))
        })?;
        let array = endings.contains(&"array");
        let distinct = if c.distinct || endings.contains(&"distinct") { "distinct " } else { "" };
        let null = a.iter().any(|p| p.of.null) && !array;
        let mut tests: Vec<String> = tests.iter().map(|t| t.at(AND)).collect();
        let some = !tests.is_empty();
        let mut knobs = c.knobs.iter().map(|k| self.expr(k)).collect::<Res<Vec<_>>>()?;
        // DuckDB keeps a NULL in some places where ClickHouse skips it
        let held =
            |a: &[Piece]| a.iter().filter(|p| p.of.null).map(|p| format!("{} is not null", p.at(OTHER))).collect::<Vec<_>>();
        // the call without its filter, and what it gives if there is something to give
        let one = a.first().map_or("*".to_string(), |p| p.sql.clone());
        let kind = a.first().map_or(Kind::Nothing.into(), |p| p.of.clone());
        let level = matches!(base, "quantile" | "median" | "quantileexact" | "medianexact")
            || base.starts_with("quantile") && !base.starts_with("quantiles");
        let q = knobs.first().map_or("0.5".to_string(), |k| k.fixed.clone().unwrap_or(k.sql.clone()));
        let mut room = 0;
        let (sql, of) = match base {
            _ if a.is_empty() && base != "count" => return Err(missing(&format!("`{}` without anything in it", c.name))),
            "sum" | "sumkahan" | "sumwithoverflow" if !array => {
                let of = number(a[0].clone());
                room = 128;
                let kind = match of.of.kind {
                    Kind::Int { signed, .. } => Kind::Int { bits: 64, signed },
                    Kind::Decimal(_, after) => Kind::Decimal(38, after),
                    Kind::Float(_) => DOUBLE,
                    _ => return Err(missing(&format!("the sum of {}", of.of.name()))),
                };
                (format!("sum({distinct}{})", of.sql), Type { nan: of.of.nan, ..kind.into() })
            }
            "count" | "countdistinct" | "uniq" | "uniqexact" | "uniqcombined" | "uniqcombined64" | "uniqhll12" | "uniqtheta" => {
                room = 64;
                let distinct = if base == "count" { distinct } else { "distinct " };
                let mut one = one;
                if array {
                    let Kind::Array(_) = kind.kind else { return Err(missing(&format!("`{}` with {}", c.name, kind.name()))) };
                    let list = ending(format!("list({one})"), &tests, over);
                    return Ok(Piece::new(format!("coalesce(len(list_distinct(flatten({list}))), 0)"), UINT64.room(64)));
                }
                if a.len() > 1 || matches!(kind.kind, Kind::Tuple(_)) {
                    // a row counts only if nothing in it is NULL
                    if a.len() > 1 {
                        tests.extend(held(&a));
                    }
                    let parts = if a.len() > 1 { &a } else { &a[0].inside };
                    if !parts.is_empty() {
                        one = format!("({})", parts.iter().map(|p| p.sql.as_str()).collect::<Vec<_>>().join(", "));
                    }
                }
                (format!("count({distinct}{one})"), UINT64.into())
            }
            "avg" if !array => (format!("avg({distinct}{})", number(a[0].clone()).sql), Type { nan: kind.nan, ..DOUBLE.into() }),
            "max" if kind.nan => return Err(missing("`max` of numbers that can be `nan`")),
            "max" if !array && rising(&a[0])?.sql != one => (format!("arg_max({one}, {})", rising(&a[0])?.sql), kind.clone()),
            "min" | "max" if !array => (format!("{base}({one})"), kind.clone()),
            "sum" | "min" | "max" => {
                let inside =
                    functions::plain(&format!("array{base}"), &a[..1])?.ok_or_else(|| missing(&format!("`{}`", c.name)))?;
                (format!("{base}({})", inside.sql), inside.of)
            }
            "any" | "any_value" | "first_value" if c.nulls != Some(true) => (format!("any_value({one})"), kind.clone()),
            "anylast" | "last_value" if c.nulls != Some(true) && over.is_some() => {
                // DuckDB has no filter for this one in a window
                let some = if tests.is_empty() { one } else { format!("case when {} then {one} end", tests.join(" and ")) };
                tests.clear();
                (format!("last_value({some} ignore nulls)"), kind.clone())
            }
            "anylast" | "last_value" if c.nulls != Some(true) => {
                tests.extend(held(&a[..1]));
                (format!("last({one})"), kind.clone())
            }
            "argmin" | "argmax" if a.len() == 2 => {
                if a[1].of.nan {
                    return Err(missing(&format!("`{base}` with a key that can be `nan`")));
                }
                let key = if base == "argmax" { rising(&a[1])? } else { a[1].clone() };
                (format!("arg_{}({one}, {})", &base[3..], key.sql), kind.clone().or_null(null))
            }
            "groupbitand" | "groupbitor" | "groupbitxor" if matches!(kind.kind, Kind::Int { .. }) => {
                let sql = ending(format!("bit_{}({one})", &base[8..]), &tests, over);
                let of = Type { null: null || endings.contains(&"ornull"), ..kind.clone() };
                let ones = Kind::Int { bits: kind.bits().0, signed: false };
                return match base {
                    _ if of.null => Ok(Piece::new(sql, of)),
                    "groupbitand" if kind.kind == ones && kind.bits().0 <= 64 => {
                        Ok(Piece::new(format!("coalesce({sql}, {})", (1u128 << kind.bits().0) - 1), of))
                    }
                    "groupbitand" => Ok(Piece::new(format!("coalesce({sql}, -1)"), of)),
                    _ => Piece::new(sql, of).filled(),
                };
            }
            "grouparray" | "array_agg" | "groupuniqarray" => {
                let distinct = if base == "groupuniqarray" { "distinct " } else { distinct };
                if array {
                    let list = format!("flatten({})", ending(format!("list({one})"), &tests, over));
                    let list = if base == "groupuniqarray" { format!("list_distinct({list})") } else { list };
                    return Ok(Piece::new(format!("coalesce({list}, [])"), kind));
                }
                tests.extend(held(&a[..1]));
                let empty = some || a[0].of.null || self.whole() || holes;
                let of = Kind::Array(Box::new(Type { null: false, ..kind.clone() }));
                let size = knobs.pop().map_or(String::new(), |n| format!("[1:{}]", n.sql));
                let sql = ending(format!("list({distinct}{one})"), &tests, over);
                let sql = if empty { format!("coalesce({sql}, []){size}") } else { format!("{sql}{size}") };
                return Ok(Piece::new(sql, of));
            }
            "median" => (format!("median({one})"), middle(&kind)),
            "quantileexact" | "medianexact" => {
                let sorted = ending(format!("list({one})"), &tests, over);
                let of = Type { null: null || endings.contains(&"ornull"), ..kind.clone() };
                let sql = format!("list_sort({sorted})[least(floor({q} * len({sorted}))::BIGINT + 1, len({sorted}))]");
                return if of.null { Ok(Piece::new(sql, of)) } else { Piece::new(sql, of).filled() };
            }
            _ if level => (format!("quantile_cont({one}, {q})"), middle(&kind)),
            _ if base.starts_with("quantiles") => {
                let levels = knobs.iter().map(|k| k.fixed.clone().unwrap_or(k.sql.clone())).collect::<Vec<_>>().join(", ");
                (format!("quantile_cont({one}, [{levels}])"), Kind::Array(Box::new(middle(&kind))).into())
            }
            "stddevpop" | "varpop" | "stddev_pop" | "var_pop" => {
                (format!("{}({one})", if base.starts_with('s') { "stddev_pop" } else { "var_pop" }), DOUBLE.into())
            }
            "stddevsamp" | "varsamp" | "stddev_samp" | "var_samp" | "covarsamp" | "covarpop" | "corr" => {
                let name = match base {
                    "covarsamp" => "covar_samp",
                    "covarpop" => "covar_pop",
                    "corr" => "corr",
                    _ if base.starts_with('s') => "stddev_samp",
                    _ => "var_samp",
                };
                let list = a.iter().map(|p| p.sql.as_str()).collect::<Vec<_>>().join(", ");
                let sql = ending(format!("{name}({list})"), &tests, over);
                // of one row it is nan, and of none as well, unless there could have been NULL
                if !null && !endings.contains(&"ornull") {
                    return Ok(Piece::new(format!("coalesce({sql}, 'nan'::DOUBLE)"), DOUBLE).nan(true));
                }
                let rows = ending(format!("count({one})"), &tests, over);
                return Ok(Piece::new(format!("case when {rows} > 0 then coalesce({sql}, 'nan'::DOUBLE) end"), DOUBLE)
                    .or_null(true)
                    .nan(true));
            }
            "string_agg" | "groupconcat" => {
                let sep = a.get(1).or(knobs.first()).map_or("''".to_string(), |s| s.sql.clone());
                (format!("string_agg({distinct}{}, {sep})", functions::words(&a[0])?.sql), Kind::Text.into())
            }
            _ => return Err(missing(&format!("the function `{}`", c.name))),
        };
        let counts = sql.starts_with("count(");
        let of = Type { null: false, room: if of.whole() { room.max(of.room) } else { 0 }, ..of }
            .or_null((null || endings.contains(&"ornull")) && !counts);
        let piece = Piece::new(ending(sql, &tests, over), of);
        // of no rows ClickHouse gives a zero or an empty text
        let empty = !piece.of.null && !counts && (some || holes || over.is_none() && self.whole());
        if !empty {
            return Ok(piece);
        }
        let nan = "'nan'::DOUBLE";
        match &piece.of.kind {
            Kind::Array(of) if base.starts_with("quantiles") && of.kind == DOUBLE => {
                Ok(Piece::new(format!("coalesce({}, [{}])", piece.sql, vec![nan; knobs.len()].join(", ")), piece.of))
            }
            Kind::Float(_) if matches!(base, "avg" | "median") || base.starts_with("quantile") || base.ends_with("pop") => {
                Ok(Piece::new(format!("coalesce({}, {nan})", piece.sql), piece.of).nan(true))
            }
            _ => piece.filled(),
        }
    }

    fn over(&mut self, c: &Call, name: &str, window: &Window) -> Res<Piece> {
        let mut window = window.clone();
        while let Some(base) = window.base.take() {
            let Some(under) = self.window(&base) else { return Err(format!("sin does not find the window `{base}`")) };
            if window.by.is_empty() {
                window.by = under.by;
            }
            if window.order.is_empty() {
                window.order = under.order;
            }
            window.frame = window.frame.or(under.frame);
            window.base = under.base;
        }
        let spec = self.apart(|w| w.spec(&window))?;
        // can a frame be empty? Not if the row itself is in it
        let holes = window.frame.as_ref().is_some_and(|f| f.from.1 == "following" || f.to.1 == "preceding");
        if let Some((base, endings)) = aggregate(name).filter(|a| !["first_value", "last_value"].contains(&a.0)) {
            return self.aggregate(c, base, &endings, Some(&spec), holes);
        }
        let a = self.apart(|w| c.args.iter().map(|a| w.expr(a)).collect::<Res<Vec<_>>>())?;
        let count = |sql: String| Ok(Piece::new(format!("{sql} over ({spec})"), UINT64.room(64)));
        let skip = if a.first().is_some_and(|p| p.of.null) && c.nulls != Some(true) { " ignore nulls" } else { "" };
        match (name, a.as_slice()) {
            ("row_number" | "rank" | "dense_rank", []) => count(format!("{name}()")),
            ("denserank", []) => count("dense_rank()".into()),
            ("ntile", [n]) => count(format!("ntile({})", n.sql)),
            ("percent_rank" | "percentrank", []) => Ok(Piece::new(format!("percent_rank() over ({spec})"), DOUBLE)),
            ("cume_dist", []) => Ok(Piece::new(format!("cume_dist() over ({spec})"), DOUBLE)),
            ("first_value" | "last_value", [of]) => {
                let sql = format!("{name}({}{skip}) over ({spec})", of.sql);
                let piece = Piece::new(sql, of.of.clone());
                if holes && !of.of.null { piece.filled() } else { Ok(piece) }
            }
            ("nth_value", [of, n]) => {
                let piece = Piece::new(format!("nth_value({}, {}{skip}) over ({spec})", of.sql, n.sql), of.of.clone());
                if of.of.null { Ok(piece) } else { piece.filled() }
            }
            ("lag" | "lead" | "laginframe" | "leadinframe", [of, rest @ ..]) => {
                let ahead = name.starts_with("lead");
                let frame = window.frame.as_ref();
                let whole = match (name.ends_with("inframe"), ahead) {
                    (false, _) => true,
                    (_, false) => frame.is_none_or(|f| f.from.1 == "unbounded preceding" && f.to.1 != "preceding"),
                    (_, true) => frame.is_some_and(|f| f.to.1 == "unbounded following" && f.from.1 != "following"),
                };
                let word = if ahead { "lead" } else { "lag" };
                let by = rest.first().map_or("1".to_string(), |n| n.sql.clone());
                let (values, kind) = match rest.get(1) {
                    Some(other) => unify(vec![of.clone(), other.clone()])?,
                    None => (vec![of.clone()], of.of.clone()),
                };
                let other = match values.get(1) {
                    Some(other) => other.sql.clone(),
                    None => kind.blank().map_err(|what| missing(&format!("the type {what}")))?,
                };
                let mut end = if other == "null" && by == "1" {
                    String::new()
                } else if other == "null" {
                    format!(", {by}")
                } else {
                    format!(", {by}, {other}")
                };
                if !whole {
                    // with an order of its own, DuckDB looks no further than the frame reaches
                    let order = self.apart(|w| w.order(&window.order))?;
                    if order.is_empty() {
                        return Err(missing(&format!("`{}` in a frame without an order", c.name)));
                    }
                    end += &format!(" order by {}", order.join(", "));
                    return Ok(Piece::new(format!("{word}({}{end}) over ({spec})", values[0].sql), kind));
                }
                let partition = self.apart(|w| w.spec(&Window { frame: None, ..window.clone() }))?;
                Ok(Piece::new(format!("{word}({}{end}) over ({partition})", values[0].sql), kind))
            }
            _ => Err(missing(&format!("the window function `{}`", c.name))),
        }
    }

    /// What stands in the brackets of `over`.
    fn spec(&mut self, window: &Window) -> Res<String> {
        let mut parts = vec![];
        let by = window.by.iter().map(|e| Ok(self.expr(e)?.sql)).collect::<Res<Vec<_>>>()?;
        if !by.is_empty() {
            parts.push(format!("partition by {}", by.join(", ")));
        }
        let order = self.order(&window.order)?;
        if !order.is_empty() {
            parts.push(format!("order by {}", order.join(", ")));
        }
        if let Some(frame) = &window.frame {
            let key = match window.order.first() {
                Some(order) if frame.unit == "range" => Some(self.expr(&order.by)?.of.kind),
                _ => None,
            };
            let mut edge = |(by, word): &(Option<Expr>, String)| -> Res<String> {
                let Some(by) = by else { return Ok(word.clone()) };
                let by = self.expr(by)?;
                Ok(match (&key, &by.of.kind) {
                    (Some(Kind::Date | Kind::Date32), Kind::Int { .. }) => format!("interval ({}) day {word}", by.sql),
                    (Some(Kind::Time { .. }), Kind::Int { .. }) => format!("interval ({}) second {word}", by.sql),
                    _ => format!("{} {word}", by.sql),
                })
            };
            parts.push(format!("{} between {} and {}", frame.unit, edge(&frame.from)?, edge(&frame.to)?));
        }
        Ok(parts.join(" "))
    }
}

/// `sum(x) filter (where paid) over (…)`
fn ending(mut sql: String, tests: &[String], over: Option<&str>) -> String {
    if !tests.is_empty() {
        sql += &format!(" filter (where {})", tests.join(" and "));
    }
    if let Some(over) = over {
        sql += &format!(" over ({over})");
    }
    sql
}

/// The type of a quantile.
fn middle(of: &Type) -> Type {
    match of.kind {
        Kind::Decimal(..) | Kind::Date | Kind::Date32 | Kind::Time { .. } => of.clone(),
        _ => DOUBLE.or_null(of.null),
    }
}

/// `case when … then … else … end`
fn cases(subject: Option<Piece>, tests: Vec<Piece>, values: Vec<Piece>, other: bool) -> Res<Piece> {
    let (values, of) = unify(values)?;
    let mut sql = subject.map_or("case".to_string(), |s| format!("case {}", s.sql));
    for (test, value) in tests.iter().zip(&values) {
        sql += &format!(" when {} then {}", test.sql, value.sql);
    }
    if other {
        sql += &format!(" else {}", values[values.len() - 1].sql);
    }
    Ok(Piece::new(sql + " end", of))
}

/// A number that is written down.
pub fn figure(n: &str) -> Piece {
    let low = n.to_ascii_lowercase();
    let (minus, digits) = low.strip_prefix('-').map_or((false, low.as_str()), |d| (true, d));
    let bind = if minus { MINUS } else { ATOM };
    if let Some(hex) = digits.strip_prefix("0x") {
        let value = u64::from_str_radix(hex, 16).unwrap_or(0);
        return figure(&format!("{}{value}", if minus { "-" } else { "" }));
    }
    if let Ok(value) = digits.parse::<u64>() {
        let bits = match (minus, value) {
            (false, v) if v < 1 << 8 => 8,
            (false, v) if v < 1 << 16 => 16,
            (false, v) if v < 1 << 32 => 32,
            (true, v) if v <= 1 << 7 => 8,
            (true, v) if v <= 1 << 15 => 16,
            (true, v) if v <= 1 << 31 => 32,
            _ => 64,
        };
        return Piece { fixed: Some(low.clone()), ..Piece::bound(low.clone(), Kind::Int { bits, signed: minus }, bind) };
    }
    let whole = if low.contains('e') { low.clone() } else { format!("{}e0", low.trim_end_matches('.')) };
    let whole = if whole.starts_with('.') { format!("0{whole}") } else { whole };
    Piece { fixed: Some(low), ..Piece::bound(whole, DOUBLE, bind) }
}
