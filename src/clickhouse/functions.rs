//! The functions of ClickHouse that take values and give a value, and how it turns one type into another.
use super::calls::{number, unify};
use super::kinds::*;
use super::parse::missing;
use super::translate::*;
use crate::engine::Res;
use crate::sql::text;

/// How a value gets another type.
#[derive(Clone, Copy, PartialEq)]
pub enum How {
    Plain, // `toInt32(x)`: NULL stays NULL
    Cast,  // `x::Int32`: NULL stops the run
    OrNull,
    OrZero,
}

/// Functions whose first argument can be the name of a unit without quotes.
pub const DATED: [&str; 18] = [
    "datediff",
    "date_diff",
    "timestampdiff",
    "timestamp_diff",
    "dateadd",
    "date_add",
    "timestampadd",
    "timestamp_add",
    "datesub",
    "date_sub",
    "timestampsub",
    "timestamp_sub",
    "extract",
    "date_part",
    "datename",
    "datetrunc",
    "date_trunc",
    "age",
];

/// `d`, `day` and `days` are the same unit.
pub fn unit(word: &str) -> Option<&'static str> {
    Some(match word.to_ascii_lowercase().as_str() {
        "nanosecond" | "nanoseconds" | "ns" => "nanosecond",
        "microsecond" | "microseconds" | "us" => "microsecond",
        "millisecond" | "milliseconds" | "ms" => "millisecond",
        "second" | "seconds" | "ss" | "s" => "second",
        "minute" | "minutes" | "mi" | "n" => "minute",
        "hour" | "hours" | "hh" | "h" => "hour",
        "day" | "days" | "dd" | "d" => "day",
        "week" | "weeks" | "ww" | "wk" => "week",
        "month" | "months" | "mm" | "m" => "month",
        "quarter" | "quarters" | "qq" | "q" => "quarter",
        "year" | "years" | "yyyy" | "yy" => "year",
        _ => return None,
    })
}

fn days(unit: &str) -> bool {
    ["day", "week", "month", "quarter", "year"].contains(&unit)
}

pub fn interval(by: Piece, unit_word: &str) -> Res<Piece> {
    let Some(unit) = unit(unit_word) else { return Err(missing(&format!("an interval of `{unit_word}`"))) };
    let sql = match &by.fixed {
        Some(n) if n.bytes().all(|c| c.is_ascii_digit()) => format!("interval {n} {unit}"),
        _ => format!("interval ({}) {unit}", by.sql),
    };
    let null = by.of.null;
    Ok(Piece { inside: vec![by], ..Piece::new(sql, Kind::Interval(unit.into())) }.or_null(null))
}

fn fun(name: &str, args: &[&Piece], of: impl Into<Type>) -> Piece {
    Piece::new(format!("{name}({})", args.iter().map(|a| a.sql.as_str()).collect::<Vec<_>>().join(", ")), of)
}

/// A time as the clocks of its zone show it, and back.
fn local(time: &Piece) -> String {
    match &time.of.kind {
        Kind::Time { zone: Some(zone), .. } if zone != "UTC" => {
            let there = format!("timezone('UTC', timezone({}, ", text(zone));
            match time.sql.strip_prefix(&there).and_then(|sql| sql.strip_suffix("))")) {
                Some(shown) if time.bind == ATOM => format!("({shown})"),
                _ => format!("timezone({}, timezone('UTC', {}))", text(zone), time.sql),
            }
        }
        _ => time.at(CAST),
    }
}

fn absolute(shown: String, zone: &Option<String>) -> String {
    match zone {
        Some(zone) if zone != "UTC" => format!("timezone('UTC', timezone({}, {shown}))", text(zone)),
        _ => shown,
    }
}

/// The same moment, but the functions see it in this zone.
fn zoned(time: &Piece, zone: Option<&Piece>) -> Res<Piece> {
    let Some(zone) = zone else { return Ok(time.clone()) };
    let Some(zone) = &zone.fixed else { return Err(missing("a time zone that is computed")) };
    let kind = match &time.of.kind {
        Kind::Time { digits, .. } => Kind::Time { digits: *digits, zone: Some(zone.clone()) },
        other => other.clone(),
    };
    Ok(Piece { of: kind.or_null(time.of.null), ..time.clone() })
}

/// A value as a text, written as ClickHouse writes it.
pub fn words(of: &Piece) -> Res<Piece> {
    let null = of.of.null;
    let sql = match &of.of.kind {
        Kind::Text => return Ok(of.clone()),
        Kind::Truth => return words(&number(of.clone())),
        Kind::Nothing | Kind::Bool | Kind::Int { .. } | Kind::Date | Kind::Date32 | Kind::Uuid | Kind::Enum(_) => {
            format!("{}::VARCHAR", of.at(CAST))
        }
        Kind::Decimal(_, 0) => format!("{}::VARCHAR", of.at(CAST)),
        Kind::Decimal(..) => {
            return Ok(Piece::new(format!("rtrim(rtrim({}::VARCHAR, '0'), '.')", of.at(CAST)), Kind::Text).or_null(null));
        }
        Kind::Float(_) => {
            if let Some(n) = of.fixed.as_deref().and_then(|s| s.parse::<f64>().ok()).filter(|n| n.is_finite()) {
                let value = if n == 0.0 || (1e-6..1e21).contains(&n.abs()) { n.to_string() } else { format!("{n:e}") };
                return Ok(literal(&value).or_null(null));
            }
            // DuckDB writes 2.0, and ClickHouse 2
            return Ok(Piece::new(format!("regexp_replace({}::VARCHAR, '\\.0$', '')", of.at(CAST)), Kind::Text).or_null(null));
        }
        Kind::Time { digits, .. } => match digits {
            None | Some(0) => format!("{}::VARCHAR", if local(of) == of.at(CAST) { of.at(CAST) } else { local(of) }),
            Some(digits) => {
                let part = if *digits <= 3 { "%g" } else { "%f" };
                let sql = format!("strftime({}, '%Y-%m-%d %H:%M:%S.{part}')", local(of));
                let cut = match digits {
                    3 | 6 => sql,
                    7.. => format!("{sql} || '{}'", "0".repeat(usize::from(*digits) - 6)),
                    fewer => format!("left({sql}, {})", 20 + fewer),
                };
                return Ok(Piece::bound(cut.clone(), Kind::Text, if cut.contains("||") { OTHER } else { ATOM }).or_null(null));
            }
        },
        Kind::Array(one) => {
            let element = Piece::new("_sin_e", (**one).clone());
            let mut inside = words(&element)?.sql;
            if matches!(one.kind, Kind::Text | Kind::Date | Kind::Date32 | Kind::Time { .. } | Kind::Uuid | Kind::Enum(_)) {
                inside = format!("'''' || {inside} || ''''");
            }
            if one.null {
                inside = format!("coalesce({inside}, 'NULL')");
            }
            let list = format!("array_to_string(list_transform({}, lambda _sin_e: {inside}), ',')", of.sql);
            return Ok(Piece::bound(format!("'[' || {list} || ']'"), Kind::Text, OTHER));
        }
        _ => return Err(missing(&format!("{} as a text", of.of.name()))),
    };
    Ok(Piece::bound(sql, Kind::Text, CAST).or_null(null))
}

/// A date literal has the same month and day rules as makeDate, including February 30.
fn date_literal(s: &str, kind: &Kind) -> Option<String> {
    let digits = match s.as_bytes() {
        [_, _, _, _, b'-', _, _, b'-', _, _] => s.replace('-', ""),
        _ => s.to_owned(),
    };
    if digits.len() != 8 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let year = &digits[..4];
    let month = &digits[4..6];
    let day = digits[6..].parse::<u8>().ok()?;
    let short = *kind == Kind::Date;
    if !(1..=31).contains(&day) || !("01"..="12").contains(&month) || year == "0000" || (short && year < "1970") {
        return Some(if short { "date '1970-01-01'" } else { "date '1900-01-01'" }.into());
    }
    if short && digits.as_str() > "21490606" {
        return Some("date '2149-06-06'".into());
    }
    Some(format!("(date '{year}-{month}-01' + {})", day - 1))
}

/// A value with another type.
pub fn convert(of: Piece, to: &Type, how: How) -> Res<Piece> {
    let null = match how {
        How::Plain => of.of.null,
        How::Cast => to.null,
        How::OrNull => true,
        How::OrZero => false,
    };
    if matches!(to.kind, Kind::Time { .. })
        && of.of.kind == Kind::Text
        && of
            .fixed
            .as_deref()
            .is_some_and(|s| s.as_bytes().first().is_some_and(u8::is_ascii_digit) && !s.contains('-') && s.len() < 12)
    {
        return Err(missing("a timestamp literal with an implicit year or month"));
    }
    let kind = to.kind.clone().or_null(null);
    let duck = Type { null: false, ..kind.clone() }.duck().map_err(|what| missing(&format!("the type {what}")))?;
    if how == How::Cast && of.of.null && !to.null && of.of.kind != Kind::Nothing {
        let value = convert(of, &to.clone().or_null(true), How::Cast)?;
        let stop = "error('Cannot convert NULL value to non-Nullable type')";
        return Ok(Piece::new(format!("coalesce({}, {stop})", value.sql), Type { null: false, ..value.of }));
    }
    if matches!(how, How::OrNull | How::OrZero) && of.of.kind != Kind::Text {
        let value = convert(of, &to.clone().or_null(true), How::Plain)?;
        return if how == How::OrNull { Ok(value.or_null(true)) } else { Piece { of: kind, ..value }.filled() };
    }
    let nan = of.of.nan && matches!(to.kind, Kind::Float(_));
    let cast_to = |of: &Piece, duck: &str| match how {
        How::OrNull | How::OrZero => Piece::new(format!("try_cast({} as {duck})", of.sql), kind.clone()),
        _ => of.cast(duck, kind.clone()).nan(nan),
    };
    let cast = |of: &Piece| if how == How::OrZero { cast_to(of, &duck).filled() } else { Ok(cast_to(of, &duck)) };
    let epoch = "date '1970-01-01'";
    Ok(match (&of.of.kind, &kind.kind) {
        (Kind::Nothing, _) => of.cast(&duck, kind.kind.clone().or_null(true)),
        (Kind::Text, Kind::Text) => Piece { of: kind, ..of },
        (_, Kind::Text) => Piece { of: kind, ..words(&of)? },
        (Kind::Truth, Kind::Bool) => Piece { of: kind, ..of },
        (Kind::Truth | Kind::Bool, Kind::Int { .. } | Kind::Float(_) | Kind::Decimal(..)) => {
            let value = number(of);
            if matches!(kind.kind, Kind::Int { .. }) { Piece { of: kind, ..value } } else { cast(&value)? }
        }
        (Kind::Text, Kind::Int { .. }) => {
            // DuckDB also accepts whitespace, base prefixes, decimals and exponents.
            let checked = format!(
                "case when regexp_full_match({0}, '[+-]?[0-9]+') then {0} when {1} is not null then '?' end",
                of.sql,
                of.at(COMPARE)
            );
            cast(&Piece::new(checked, of.of.clone()))?
        }
        (Kind::Text, Kind::Float(_)) => {
            let checked = format!("case when regexp_matches({}, '^\\s|\\s$') then '?' else {} end", of.sql, of.sql);
            cast(&Piece::new(checked, of.of.clone()))?
        }
        (Kind::Text, Kind::Date | Kind::Date32) => {
            if let Some(date) = of.fixed.as_deref().and_then(|s| date_literal(s, &kind.kind)) {
                return Ok(Piece::new(date, kind));
            }
            let compact = format!("regexp_replace({}, '^([0-9]{{4}})([0-9]{{2}})([0-9]{{2}})$', '\\1-\\2-\\3')", of.sql);
            if how == How::Plain && of.of.null {
                Piece::new(format!("try_cast({compact} as DATE)"), kind)
            } else {
                cast(&Piece::new(compact, of.of.clone()))?
            }
        }
        (Kind::Text, Kind::Decimal(_, after)) => match &of.fixed {
            // the digits that are too many are cut off
            Some(n) if n.split_once('.').is_some_and(|n| n.1.is_ascii() && n.1.len() > usize::from(*after)) => {
                let (whole, part) = n.split_once('.').unwrap();
                cast(&literal(format!("{whole}.{}", &part[..usize::from(*after)]).trim_end_matches('.')))?
            }
            None if *after == 0 => {
                let value = Piece { of: kind.clone(), ..fun("trunc", &[&cast_to(&of, "DECIMAL(38, 10)")], kind.clone()) };
                if how == How::OrZero { value.filled()? } else { value }
            }
            _ => cast(&of)?,
        },
        (Kind::Text, Kind::Time { digits, zone }) if zone.as_ref().is_none_or(|z| z == "UTC") => {
            let keep = usize::from(digits.unwrap_or(0));
            match of.fixed.as_ref().and_then(|t| t.split_once('.')) {
                Some((time, part)) if part.bytes().all(|c| c.is_ascii_digit()) && part.len() > keep => {
                    cast(&literal(format!("{time}.{}", &part[..keep]).trim_end_matches('.')))?
                }
                _ => cast(&of)?,
            }
        }
        (Kind::Text, Kind::Time { zone: Some(zone), .. }) => {
            let shown = if how == How::OrNull {
                format!("try_cast({} as TIMESTAMP)", of.sql)
            } else {
                format!("{}::TIMESTAMP", of.at(CAST))
            };
            Piece::new(absolute(shown, &Some(zone.clone())), kind.clone())
        }
        (Kind::Text, Kind::Array(_) | Kind::Map(..) | Kind::Tuple(_)) if of.fixed.is_none() => {
            return Err(missing(&format!("a text as {}", to.name())));
        }
        (Kind::Text, _) => cast(&of)?,
        (Kind::Int { bits, signed }, Kind::Int { bits: new, signed: minus }) => {
            let wider = if *signed { *minus && new >= bits } else { new > bits || new == bits && !*minus };
            let fits = of.fixed.as_ref().and_then(|n| n.parse::<i128>().ok()).is_some_and(|n| {
                let (low, high) = if *minus {
                    (-(1i128 << (new - 1).min(126)), 1i128 << (new - 1).min(126))
                } else {
                    (0, 1i128 << (*new).min(126))
                };
                low <= n && n < high
            });
            if of.of.kind == kind.kind && of.fixed.is_none() {
                Piece { of: kind, ..of }
            } else if wider || fits {
                cast(&of)?
            } else {
                // ClickHouse keeps the lowest bits
                if *new >= 127 {
                    return Err(missing("a narrowing conversion to a 128-bit or wider integer"));
                }
                let all = (1i128 << new) - 1;
                let low = if *new >= 63 || *bits > 64 {
                    format!("({}::HUGEINT & {all})", of.at(CAST))
                } else {
                    format!("({}::BIGINT & {all})", of.at(CAST))
                };
                let sql = if *minus { format!("(xor({low}, {0}) - {0})", 1i128 << (new - 1)) } else { low };
                Piece::bound(format!("{sql}::{duck}"), kind, CAST)
            }
        }
        // a number below zero starts again from the other end
        (Kind::Float(_) | Kind::Decimal(..), Kind::Int { signed: false, .. }) => {
            convert(fun("trunc", &[&of], INT64.or_null(null)).cast("BIGINT", INT64.or_null(null)), &kind, How::Plain)?
        }
        (Kind::Float(_) | Kind::Decimal(..), Kind::Int { .. }) => fun("trunc", &[&of], kind.clone()).cast(&duck, kind),
        (Kind::Float(_), Kind::Decimal(_, after)) => {
            let ten = format!("1{}", "0".repeat(usize::from(*after)));
            Piece::bound(format!("(trunc({} * {ten}) / {ten})::{duck}", of.at(TIMES)), kind, CAST)
        }
        (Kind::Decimal(_, before), Kind::Decimal(_, after)) if before > after => {
            let ten = format!("1{}", "0".repeat(usize::from(*after)));
            Piece::bound(format!("(trunc({} * {ten}) / {ten})::{duck}", of.at(TIMES)), kind, CAST)
        }
        (Kind::Int { .. } | Kind::Float(_) | Kind::Decimal(..), Kind::Float(_) | Kind::Decimal(..)) => {
            if of.of.kind == kind.kind { Piece { of: kind, ..of } } else { cast(&of)? }
        }
        (Kind::Int { .. } | Kind::Decimal(..) | Kind::Float(_), Kind::Bool) => {
            Piece::bound(format!("{} != 0", of.at(IN)), kind, COMPARE)
        }
        (Kind::Int { .. }, Kind::Date32) => Piece::bound(format!("{epoch} + {}::INTEGER", of.at(CAST)), kind, PLUS),
        (Kind::Int { bits: ..=16, signed: false }, Kind::Date) => {
            Piece::bound(format!("{epoch} + {}::INTEGER", of.at(CAST)), kind, PLUS)
        }
        (Kind::Int { .. }, Kind::Date) => {
            let (n, seconds) = (of.at(CAST), format!("epoch_ms({}::BIGINT * 1000)::DATE", of.at(CAST)));
            Piece::new(
                format!("case when {n} < 0 then {epoch} when {n} > 65535 then {seconds} else {epoch} + {n}::INTEGER end"),
                kind,
            )
        }
        (Kind::Int { .. }, Kind::Time { digits: None, .. }) => {
            let n = of.at(COMPARE);
            Piece::new(
                format!("epoch_ms((case when {n} < 0 then 0 when {n} > 4294967295 then 4294967295 else {n} end)::BIGINT * 1000)"),
                kind,
            )
        }
        (Kind::Int { .. }, Kind::Time { .. }) => Piece::new(format!("epoch_ms({}::BIGINT * 1000)", of.at(CAST)), kind),
        (Kind::Float(_) | Kind::Decimal(..), Kind::Time { digits, .. }) => {
            let time = Piece::new(
                format!("make_timestamp(trunc({}::DOUBLE * 1000000)::BIGINT)", of.at(CAST)),
                Kind::Time { digits: Some(6), zone: None },
            );
            cut(&time, digits.unwrap_or(0), kind)
        }
        (Kind::Date | Kind::Date32, Kind::Int { .. } | Kind::Float(_)) => {
            let days = Piece::bound(format!("{} - {epoch}", of.at(PLUS)), Kind::Int { bits: 32, signed: true }, PLUS).room(64);
            convert(days, &kind, How::Plain)?
        }
        (Kind::Time { digits, .. }, Kind::Int { .. } | Kind::Float(_) | Kind::Decimal(..)) => {
            let seconds = Piece::new(format!("epoch({})", of.sql), DOUBLE);
            let whole = Piece::new(format!("epoch_ms({}) // 1000", of.sql), INT64);
            match kind.kind {
                Kind::Int { .. } if digits.is_none() => Piece::bound(format!("epoch({})::{duck}", of.sql), kind, CAST),
                Kind::Int { .. } => Piece::bound(format!("({})::{duck}", whole.sql), kind, CAST),
                _ => cast(&seconds)?,
            }
        }
        (Kind::Date | Kind::Date32, Kind::Date | Kind::Date32) => Piece { of: kind, ..of },
        (Kind::Date | Kind::Date32, Kind::Time { zone, .. }) => {
            let sql = absolute(format!("{}::TIMESTAMP", of.at(CAST)), zone);
            Piece::bound(sql.clone(), kind, if sql.starts_with("timezone") { ATOM } else { CAST })
        }
        (Kind::Time { .. }, Kind::Date | Kind::Date32) => Piece::bound(format!("{}::DATE", local(&of)), kind, CAST),
        (Kind::Time { digits, zone: old }, Kind::Time { digits: new, zone }) => {
            // without a zone the old one stays
            let keep = Kind::Time { digits: *new, zone: zone.clone().or(old.clone()) };
            let kind = keep.or_null(kind.null);
            if digits.unwrap_or(0) > new.unwrap_or(0) { cut(&of, new.unwrap_or(0), kind) } else { Piece { of: kind, ..of } }
        }
        (Kind::Enum(_), Kind::Enum(_)) => cast(&of)?,
        (Kind::Array(a), Kind::Array(b)) => {
            if a.kind == b.kind || a.kind == Kind::Nothing {
                let sql = if a.kind == b.kind { of.sql.clone() } else { format!("{}::{duck}", of.at(CAST)) };
                Piece::bound(sql, kind.clone(), if a.kind == b.kind { of.bind } else { CAST })
            } else {
                let element = convert(Piece::new("_sin_e", (**a).clone()), b, How::Cast)?;
                Piece::new(format!("list_transform({}, lambda _sin_e: {})", of.sql, element.sql), kind)
            }
        }
        (Kind::Tuple(a), Kind::Tuple(b)) if a.len() == b.len() => {
            let mut parts = vec![];
            for (i, (name, to)) in b.iter().enumerate() {
                let part = super::calls::element(&of, &super::parse::Expr::Number(format!("{}", i + 1)))?;
                let part = convert(part, to, How::Cast)?;
                parts.push((name.clone().unwrap_or(format!("{}", i + 1)), part));
            }
            let sql = parts.iter().map(|(name, p)| format!("{}: {}", text(name), p.sql)).collect::<Vec<_>>().join(", ");
            Piece { inside: parts.into_iter().map(|p| p.1).collect(), ..Piece::new(format!("{{{sql}}}"), kind) }
        }
        (Kind::Tuple(a), Kind::Map(..)) if a.len() == 2 => {
            let (keys, values) = (
                super::calls::element(&of, &super::parse::Expr::Number("1".into()))?,
                super::calls::element(&of, &super::parse::Expr::Number("2".into()))?,
            );
            Piece::bound(format!("map({}, {})::{duck}", keys.sql, values.sql), kind, CAST)
        }
        (a, b) if a == b => Piece { of: kind, ..of },
        (Kind::Map(..), Kind::Map(..)) => cast(&of)?,
        _ => return Err(missing(&format!("{} as {}", of.of.name(), to.name()))),
    })
}

/// A time without its last digits.
fn cut(time: &Piece, digits: u8, of: Type) -> Piece {
    match digits {
        0 => Piece::new(format!("date_trunc('second', {})", time.sql), of),
        1..=3 => Piece::new(format!("date_trunc('millisecond', {})", time.sql), of),
        _ => Piece { of, ..time.clone() },
    }
}

/// A time or a day, some units later.
fn shift(time: &Piece, by: &Piece, unit: &str, back: bool) -> Res<Piece> {
    let sign = if back { "-" } else { "+" };
    let null = time.of.null || by.of.null;
    let by_text = by.fixed.clone().filter(|n| n.bytes().all(|c| c.is_ascii_digit()));
    let span = by_text.as_ref().map_or(format!("interval ({}) {unit}", by.sql), |n| format!("interval {n} {unit}"));
    let fine = match unit {
        "millisecond" => Some(3),
        "microsecond" => Some(6),
        "nanosecond" => return Err(missing("nanoseconds")),
        _ => None,
    };
    let shifted = match &time.of.kind {
        Kind::Date | Kind::Date32 if unit == "day" => {
            let n = by_text.unwrap_or(if by.bind >= CAST && by.sql.ends_with("::INTEGER") {
                by.sql.clone()
            } else {
                format!("{}::INTEGER", by.at(CAST))
            });
            Piece::bound(format!("{} {sign} {n}", time.at(PLUS)), time.of.kind.clone(), PLUS)
        }
        Kind::Date | Kind::Date32 if days(unit) => {
            Piece::bound(format!("({} {sign} {span})::DATE", time.at(PLUS)), time.of.kind.clone(), CAST)
        }
        Kind::Date32 => {
            Piece::bound(format!("{} {sign} {span}", time.at(PLUS)), Kind::Time { digits: fine.max(Some(3)), zone: None }, PLUS)
        }
        Kind::Date => Piece::bound(format!("{} {sign} {span}", time.at(PLUS)), Kind::Time { digits: fine, zone: None }, PLUS),
        Kind::Time { digits, zone } => {
            let of = Kind::Time { digits: digits.max(&fine).to_owned(), zone: zone.clone() };
            if days(unit) && zone.as_ref().is_some_and(|z| z != "UTC") {
                Piece::new(absolute(format!("{} {sign} {span}", local(time)), zone), of)
            } else {
                Piece::bound(format!("{} {sign} {span}", time.at(PLUS)), of, PLUS)
            }
        }
        Kind::Text => {
            return shift(
                &convert(time.clone(), &Type::from(Kind::Time { digits: Some(3), zone: None }), How::Plain)?,
                by,
                unit,
                back,
            );
        }
        other => return Err(missing(&format!("{} and an interval", Type::from(other.clone()).name()))),
    };
    // Date counts unsigned 16-bit days, DateTime unsigned 32-bit seconds. DateTime64 is signed even with precision 0.
    let calendar = matches!(unit, "month" | "quarter" | "year");
    let wrap = |value: String, mask: u32| {
        let value = if calendar { format!("greatest({value}, 0)") } else { value };
        format!("({value} & {mask})")
    };
    let value = match shifted.of.kind {
        Kind::Date => {
            let days = wrap(format!("date_diff('day', date '1970-01-01', {})", shifted.sql), u16::MAX.into());
            format!("date '1970-01-01' + {days}::INTEGER")
        }
        Kind::Time { digits: None, .. } => {
            let seconds = wrap(format!("epoch({})::BIGINT", shifted.sql), u32::MAX);
            format!("epoch_ms({seconds} * 1000)")
        }
        _ => return Ok(shifted.or_null(null)),
    };
    let value = if calendar && null { format!("case when {} is not null then {value} end", shifted.at(COMPARE)) } else { value };
    Ok(Piece::new(format!("({value})"), shifted.of).or_null(null))
}

/// Week boundaries in the first few days of 1970 cannot be represented by Date.
fn week(sql: String) -> Piece {
    Piece::new(format!("case when {sql} < date '1970-01-01' then date '1970-01-01' else {sql} end"), Kind::Date)
}

/// The start of a unit, with the type that ClickHouse has for it.
fn start(time: &Piece, unit: &str) -> Res<Piece> {
    let null = time.of.null;
    Ok(match &time.of.kind {
        Kind::Text => return start(&convert(time.clone(), &Type::from(DATETIME), How::Plain)?, unit),

        Kind::Date | Kind::Date32 | Kind::Time { .. } if ["week", "month", "quarter", "year"].contains(&unit) => {
            let of = if matches!(time.of.kind, Kind::Date | Kind::Date32) { time.sql.clone() } else { local(time) };
            let sql = format!("date_trunc('{unit}', {of})::DATE");
            if unit == "week" { week(sql) } else { Piece::bound(sql, Kind::Date, CAST) }
        }
        Kind::Date | Kind::Date32 => Piece::bound(format!("{}::TIMESTAMP", time.at(CAST)), DATETIME, CAST),
        Kind::Time { digits, zone } => {
            let digits = match unit {
                "millisecond" => digits.map(|d| d.min(3)),
                "second" if digits.is_some() => *digits,
                _ => None,
            };
            let of = Kind::Time { digits, zone: zone.clone() };
            let same = zone.as_ref().is_none_or(|z| z == "UTC");
            let sql = format!("date_trunc('{unit}', {})", if same { time.sql.clone() } else { local(time) });
            let sql = if same { sql } else { absolute(sql, zone) };
            // A DateTime cannot store a negative timestamp. Use the first local midnight it can store.
            if unit == "day" && !same && matches!(time.of.kind, Kind::Time { digits: None, .. }) {
                let first = absolute("timestamp '1970-01-01'".into(), zone);
                let limit = format!("case when {first} < timestamp '1970-01-01' then {first} + interval 1 day else {first} end");
                Piece::new(format!("case when {sql} < timestamp '1970-01-01' then {limit} else {sql} end"), of)
            } else {
                Piece::new(sql, of)
            }
        }
        other => return Err(missing(&format!("the start of a {unit} of {}", Type::from(other.clone()).name()))),
    }
    .or_null(null))
}

/// The start of the span of several units in which a time is.
fn bucket(time: &Piece, by: &Piece) -> Res<Piece> {
    let (Kind::Interval(unit), Some(n)) = (&by.of.kind, by.inside.first().and_then(|n| n.fixed.clone())) else {
        return Err(missing("an interval that is computed in `toStartOfInterval`"));
    };
    if n == "1" {
        return start(time, unit);
    }
    let zone = match &time.of.kind {
        Kind::Time { zone, .. } => zone.clone(),
        _ => None,
    };
    let of = if matches!(time.of.kind, Kind::Date | Kind::Date32) { time.sql.clone() } else { local(time) };
    let origin = if unit == "week" { "1970-01-05" } else { "1970-01-01" };
    let sql = format!("time_bucket(interval {n} {unit}, {of}, date '{origin}')");
    Ok(match unit.as_str() {
        "week" => week(format!("{sql}::DATE")),
        "month" | "quarter" | "year" => Piece::bound(format!("{sql}::DATE"), Kind::Date, CAST),
        _ => {
            let sql = format!("time_bucket(interval {n} {unit}, {of}::TIMESTAMP, timestamp '{origin}')");
            Piece::new(absolute(sql, &zone), Kind::Time { digits: None, zone })
        }
    }
    .or_null(time.of.null))
}

/// `+`, `-`, `*`, `/`, `%` and `intDiv`
fn arithmetic(name: &str, a: &Piece, b: &Piece) -> Res<Piece> {
    let null = a.of.null || b.of.null;
    let dated = |p: &Piece| matches!(p.of.kind, Kind::Date | Kind::Date32 | Kind::Time { .. });
    let back = name == "minus";
    match (&a.of.kind, &b.of.kind) {
        (_, Kind::Interval(unit)) if dated(a) || a.of.kind == Kind::Text => return shift(a, &b.inside[0], unit, back),
        (Kind::Interval(unit), _) if dated(b) => return shift(b, &a.inside[0], unit, false),
        (_, Kind::Int { .. }) if dated(a) => {
            return shift(a, b, if matches!(a.of.kind, Kind::Date | Kind::Date32) { "day" } else { "second" }, back);
        }
        (Kind::Int { .. }, _) if dated(b) => {
            return shift(b, a, if matches!(b.of.kind, Kind::Date | Kind::Date32) { "day" } else { "second" }, false);
        }
        (Kind::Date | Kind::Date32, Kind::Date | Kind::Date32) if back => {
            let of = Kind::Int { bits: 32, signed: true };
            return Ok(Piece::bound(format!("{} - {}", a.at(PLUS), b.at(TIMES)), of, PLUS).room(64).or_null(null));
        }
        (Kind::Time { digits: p, .. }, Kind::Time { digits: q, .. }) if back => {
            return Ok(match p.max(q).filter(|d| *d > 0) {
                None => {
                    fun("date_diff", &[&Piece::new("'second'", Kind::Text), b, a], Kind::Int { bits: 32, signed: true }).room(64)
                }
                Some(digits) => {
                    let of = Kind::Decimal(18, digits);
                    Piece::bound(
                        format!("(date_diff('microsecond', {}, {}) * 0.000001)::DECIMAL(18, {})", b.sql, a.sql, digits.min(6)),
                        of,
                        CAST,
                    )
                }
            }
            .or_null(null));
        }
        _ => {}
    }
    let (a, b) = (number(a.clone()), number(b.clone()));
    if a.of.kind == Kind::Nothing || b.of.kind == Kind::Nothing {
        return Ok(Piece::new("null", Kind::Nothing).or_null(true));
    }
    if !a.of.number() || !b.of.number() {
        return Err(missing(&format!("`{name}` of {} and {}", a.of.name(), b.of.name())));
    }
    let (sign, bind) = match name {
        "plus" => ("+", PLUS),
        "minus" => ("-", PLUS),
        "multiply" => ("*", TIMES),
        "divide" => ("/", TIMES),
        "modulo" => ("%", TIMES),
        _ => ("//", TIMES),
    };
    let write = |a: &Piece, b: &Piece, of: Type| {
        let strong = if sign == "+" || sign == "*" { bind } else { bind + 1 };
        Piece::bound(format!("{} {sign} {}", a.at(bind), b.at(strong)), of, bind).or_null(null)
    };
    let zero = |p: &Piece| {
        p.fixed
            .as_ref()
            .map_or(!(p.sql.starts_with("nullif(") && p.sql.ends_with(", 0)")), |n| n.trim_matches(['0', '.', '-']).is_empty())
    };
    let float = |p: &Piece, other: &Piece| match (&p.of.kind, &p.fixed) {
        (Kind::Float(32), _) => p.cast("DOUBLE", DOUBLE),
        // 1.5 is exact to DuckDB, but next to a number that is not it makes no difference
        (Kind::Float(_), Some(n)) if other.of.kind == DOUBLE && other.fixed.is_none() => Piece { sql: n.clone(), ..p.clone() },
        _ => p.clone(),
    };
    match (&a.of.kind, &b.of.kind) {
        (Kind::Int { bits, signed }, Kind::Int { bits: more, signed: minus }) => {
            let most = *bits.max(more);
            let next = if most < 64 { most * 2 } else { most };
            let of = match name {
                "plus" | "multiply" => Kind::Int { bits: next, signed: *signed || *minus },
                "minus" => Kind::Int { bits: next, signed: true },
                "divide" => DOUBLE,
                "modulo" => Kind::Int { bits: if *signed && *more < 64 { more * 2 } else { *more }, signed: *signed },
                _ => Kind::Int { bits: *bits, signed: *signed || *minus },
            };
            let wide = |p: &Piece| p.cast("BIGINT", p.of.clone()).room(64);
            let room = |p: &Piece| if p.fixed.is_some() { 0 } else { p.of.room };
            let most_room = room(&a).max(room(&b));
            if name == "divide" {
                return Ok(write(&a, &b, of.into()).nan(zero(&b)));
            }
            if name == "intdiv" && signed != minus {
                return Err(missing("`intDiv` with both signed and unsigned arguments"));
            }
            if name == "modulo" || name == "intdiv" {
                return Ok(write(&a, &b, of.into()).room(most_room));
            }
            if most == 64 && name == "multiply" {
                // Compute the low 64 bits before narrowing. Masking the factors also avoids signed 128-bit overflow.
                let low = |x: &Piece| format!("({}::HUGEINT & 18446744073709551615)::UHUGEINT", x.at(CAST));
                let bits = format!("(({} * {}) & 18446744073709551615::UHUGEINT)::HUGEINT", low(&a), low(&b));
                let value = Piece::bound(bits, Kind::Int { bits: 128, signed: true }, CAST).or_null(null);
                return convert(value, &of.into(), How::Plain);
            }
            let need = if of == UINT64 { 64 } else { next.min(64) };
            if most_room >= need || of == UINT64 && (a.of.kind == UINT64 || b.of.kind == UINT64) {
                return Ok(write(&a, &b, of.into()).room(most_room));
            }
            // DuckDB would add two small numbers in a type as small as theirs
            let (a, b) = if a.fixed.is_none() || b.fixed.is_some() { (wide(&a), b) } else { (a, wide(&b)) };
            Ok(write(&a, &b, of.into()).room(64))
        }
        (Kind::Float(_), _) | (_, Kind::Float(_)) => {
            let (a, b) = (float(&a, &b), float(&b, &a));
            if name == "intdiv" {
                return Ok(Piece::bound(format!("trunc({} / {})::BIGINT", a.at(TIMES), b.at(MINUS)), INT64, CAST).or_null(null));
            }
            // DuckDB takes 1.5 for a decimal, and ClickHouse computes with a float
            let exact = |p: &Piece| matches!(p.of.kind, Kind::Decimal(..));
            let (a, b) = if exact(&a) || exact(&b) { (a.clone(), b.clone()) } else { (a, b) };
            Ok(write(&a, &b, DOUBLE.into()).nan(a.of.nan || b.of.nan || name == "divide" && zero(&b)))
        }
        _ => {
            let scale = |p: &Piece| if let Kind::Decimal(all, after) = p.of.kind { (all, after) } else { (0, 0) };
            let ((p, s), (q, t)) = (scale(&a), scale(&b));
            let whole = p == 0 || q == 0;
            let wide = |most: u8| [9, 18, 38, 76].into_iter().find(|w| most <= *w).unwrap_or(76);
            let most = if whole { p.max(q) } else { wide(p.max(q)) };
            match name {
                "plus" | "minus" => Ok(write(&a, &b, Kind::Decimal(most, s.max(t)).into())),
                "multiply" => Ok(write(&a, &b, Kind::Decimal(most, s + t).into())),
                "modulo" if s == t => Ok(write(&a, &b, Kind::Decimal(most, s).into())),
                "divide" => {
                    // the result has as many digits after the point as the first number, and the others are cut off
                    let s = if p == 0 { t } else { s };
                    let ten = |n: u8| format!("1{}", "0".repeat(usize::from(n)));
                    let (up, down) = (ten(s + t), ten(t));
                    let quotient = format!("({} * {up})::HUGEINT // ({} * {down})::HUGEINT", a.at(TIMES), b.at(TIMES));
                    let of = Kind::Decimal(most, s);
                    Ok(if s == 0 {
                        Piece::bound(quotient, of, TIMES)
                    } else {
                        Piece::bound(format!("({quotient}) * 0.{}1", "0".repeat(usize::from(s) - 1)), of, TIMES)
                    }
                    .or_null(null))
                }
                _ => Err(missing(&format!("`{name}` of {} and {}", a.of.name(), b.of.name()))),
            }
        }
    }
}

/// The path of a key in a JSON text.
fn path(keys: &[Piece]) -> Res<String> {
    if keys.iter().any(|k| k.fixed.is_none() && k.of.kind == Kind::Text) {
        let part = |key: &Piece| match (&key.fixed, &key.of.kind) {
            (None, Kind::Text) => Ok(format!("'.\"' || {} || '\"'", key.at(PLUS))),
            _ => Ok(format!("'{}", path(std::slice::from_ref(key))?.trim_start_matches("'$"))),
        };
        return Ok(format!("'$' || {}", keys.iter().map(part).collect::<Res<Vec<_>>>()?.join(" || ")));
    }
    let mut path = "$".to_string();
    for key in keys {
        match (&key.fixed, &key.of.kind) {
            (Some(name), Kind::Text) => path += &format!(".\"{}\"", name.replace('"', "\\\"")),
            (Some(n), Kind::Int { signed: false, .. }) if n != "0" => {
                path += &format!("[{}]", n.parse::<u64>().map_or(0, |n| n - 1))
            }
            (Some(n), Kind::Int { signed: true, .. }) => path += &format!("[#{n}]"),
            _ => return Err(missing("a key of JSON that is computed")),
        }
    }
    let simple = path.replace('"', "");
    let plain = keys.iter().all(|k| k.fixed.as_ref().is_some_and(|n| n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')));
    Ok(text(if plain { &simple } else { &path }))
}

fn json(name: &str, args: &[Piece]) -> Res<Option<Piece>> {
    let Some((of, keys)) = args.split_first() else { return Ok(None) };
    let null = of.of.null;
    // a text that is no JSON has nothing in it, while DuckDB stops
    let of = Piece::new(format!("try_cast({} as JSON)", of.sql), of.of.clone());
    let string = |keys: &[Piece]| Ok::<_, String>(format!("json_extract_string({}, {})", of.sql, path(keys)?));
    let raw = |keys: &[Piece]| Ok::<_, String>(format!("json_extract({}, {})", of.sql, path(keys)?));
    let typed = |keys: &[Piece], to: &Type| -> Res<Piece> {
        let found = Piece::new(string(keys)?, Kind::Text.or_null(true));
        Ok(match &to.kind {
            Kind::Text => found,
            Kind::Int { .. } => convert(
                Piece::new(format!("try_cast({} as DOUBLE)", found.sql), DOUBLE.or_null(true)),
                &to.clone().or_null(true),
                How::Plain,
            )?,
            Kind::Array(of) => {
                let list = Type::from(Kind::Array(of.clone())).duck().map_err(|what| missing(&format!("the type {what}")))?;
                Piece::new(format!("try_cast({} as {list})", raw(keys)?), to.clone())
            }
            _ => convert(found, &to.clone().or_null(true), How::OrNull)?,
        })
    };
    let or_blank = |piece: Piece, to: &Type| if to.null { Ok(piece) } else { Piece { of: to.clone(), ..piece }.filled() };
    let kind = match name {
        "jsonextractstring" | "simplejsonextractstring" | "visitparamextractstring" => Kind::Text.into(),
        "jsonextractint" | "simplejsonextractint" | "visitparamextractint" => INT64.into(),
        "jsonextractuint" | "simplejsonextractuint" | "visitparamextractuint" => UINT64.into(),
        "jsonextractfloat" | "simplejsonextractfloat" | "visitparamextractfloat" => DOUBLE.into(),
        "jsonextractbool" | "simplejsonextractbool" | "visitparamextractbool" => {
            // a text is not true, whatever it says, and a whole number is, if it is not zero
            let found = Piece::new(format!("regexp_matches({}::VARCHAR, '^(true|-?[1-9][0-9]*)$')", raw(keys)?), Kind::Truth);
            return Ok(Some(found.filled()?.or_null(null)));
        }
        "jsonextractkeys" => {
            let sql = if keys.is_empty() {
                format!("json_keys({})", of.sql)
            } else {
                format!("json_keys({}, {})", of.sql, path(keys)?)
            };
            return Ok(Some(Piece::new(format!("coalesce({sql}, [])"), Kind::Array(Box::new(Kind::Text.into())))));
        }
        "jsonextractkeysandvalues" | "jsonextractkeysandvaluesraw" => {
            let (keys, to) = match keys.split_last() {
                Some((to, keys)) if name.ends_with("values") => (keys, Type::read(to.fixed.as_deref().unwrap_or_default())),
                _ => (keys, Kind::Text.into()),
            };
            if to.kind != Kind::Text {
                return Err(missing(&format!("`JSONExtractKeysAndValues` with {}", to.name())));
            }
            let inside = if keys.is_empty() { of.sql.clone() } else { raw(keys)? };
            let get = if name.ends_with("raw") { "json_extract" } else { "json_extract_string" };
            let pair = format!("{{'1': _sin_k, '2': {get}({inside}, '$.\"' || _sin_k || '\"')::VARCHAR}}");
            let of = Kind::Tuple(vec![(None, Kind::Text.into()), (None, Kind::Text.into())]);
            return Ok(Some(Piece::new(
                format!("coalesce(list_transform(json_keys({inside}), lambda _sin_k: {pair}), [])"),
                Kind::Array(Box::new(of.into())),
            )));
        }
        "jsontype" => {
            let sql = if keys.is_empty() {
                format!("json_type({})", of.sql)
            } else {
                format!("json_type({}, {})", of.sql, path(keys)?)
            };
            const NAMES: [(&str, &str); 7] = [
                ("VARCHAR", "String"),
                ("UBIGINT", "Int64"),
                ("BIGINT", "Int64"),
                ("DOUBLE", "Double"),
                ("BOOLEAN", "Bool"),
                ("ARRAY", "Array"),
                ("OBJECT", "Object"),
            ];
            let whens: String = NAMES.iter().map(|(duck, click)| format!(" when '{duck}' then '{click}'")).collect();
            return Ok(Some(Piece::new(format!("case {sql}{whens} else 'Null' end"), Kind::Text).or_null(null)));
        }
        "tojsonstring" => {
            return Ok(Some(Piece::new(format!("replace({}, '/', '\\/')", as_json(&args[0])?), Kind::Text).or_null(null)));
        }
        "jsonextract" => {
            let Some((to, keys)) = keys.split_last() else { return Ok(None) };
            let Some(to) = &to.fixed else { return Err(missing("a type that is computed")) };
            let to = Type::read(to);
            return Ok(Some(or_blank(typed(keys, &to)?, &to)?.or_null(null)));
        }
        "jsonextractraw" => {
            return Ok(Some(Piece::new(format!("coalesce({}::VARCHAR, '')", raw(keys)?), Kind::Text).or_null(null)));
        }
        "jsonextractarrayraw" => {
            let list = Kind::Array(Box::new(Kind::Text.into()));
            let path = path(keys)?;
            let all = path.strip_suffix('\'').map_or(format!("{path} || '[*]'"), |path| format!("{path}[*]'"));
            return Ok(Some(Piece::new(format!("coalesce(json_extract({}, {all})::VARCHAR[], [])", of.sql), list)));
        }
        "jsonhas" | "simplejsonhas" | "visitparamhas" => {
            return Ok(Some(
                Piece::new(format!("coalesce(json_exists({}, {}), false)", of.sql, path(keys)?), Kind::Truth).or_null(null),
            ));
        }
        "jsonlength" => {
            return Ok(Some(
                Piece::new(format!("coalesce(json_array_length({}, {})::BIGINT, 0)", of.sql, path(keys)?), UINT64)
                    .room(64)
                    .or_null(null),
            ));
        }
        "json_value" => {
            let [key] = keys else { return Ok(None) };
            return Ok(Some(
                Piece::new(format!("coalesce(json_extract_string({}, {}), '')", of.sql, key.sql), Kind::Text).or_null(null),
            ));
        }
        "isvalidjson" => return Ok(Some(Piece::new(format!("json_valid({})", args[0].sql), Kind::Truth).or_null(null))),
        _ => return Ok(None),
    };
    Ok(Some(or_blank(typed(keys, &kind)?, &kind)?.or_null(null)))
}

/// A value as JSON, in SQL that gives a text.
fn as_json(value: &Piece) -> Res<String> {
    fn plain(of: &Type) -> bool {
        match &of.kind {
            Kind::Text
            | Kind::Int { .. }
            | Kind::Bool
            | Kind::Date
            | Kind::Date32
            | Kind::Uuid
            | Kind::Enum(_)
            | Kind::Decimal(_, 0)
            | Kind::Time { digits: None, .. } => true,
            Kind::Array(of) => plain(of),
            Kind::Map(key, of) => {
                matches!(key.kind, Kind::Text | Kind::Int { .. } | Kind::Date | Kind::Date32 | Kind::Enum(_)) && plain(of)
            }
            Kind::Tuple(parts) => parts.iter().all(|(name, of)| name.is_some() && plain(of)),
            _ => false,
        }
    }
    let value = number(value.clone());
    let all = format!("to_json({})::VARCHAR", value.sql);
    Ok(match &value.of.kind {
        _ if plain(&value.of) => all,
        Kind::Float(_) => format!(
            "case when isfinite({}) then {} when {} is not null then 'null' end",
            value.sql,
            words(&value)?.sql,
            value.at(COMPARE)
        ),
        Kind::Decimal(..) => words(&value)?.sql,
        Kind::Time { .. } => format!("to_json({})::VARCHAR", words(&value)?.sql),
        Kind::Array(one) => {
            let inside = as_json(&Piece::new("_sin_e", (**one).clone()))?;
            let inside = if one.null { format!("coalesce({inside}, 'null')") } else { inside };
            format!("'[' || array_to_string(list_transform({}, lambda _sin_e: {inside}), ',') || ']'", value.sql)
        }
        Kind::Tuple(parts) if parts.iter().all(|(name, _)| name.is_none()) => {
            let part = |(i, (_, of)): (usize, &(Option<String>, Type))| {
                let part = as_json(&super::calls::element(&value, &super::parse::Expr::Number(format!("{}", i + 1)))?)?;
                Ok(if of.null { format!("coalesce({part}, 'null')") } else { part })
            };
            format!("'[' || {} || ']'", parts.iter().enumerate().map(part).collect::<Res<Vec<_>>>()?.join(" || ',' || "))
        }
        _ => return Err(missing(&format!("`toJSONString` of {}", value.of.name()))),
    })
}

/// How many groups a pattern has.
fn groups(pattern: &str) -> usize {
    pattern.replace("\\\\", "").replace("\\(", "").replace("(?", "").matches('(').count()
}

/// Everything that ClickHouse's `formatDateTime` and DuckDB's `strftime` have for the same.
fn format(of: &str) -> Res<String> {
    let mut out = String::new();
    let mut chars = of.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        out += match chars.next().unwrap_or('%') {
            'i' => "%M",
            'M' => "%B",
            'W' => "%A",
            'h' => "%I",
            's' | 'S' => "%S",
            'F' => "%Y-%m-%d",
            'T' => "%H:%M:%S",
            'R' => "%H:%M",
            'D' => "%m/%d/%y",
            'r' => "%I:%M %p",
            'Y' => "%Y",
            'm' => "%m",
            'd' => "%d",
            'H' => "%H",
            'I' => "%I",
            'j' => "%j",
            'y' => "%y",
            'b' => "%b",
            'a' => "%a",
            'p' => "%p",
            'f' => "%f",
            'V' => "%V",
            'G' => "%G",
            'u' => "%u",
            'w' => "%w",
            '%' => "%%",
            other => return Err(missing(&format!("`%{other}` in `formatDateTime`"))),
        };
    }
    Ok(out)
}

/// The number of a part of a time: `toMonth(d)`, also in another time zone.
fn part(name: &str, time: &Piece, zone: Option<&Piece>) -> Res<Option<Piece>> {
    let small = |bits: u16| Kind::Int { bits, signed: false };
    let (duck, bits) = match name {
        "toyear" | "year" => ("year", 16),
        "toquarter" | "quarter" => ("quarter", 8),
        "tomonth" | "month" => ("month", 8),
        "todayofmonth" | "day" | "dayofmonth" => ("day", 8),
        "todayofweek" | "dayofweek" => ("isodow", 8),
        "todayofyear" | "dayofyear" => ("dayofyear", 16),
        "toisoweek" => ("week", 8),
        "toisoyear" => ("isoyear", 16),
        "tohour" | "hour" => ("hour", 8),
        "tominute" | "minute" => ("minute", 8),
        "tosecond" | "second" => ("second", 8),
        "tomillisecond" => ("millisecond", 16),
        _ => return Ok(None),
    };
    let time = if time.of.kind == Kind::Text {
        convert(time.clone(), &Type::from(Kind::Time { digits: Some(3), zone: None }), How::Plain)?
    } else {
        time.clone()
    };
    let time = zoned(&time, zone)?;
    if !matches!(time.of.kind, Kind::Date | Kind::Date32 | Kind::Time { .. }) {
        return Err(missing(&format!("`{name}` of {}", time.of.name())));
    }
    let of = if matches!(time.of.kind, Kind::Date | Kind::Date32) || local(&time) == time.at(CAST) {
        time.sql.clone()
    } else {
        local(&time)
    };
    let sql = if duck == "millisecond" { format!("{duck}({of}) % 1000") } else { format!("{duck}({of})") };
    let bind = if duck == "millisecond" { TIMES } else { ATOM };
    Ok(Some(Piece::bound(sql, small(bits), bind).room(64).or_null(time.of.null)))
}

/// The type and the way of `toInt32OrNull` and all others of its kind.
fn turned(name: &str, args: &[Piece]) -> Option<Res<Piece>> {
    let rest = name.strip_prefix("to")?;
    let (rest, how) = [("ornull", How::OrNull), ("orzero", How::OrZero), ("ordefault", How::OrZero)]
        .into_iter()
        .find_map(|(end, how)| Some((rest.strip_suffix(end)?, how)))
        .unwrap_or((rest, How::Plain));
    let number = |i: usize| args.get(i).and_then(|a| a.fixed.as_ref()?.parse::<u8>().ok());
    let zone = |i: usize| args.get(i).map(|a| a.fixed.clone().ok_or_else(|| missing("a time zone that is computed"))).transpose();
    let kind = match rest {
        "string" if args.len() == 1 => Kind::Text,
        // a shorter text gets zeros behind it, which hardly any other engine has a text for
        "fixedstring" => match (args.first()?.fixed.as_ref().map(String::len), number(1)) {
            (Some(length), Some(size)) if length == usize::from(size) => Kind::Text,
            _ => return Some(Err(missing("`toFixedString` of a text that can be shorter"))),
        },
        "bool" => Kind::Bool,
        "uuid" => Kind::Uuid,
        "float32" => Kind::Float(32),
        "float64" => DOUBLE,
        "date" => Kind::Date,
        "date32" => Kind::Date32,
        "datetime" | "datetime32" => match zone(1) {
            Ok(zone) => Kind::Time { digits: None, zone },
            Err(why) => return Some(Err(why)),
        },
        "datetime64" => match zone(2) {
            Ok(zone) => Kind::Time { digits: Some(number(1).unwrap_or(3)), zone },
            Err(why) => return Some(Err(why)),
        },
        "decimal32" => Kind::Decimal(9, number(1)?),
        "decimal64" => Kind::Decimal(18, number(1)?),
        "decimal128" => Kind::Decimal(38, number(1)?),
        other => match Type::read(other).kind {
            Kind::Int { bits, signed } if other.contains("int") && !other.starts_with("interval") => Kind::Int { bits, signed },
            _ => return None,
        },
    };
    let mut of = args.first()?.clone();
    if matches!(kind, Kind::Time { .. }) && of.of.kind == Kind::Text && of.fixed.as_ref().is_some_and(|s| s.ends_with('Z')) {
        // The ordinary parser rejects the UTC suffix. parseDateTimeBestEffort accepts it.
        if how == How::OrNull {
            return Some(Ok(Piece::bound("null::TIMESTAMP", kind.or_null(true), CAST)));
        }
        return Some(Err(missing("a UTC suffix in an ordinary timestamp conversion")));
    }
    if rest == "date" && args.len() == 2 {
        // `toDate(time, 'Europe/Prague')`
        of = match zoned(&of, args.get(1)) {
            Ok(of) => of,
            Err(why) => return Some(Err(why)),
        };
    }
    if matches!(rest, "string") {
        return Some(words(&of));
    }
    Some(convert(of, &kind.into(), how))
}

/// A function of values. Nothing if sin does not know it.
pub fn plain(name: &str, a: &[Piece]) -> Res<Option<Piece>> {
    let null = a.iter().any(|p| p.of.null);
    if let Some(done) = turned(name, a) {
        return done.map(Some);
    }
    if let [time] | [time, _] = a
        && !(name == "todayofweek" && a.len() == 2)
        && let Some(done) = part(name, time, a.get(1))?
    {
        return Ok(Some(done));
    }
    if name.contains("json") || name.starts_with("visitparam") {
        return json(name, a);
    }
    let int = |bits: u16, signed: bool| Kind::Int { bits, signed };
    let texts = || a.iter().map(words).collect::<Res<Vec<_>>>();
    let list = |of: &Type| Kind::Array(Box::new(of.clone()));
    let count = |sql: String| Piece::new(sql, UINT64).room(64);
    let element = |p: &Piece| match &p.of.kind {
        Kind::Array(of) => Ok((**of).clone()),
        _ => Err(missing(&format!("`{name}` with {}", p.of.name()))),
    };
    let float = |duck: &str| {
        let all: Vec<Piece> = a.iter().map(|p| number(p.clone())).collect();
        fun(duck, &all.iter().collect::<Vec<_>>(), DOUBLE)
    };
    let piece = match (name, a) {
        // ---------------------------------------------------------------- operators
        ("plus" | "minus" | "multiply" | "divide" | "modulo" | "intdiv", [x, y]) => arithmetic(name, x, y)?,
        ("moduloorzero" | "intdivorzero", [x, y]) => {
            let of = arithmetic(name.trim_end_matches("orzero"), x, y)?;
            Piece::new(format!("case when {} = 0 then 0 else {} end", y.at(IN), of.sql), of.of)
        }
        ("positivemodulo" | "positive_modulo" | "pmod", [x, y]) => {
            let of = arithmetic("modulo", x, y)?;
            let kind = if let Kind::Int { bits, .. } = y.of.kind { int(bits, false).room(of.of.room) } else { of.of };
            Piece::bound(format!("({0} % {1} + {1}) % {1}", x.at(TIMES), y.at(MINUS)), kind, TIMES)
        }
        ("negate", [x]) => {
            let x = number(x.clone());
            let of = match x.of.kind {
                Kind::Int { bits, signed } => int(if signed || bits == 64 { bits } else { bits * 2 }, true),
                ref other => other.clone(),
            };
            let wide = matches!(x.of.kind, Kind::Int { signed: false, .. }) && x.of.room < 32;
            let x = if wide { x.cast("BIGINT", x.of.clone()).room(64) } else { x };
            let room = if x.of.whole() { x.of.room } else { 0 };
            Piece::bound(format!("-{}", x.at(CAST)), Type { nan: x.of.nan, ..of.into() }, MINUS).room(room)
        }
        ("concat", all) if all.len() > 1 => {
            if let Kind::Array(_) = all[0].of.kind {
                return plain("arrayconcat", a);
            }
            let sql = texts()?.iter().map(|p| p.at(PLUS)).collect::<Vec<_>>().join(" || ");
            Piece::bound(sql, Kind::Text, OTHER)
        }
        ("concat", [x]) => words(x)?,
        ("concatwithseparator" | "concat_ws", [sep, rest @ ..]) if !rest.is_empty() => {
            let parts = rest.iter().map(|p| Ok(words(p)?.at(PLUS))).collect::<Res<Vec<_>>>()?;
            Piece::bound(parts.join(&format!(" || {} || ", sep.at(PLUS))), Kind::Text, OTHER)
        }
        ("isnull", [x]) => return Ok(Some(Piece::bound(format!("{} is null", x.at(COMPARE)), Kind::Truth, IS))),
        ("isnotnull", [x]) => return Ok(Some(Piece::bound(format!("{} is not null", x.at(COMPARE)), Kind::Truth, IS))),
        ("iszeroornull", [x]) => return Ok(Some(Piece::new(format!("coalesce({} = 0, true)", x.at(IN)), Kind::Truth))),
        ("between" | "notbetween", [x, from, to]) => {
            let edge = |p: &Piece| match (&p.of.kind, &x.of.kind) {
                (Kind::Text, Kind::Time { .. }) => convert(p.clone(), &x.of.clone().or_null(p.of.null), How::Plain),
                _ => Ok(p.clone()),
            };
            let plain = |p: &Piece| if p.of.kind == DOUBLE { p.fixed.clone().unwrap_or(p.at(OTHER)) } else { p.at(OTHER) };
            let word = if name == "between" { "between" } else { "not between" };
            Piece::bound(format!("{} {word} {} and {}", x.at(OTHER), plain(&edge(from)?), plain(&edge(to)?)), Kind::Truth, IN)
        }
        ("like" | "notlike" | "ilike" | "notilike", [x, like]) => {
            let word = [("like", "like"), ("notlike", "not like"), ("ilike", "ilike"), ("notilike", "not ilike")]
                .iter()
                .find(|w| w.0 == name)
                .unwrap()
                .1;
            let escape = if like.fixed.as_ref().is_none_or(|l| l.contains('\\')) { " escape '\\'" } else { "" };
            Piece::bound(format!("{} {word} {}{escape}", words(x)?.at(OTHER), like.at(OTHER)), Kind::Truth, IN)
        }
        ("xor", [x, y]) => {
            let test =
                |p: &Piece| if matches!(p.of.kind, Kind::Truth | Kind::Bool) { p.at(IN) } else { format!("({} != 0)", p.at(IN)) };
            Piece::bound(format!("{} != {}", test(x), test(y)), Kind::Truth, COMPARE)
        }
        ("arrayelement", [x, at]) if at.of.whole() && at.fixed.is_none() && !(1..=64).contains(&at.of.room) => {
            return plain(name, &[x.clone(), at.cast("BIGINT", at.of.clone()).room(64)]);
        }
        ("arrayelement", [x, at]) => match &x.of.kind {
            Kind::Array(of) => {
                let found = Piece::new(format!("{}[{}::BIGINT]", x.at(ATOM), at.at(CAST)), (**of).clone().or_null(true));
                let piece = if of.null { found } else { Piece { of: (**of).clone(), ..found }.filled()? };
                return Ok(Some(piece));
            }
            Kind::Map(_, of) => {
                let found = Piece::new(format!("{}[{}]", x.at(ATOM), at.sql), (**of).clone());
                return Ok(Some(if of.null { found } else { found.filled()? }));
            }
            Kind::Tuple(_) => {
                return super::calls::element(x, &super::parse::Expr::Number(at.fixed.clone().unwrap_or_default())).map(Some);
            }
            _ => return Err(missing(&format!("an element of {}", x.of.name()))),
        },
        ("arrayelementornull", [x, at]) => Piece::new(format!("{}[{}]", x.at(ATOM), at.sql), element(x)?.or_null(true)),
        // ---------------------------------------------------------------- NULL and choices
        ("coalesce" | "ifnull", all) if !all.is_empty() => {
            // what stands behind the first one that is never NULL does not count
            let end = all.iter().position(|p| !p.of.null).map_or(all.len(), |i| i + 1);
            let some: Vec<Piece> = all[..end].iter().filter(|p| p.of.kind != Kind::Nothing).cloned().collect();
            let (parts, of) = unify(some)?;
            let of = Type { null: all[..end].iter().all(|p| p.of.null), ..of };
            return Ok(Some(match parts.as_slice() {
                [] => Piece::new("null", Kind::Nothing).or_null(true),
                [one] => Piece { of, ..one.clone() },
                many => fun("coalesce", &many.iter().collect::<Vec<_>>(), of),
            }));
        }
        ("nullif", [x, y]) => {
            let (parts, _) = unify(vec![x.clone(), y.clone()])?;
            return Ok(Some(fun("nullif", &[&parts[0], &parts[1]], parts[0].of.clone()).or_null(true)));
        }
        ("assumenotnull", [x]) => return Ok(Some(if x.of.null { x.clone().filled()? } else { x.clone() })),
        ("tonullable", [x]) => x.clone().or_null(true),
        ("tolowcardinality" | "materialize" | "identity" | "ignorenothing" | "tovalidutf8", [x]) => x.clone(),
        ("greatest" | "least", all) if !all.is_empty() => {
            // A constant and a vector can give different answers for a NaN on the right.
            if all.len() == 2 && all[1].of.nan {
                return Err(missing(&format!("`{name}` with a second argument that can be `nan`")));
            }
            let some = |p: &Piece| {
                if p.of.nan { Piece::new(format!("nullif({}, 'nan'::DOUBLE)", p.sql), p.of.clone()) } else { p.clone() }
            };
            if all.iter().all(|p| p.of.nan || p.of.null) && all.iter().any(|p| p.of.nan) {
                return Err(missing(&format!("`{name}` of numbers that can all be `nan`")));
            }
            let (parts, of) = unify(all.iter().map(some).collect())?;
            fun(name, &parts.iter().collect::<Vec<_>>(), Type { null, nan: false, ..of })
        }
        ("throwif", [test, rest @ ..]) => {
            let why = rest.first().map_or("'Value passed to throwIf function is non-zero'".to_string(), |p| p.sql.clone());
            let test = if test.of.kind == Kind::Truth { test.sql.clone() } else { format!("{} != 0", test.at(IN)) };
            Piece::new(format!("case when {test} then error({why}) else 0 end"), UINT8)
        }
        ("defaultvalueoftypename", [of]) => {
            let of = Type::read(of.fixed.as_deref().unwrap_or_default());
            Piece::new(of.blank().map_err(|what| missing(&format!("the type {what}")))?, of)
        }
        ("clamp", [x, low, high]) => {
            let (parts, of) = unify(vec![x.clone(), low.clone(), high.clone()])?;
            let sql = format!("greatest(least({}, {}), {})", parts[0].sql, parts[2].sql, parts[1].sql);
            Piece::new(if x.of.null { format!("case when {} is not null then {sql} end", x.at(COMPARE)) } else { sql }, of)
        }
        ("accuratecastornull" | "accuratecastordefault", [x, to, rest @ ..]) => {
            let to = Type::read(to.fixed.as_deref().unwrap_or_default());
            let duck = to.duck().map_err(|what| missing(&format!("the type {what}")))?;
            let of = to.kind.clone().or_null(true);
            let found = match (&x.of.kind, &to.kind) {
                (Kind::Text, _) => convert(x.clone(), &of, How::OrNull)?,
                (Kind::Int { .. }, Kind::Int { .. } | Kind::Decimal(..)) | (Kind::Int { bits: ..=32, .. }, Kind::Float(64)) => {
                    Piece::new(format!("try_cast({} as {duck})", x.sql), of)
                }
                (Kind::Float(_), Kind::Int { .. }) => {
                    Piece::new(format!("case when {0} = trunc({1}) then try_cast({1} as {duck}) end", x.at(IN), x.sql), of)
                }
                // ClickHouse throws DECIMAL_OVERFLOW even for accurateCastOrNull.
                (Kind::Decimal(..), Kind::Int { .. }) => fun("trunc", &[x], x.of.clone()).cast(&duck, of),
                (Kind::Float(_) | Kind::Decimal(..), Kind::Decimal(..)) => convert(x.clone(), &of, How::Plain)?.or_null(true),
                (Kind::Date | Kind::Date32 | Kind::Time { .. }, Kind::Date | Kind::Date32 | Kind::Time { .. } | Kind::Text) => {
                    convert(x.clone(), &of, How::Plain)?.or_null(true)
                }
                (a, b) if a == b => x.clone().or_null(true),
                (Kind::Int { .. } | Kind::Decimal(..) | Kind::Uuid | Kind::Enum(_), Kind::Text) => words(x)?.or_null(true),
                _ => return Err(missing(&format!("`{name}` from {} to {}", x.of.name(), to.name()))),
            };
            return Ok(Some(match (name.ends_with("null"), rest) {
                (true, _) => found,
                (_, [other]) => {
                    Piece::new(format!("coalesce({}, {})", found.sql, convert(other.clone(), &to, How::Cast)?.sql), to)
                }
                _ => Piece { of: to, ..found }.filled()?,
            }));
        }
        ("transform", [x, from, to, rest @ ..]) if from.inside.is_empty() || to.inside.is_empty() => {
            let (from_of, to_of) = (element(from)?, element(to)?);
            if from_of.null || x.of.kind == Kind::Truth {
                return Err(missing("`transform` with NULL among the values"));
            }
            let other = rest.first().unwrap_or(x);
            let (found, of) = unify(vec![
                Piece::new(format!("{}[list_position({}, {})]", to.at(ATOM), from.sql, x.sql), to_of),
                other.clone(),
            ])?;
            let sql = format!("case when list_contains({}, {}) then {} else {} end", from.sql, x.sql, found[0].sql, found[1].sql);
            return Ok(Some(Piece::new(sql, of)));
        }
        ("transform", [x, from, to, rest @ ..]) if !from.inside.is_empty() && from.inside.len() == to.inside.len() => {
            let other = rest.first().unwrap_or(x);
            let mut values = to.inside.clone();
            values.push(other.clone());
            let (values, of) = unify(values)?;
            let whens =
                from.inside.iter().zip(&values).map(|(a, b)| format!(" when {} then {}", a.sql, b.sql)).collect::<String>();
            return Ok(Some(Piece::new(format!("case {}{whens} else {} end", x.at(OTHER), values[values.len() - 1].sql), of)));
        }
        // ---------------------------------------------------------------- numbers
        ("abs", [x]) => {
            let x = number(x.clone());
            let of = if let Kind::Int { bits, .. } = x.of.kind { int(bits, false) } else { x.of.kind.clone() };
            fun("abs", &[&x], of).room(x.of.room)
        }
        ("round" | "roundbankers", [x]) | ("round" | "roundbankers", [x, _]) => {
            let x = number(x.clone());
            let Some(to) = a.get(1).map_or(Some(0), |n| n.fixed.as_ref()?.parse::<i32>().ok()) else {
                return Err(missing(&format!("`{name}` with a number of digits that is computed")));
            };
            if to.unsigned_abs() > 38 {
                return Err(missing("rounding beyond 38 digits"));
            }
            let ten = format!("1{}", "0".repeat(to.unsigned_abs() as usize));
            match x.of.kind {
                Kind::Int { .. } if to >= 0 => x,
                // ClickHouse rounds the number that is ten or a hundred times as large, and 2.675 becomes 2.68
                Kind::Float(_) if to == 0 => Piece::new(format!("round_even({}, 0)", x.sql), x.of),
                Kind::Float(_) => {
                    let (times, back) = if to < 0 { ("/", "*") } else { ("*", "/") };
                    Piece::bound(format!("round_even({} {times} {ten}, 0) {back} {ten}", x.at(TIMES)), x.of, TIMES)
                }
                _ if name == "roundbankers" => Piece::new(format!("round_even({}, {to})", x.sql), x.of),
                _ => Piece::new(if to == 0 { format!("round({})", x.sql) } else { format!("round({}, {to})", x.sql) }, x.of),
            }
        }
        ("floor" | "ceil" | "ceiling" | "trunc" | "truncate", [x]) => {
            let duck = if name.starts_with('c') {
                "ceil"
            } else if name.starts_with('t') {
                "trunc"
            } else {
                "floor"
            };
            let x = number(x.clone());
            if x.of.whole() { x } else { fun(duck, &[&x], x.of.clone()) }
        }
        ("floor" | "ceil" | "ceiling" | "trunc" | "truncate", [x, n]) => {
            let duck = if name.starts_with('c') {
                "ceil"
            } else if name.starts_with('t') {
                "trunc"
            } else {
                "floor"
            };
            let Some(n) = n.fixed.as_ref().and_then(|n| n.parse::<i32>().ok()) else {
                return Err(missing(&format!("`{name}` with a number of digits that is computed")));
            };
            if n.unsigned_abs() > 38 {
                return Err(missing("rounding beyond 38 digits"));
            }
            let ten = format!("1{}", "0".repeat(n.unsigned_abs() as usize));
            let (times, back) = if n < 0 { ("/", "*") } else { ("*", "/") };
            Piece::bound(format!("{duck}({} {times} {ten}) {back} {ten}", number(x.clone()).at(TIMES)), x.of.clone(), TIMES)
        }
        ("sqrt", [_]) => float("sqrt").nan(true),
        ("log" | "ln", [_]) => float("ln").nan(true),
        ("pow" | "power", [_, _]) => float("pow"),
        (
            "exp" | "log2" | "log10" | "cbrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "radians" | "degrees"
            | "lgamma",
            [_],
        ) => float(name),
        ("tgamma", [_]) => float("gamma"),
        ("exp2", [x]) => Piece::new(format!("pow(2, {})", x.sql), DOUBLE),
        ("exp10", [x]) => Piece::new(format!("pow(10, {})", x.sql), DOUBLE),
        ("atan2", [_, _]) => float("atan2"),
        ("pi", []) => Piece::new("pi()", DOUBLE),
        ("sign", [x]) => fun("sign", &[&number(x.clone())], int(8, true)),
        ("gcd" | "lcm", [x, y]) => fun(name, &[x, y], UINT64),
        ("isnan", [x]) => {
            if matches!(x.of.kind, Kind::Float(_)) {
                fun("isnan", &[x], Kind::Truth)
            } else {
                Piece::new("false", Kind::Truth)
            }
        }
        ("isinfinite", [x]) => {
            if matches!(x.of.kind, Kind::Float(_)) {
                fun("isinf", &[x], Kind::Truth)
            } else {
                Piece::new("false", Kind::Truth)
            }
        }
        ("isfinite", [x]) => {
            if matches!(x.of.kind, Kind::Float(_)) {
                fun("isfinite", &[x], Kind::Truth)
            } else {
                Piece::new("true", Kind::Truth)
            }
        }
        ("ifnotfinite", [x, y]) => Piece::new(format!("case when isfinite({0}) then {0} else {1} end", x.sql, y.sql), DOUBLE),
        ("bitand" | "bitor", [x, y]) => {
            let (parts, of) = unify(vec![number(x.clone()), number(y.clone())])?;
            Piece::bound(
                format!("{} {} {}", parts[0].at(PLUS), if name == "bitand" { "&" } else { "|" }, parts[1].at(PLUS)),
                of,
                OTHER,
            )
        }
        ("bitxor", [x, y]) => fun("xor", &[x, y], unify(vec![x.clone(), y.clone()])?.1),
        ("bitshiftright", [x, y]) => Piece::bound(format!("{} >> {}", x.at(PLUS), y.at(PLUS)), x.of.clone(), OTHER),
        ("bitshiftleft", [x, y]) if matches!(x.of.kind, Kind::Int { bits: ..=64, .. }) => {
            // what goes over the end is lost
            let of = Kind::Int { bits: 128, signed: true }.or_null(null);
            let wide = Piece::bound(format!("{}::HUGEINT << {}", x.at(CAST), y.at(PLUS)), of, OTHER).room(128);
            convert(wide, &x.of.kind.clone().into(), How::Plain)?
        }
        ("bittest", [x, y]) => Piece::bound(format!("({} >> {}) & 1", x.at(PLUS), y.at(PLUS)), UINT8, OTHER),
        ("bitcount", [x]) => fun("bit_count", &[x], UINT8),
        // ---------------------------------------------------------------- texts
        ("lower" | "lcase" | "lowerutf8", [x]) => match x.sql.strip_prefix("upper(") {
            // `lower(hex(MD5(x)))`
            Some(sum) if ["md5(", "sha1(", "sha256("].iter().any(|s| sum.starts_with(s)) => {
                Piece::new(sum.strip_suffix(')').unwrap_or(sum), Kind::Text)
            }
            _ => fun("lower", &[&words(x)?], Kind::Text),
        },
        ("upper" | "ucase" | "upperutf8", [x]) => fun("upper", &[&words(x)?], Kind::Text),
        ("length" | "octet_length" | "cardinality" | "size", [x]) => match x.of.kind {
            Kind::Array(_) => count(format!("len({})", x.sql)),
            Kind::Map(..) => count(format!("cardinality({})", x.sql)),
            _ => count(format!("strlen({})", x.sql)),
        },
        ("lengthutf8" | "char_length" | "character_length", [x]) => count(format!("length({})", x.sql)),
        ("empty" | "notempty", [x]) => {
            let (sign, more) = if name == "empty" { ("=", "=") } else { ("!=", ">") };
            match x.of.kind {
                Kind::Array(_) => Piece::bound(format!("len({}) {more} 0", x.sql), Kind::Truth, COMPARE),
                Kind::Map(..) => Piece::bound(format!("cardinality({}) {more} 0", x.sql), Kind::Truth, COMPARE),
                Kind::Uuid => {
                    Piece::bound(format!("{} {sign} '00000000-0000-0000-0000-000000000000'", x.at(IN)), Kind::Truth, COMPARE)
                }
                _ => Piece::bound(format!("{} {sign} ''", x.at(IN)), Kind::Truth, COMPARE),
            }
        }
        ("substring" | "substr" | "mid" | "substringutf8" | "substrutf8", [x, from, rest @ ..]) => {
            let whole = fun("substring", &[&[&words(x)?, from], rest.iter().collect::<Vec<_>>().as_slice()].concat(), Kind::Text);
            match from.fixed.as_deref() {
                Some("0") => Piece::new("''", Kind::Text),
                Some(_) => whole,
                None => Piece::new(format!("case when {} = 0 then '' else {} end", from.at(IN), whole.sql), Kind::Text),
            }
        }
        ("left" | "right" | "leftutf8" | "rightutf8", [x, n]) => fun(name.trim_end_matches("utf8"), &[x, n], Kind::Text),
        ("trim" | "trimboth", [x]) => fun("trim", &[x], Kind::Text),
        ("trimleft" | "ltrim", [x]) => fun("ltrim", &[x], Kind::Text),
        ("trimright" | "rtrim", [x]) => fun("rtrim", &[x], Kind::Text),
        ("trim" | "trimboth", [x, chars]) => fun("trim", &[x, chars], Kind::Text),
        ("trimleft" | "ltrim", [x, chars]) => fun("ltrim", &[x, chars], Kind::Text),
        ("trimright" | "rtrim", [x, chars]) => fun("rtrim", &[x, chars], Kind::Text),
        ("repeat", [x, n]) => fun("repeat", &[x, n], Kind::Text),
        ("reverse" | "reverseutf8", [x]) if x.of.kind == Kind::Text => fun("reverse", &[x], Kind::Text),
        ("replaceall" | "replace", [x, _, _]) => fun("replace", &[&words(x)?, &a[1], &a[2]], Kind::Text),
        ("replaceone", [x, from, to]) => {
            let Some(from) = &from.fixed else { return Err(missing("`replaceOne` with a text that is computed")) };
            let special = |c: char| "\\.+*?()|[]{}^$".contains(c);
            let from: String = from.chars().flat_map(|c| if special(c) { vec!['\\', c] } else { vec![c] }).collect();
            fun("regexp_replace", &[x, &literal(&from), to], Kind::Text)
        }
        ("replaceregexpall" | "regexp_replace", [x, like, to]) => {
            fun("regexp_replace", &[x, like, to, &literal("g")], Kind::Text)
        }
        ("replaceregexpone", [x, like, to]) => fun("regexp_replace", &[x, like, to], Kind::Text),
        ("match", [x, like]) => {
            // a point is any letter, also the end of a line
            let dots = like.fixed.as_ref().is_none_or(|l| l.replace("\\.", "").contains('.'));
            let sql = if dots {
                format!("regexp_matches({}, {}, 's')", words(x)?.sql, like.sql)
            } else {
                format!("regexp_matches({}, {})", words(x)?.sql, like.sql)
            };
            Piece::new(sql, Kind::Truth)
        }
        ("extract" | "extractall", [x, like])
            if like.of.kind == Kind::Text && x.fixed.as_ref().is_none_or(|x| unit(x).is_none()) =>
        {
            let Some(pattern) = &like.fixed else { return Err(missing("a pattern that is computed")) };
            // the first group, if there is one
            let group = pattern.replace("\\(", "").replace("(?", "").contains('(');
            let duck = if name == "extract" { "regexp_extract" } else { "regexp_extract_all" };
            let of = if name == "extract" { Kind::Text } else { list(&Kind::Text.into()) };
            Piece::new(format!("{duck}({}, {}{})", x.sql, like.sql, if group { ", 1" } else { "" }), of)
        }
        ("extractallgroups" | "extractallgroupsvertical" | "extractallgroupshorizontal", [x, like]) if like.fixed.is_some() => {
            let all = |i: usize| format!("regexp_extract_all({}, {}, {i})", x.sql, like.sql);
            let groups = groups(like.fixed.as_ref().unwrap());
            let sql = match groups {
                0 => return Err(missing(&format!("`{name}` without a group"))),
                _ if name.ends_with("horizontal") => format!("[{}]", (1..=groups).map(all).collect::<Vec<_>>().join(", ")),
                1 => format!("list_transform({}, lambda _sin_e: [_sin_e])", all(1)),
                _ => {
                    let parts = (1..=groups).map(|i| format!("{}[_sin_i]", all(i))).collect::<Vec<_>>().join(", ");
                    format!("list_transform(range(1, len({}) + 1), lambda _sin_i: [{parts}])", all(0))
                }
            };
            Piece::new(sql, list(&Kind::Array(Box::new(Kind::Text.into())).into()))
        }
        ("extractgroups", [x, like]) if like.fixed.is_some() => {
            let groups = groups(like.fixed.as_ref().unwrap());
            let part = |i: usize| format!("regexp_extract({}, {}, {i})", x.sql, like.sql);
            let all = (1..=groups).map(part).collect::<Vec<_>>().join(", ");
            Piece::new(
                format!("case when regexp_matches({}, {}) then [{all}] else [] end", x.sql, like.sql),
                list(&Kind::Text.into()),
            )
        }
        ("position" | "strpos" | "positionutf8", [x, y]) => count(format!("instr({}, {})", x.sql, y.sql)),
        ("locate", [y, x]) => count(format!("instr({}, {})", x.sql, y.sql)),
        ("positioncaseinsensitive" | "positioncaseinsensitiveutf8", [x, y]) => {
            count(format!("instr(lower({}), lower({}))", x.sql, y.sql))
        }
        ("startswith" | "endswith", [x, y]) => {
            fun(if name == "startswith" { "starts_with" } else { "ends_with" }, &[x, y], Kind::Truth)
        }
        ("splitbychar" | "splitbystring", [sep, x]) if sep.fixed.as_deref() != Some("") => {
            fun("string_split", &[x, sep], list(&Kind::Text.into()))
        }
        ("splitbychar" | "splitbystring", [sep, x, most])
            if sep.fixed.as_deref() != Some("") && most.fixed.as_ref().is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 0)) =>
        {
            Piece::new(format!("string_split({}, {})[1:{}]", x.sql, sep.sql, most.sql), list(&Kind::Text.into()))
        }
        ("splitbyregexp", [sep, x]) => fun("string_split_regex", &[x, sep], list(&Kind::Text.into())),
        ("initcap" | "initcaputf8", [x]) => {
            let word = if name == "initcap" { "[A-Za-z0-9]+|[^A-Za-z0-9]+" } else { "[\\p{L}\\p{N}]+|[^\\p{L}\\p{N}]+" };
            let one = "upper(_sin_e[1]) || lower(_sin_e[2:])";
            Piece::new(
                format!("array_to_string(list_transform(regexp_extract_all({}, '{word}'), lambda _sin_e: {one}), '')", x.sql),
                Kind::Text,
            )
        }
        ("arraystringconcat", [x, rest @ ..]) => {
            let of = element(x)?;
            let parts = match of.kind {
                Kind::Text => x.sql.clone(),
                _ => format!("list_transform({}, lambda _sin_e: {})", x.sql, words(&Piece::new("_sin_e", of))?.sql),
            };
            let sql = format!("array_to_string({parts}, {})", rest.first().map_or("''", |p| p.sql.as_str()));
            // of nothing but NULLs DuckDB makes NULL
            Piece::new(if element(x)?.null { format!("coalesce({sql}, '')") } else { sql }, Kind::Text)
        }
        ("leftpad" | "lpad" | "rightpad" | "rpad" | "leftpadutf8" | "rightpadutf8", [x, n, rest @ ..]) => {
            let blank = literal(" ");
            fun(if name.starts_with('l') { "lpad" } else { "rpad" }, &[&words(x)?, n, rest.first().unwrap_or(&blank)], Kind::Text)
        }
        ("format", [_, ..]) => fun("format", &texts()?.iter().collect::<Vec<_>>(), Kind::Text),
        ("base64encode", [x]) => Piece::new(format!("to_base64(encode({}))", x.sql), Kind::Text),
        ("base64decode", [x]) => Piece::new(format!("decode(from_base64({}))", x.sql), Kind::Text),
        ("hex", [x]) if x.of.kind == Kind::Text => fun("hex", &[x], Kind::Text),
        ("printf", [_, ..]) => fun("printf", &a.iter().collect::<Vec<_>>(), Kind::Text),
        ("ascii", [x]) => fun("ascii", &[x], int(32, true)),
        ("domain", [x]) => Piece::new(
            format!("regexp_extract({}, '^(?:[a-zA-Z][a-zA-Z0-9+.-]*:)?//(?:[^/@?#]*@)?([^/:?#]*)', 1)", x.sql),
            Kind::Text,
        ),
        ("domainwithoutwww", [x]) => Piece::new(
            format!("regexp_extract({}, '^(?:[a-zA-Z][a-zA-Z0-9+.-]*:)?//(?:[^/@?#]*@)?(?:www\\.)?([^/:?#]*)', 1)", x.sql),
            Kind::Text,
        ),
        ("path", [x]) => {
            Piece::new(format!("regexp_extract({}, '^(?:[a-zA-Z][a-zA-Z0-9+.-]*:)?//[^/?#]*(/[^?#]*)', 1)", x.sql), Kind::Text)
        }
        ("protocol", [x]) => Piece::new(format!("regexp_extract({}, '^([a-zA-Z][a-zA-Z0-9+.-]*)://', 1)", x.sql), Kind::Text),
        ("extracturlparameter", [x, key]) if key.fixed.is_some() => {
            let key = key.fixed.as_ref().unwrap();
            Piece::new(format!("regexp_extract({}, {}, 1)", x.sql, text(&format!("[?&]{key}=([^&#]*)"))), Kind::Text)
        }
        // ---------------------------------------------------------------- times
        ("now", rest) => zoned(&Piece::new("localtimestamp", DATETIME), rest.first())?,
        ("now64", rest) => {
            let digits = rest.first().and_then(|d| d.fixed.as_ref()?.parse::<u8>().ok()).unwrap_or(3);
            zoned(&Piece::new("localtimestamp", Kind::Time { digits: Some(digits), zone: None }), rest.get(1))?
        }
        ("today" | "current_date" | "curdate", []) => Piece::new("today()", Kind::Date),
        ("yesterday", []) => Piece::bound("today() - 1", Kind::Date, PLUS),
        ("totimezone", [x, zone]) => zoned(x, Some(zone))?,
        (
            "tostartofsecond"
            | "tostartofminute"
            | "tostartofhour"
            | "tostartofday"
            | "tostartofmonth"
            | "tostartofquarter"
            | "tostartofyear"
            | "tostartofmillisecond",
            [x, rest @ ..],
        ) => start(&zoned(x, rest.first())?, name.trim_start_matches("tostartof"))?,
        ("tomonday", [x, rest @ ..]) => start(&zoned(x, rest.first())?, "week")?,
        ("tostartofisoyear", [x]) => return Err(missing(&format!("`toStartOfISOYear` of {}", x.of.name()))),
        ("tostartofweek", [x, rest @ ..]) => {
            let monday =
                rest.first().is_some_and(|m| m.fixed.as_ref().and_then(|m| m.parse::<u8>().ok()).is_some_and(|m| m % 2 == 1));
            let x = zoned(x, rest.get(1))?;
            if monday {
                start(&x, "week")?
            } else {
                // a week starts on Sunday
                let day = convert(x, &Kind::Date.into(), How::Plain)?;
                week(format!("date_trunc('week', {} + 1)::DATE - 1", day.at(PLUS)))
            }
        }
        ("tolastdayofmonth" | "last_day", [x]) => {
            fun("last_day", &[&convert(x.clone(), &Kind::Date.into(), How::Plain)?], Kind::Date)
        }
        ("tostartoffiveminutes" | "tostartoffiveminute" | "tostartoftenminutes" | "tostartoffifteenminutes", [x, rest @ ..]) => {
            let n = if name.contains("fiveminute") {
                "5"
            } else if name.contains("ten") {
                "10"
            } else {
                "15"
            };
            bucket(&zoned(x, rest.first())?, &interval(super::calls::figure(n), "minute")?)?
        }
        ("timeslot", [x]) => bucket(x, &interval(super::calls::figure("30"), "minute")?)?,
        ("tostartofinterval", [x, by, rest @ ..]) => bucket(&zoned(x, rest.first())?, by)?,
        ("date_trunc" | "datetrunc", [by, x, rest @ ..]) => {
            let Some(unit) = by.fixed.as_deref().and_then(unit) else { return Err(missing("a unit that is computed")) };
            let done = start(&zoned(x, rest.first())?, unit)?;
            match (&x.of.kind, &done.of.kind) {
                (Kind::Time { digits: Some(_), .. }, Kind::Time { zone, .. }) => {
                    let of = Kind::Time { digits: Some(0), zone: zone.clone() };
                    Piece { of: of.into(), ..done }
                }
                _ => done,
            }
        }
        ("toyyyymm" | "toyyyymmdd" | "toyyyymmddhhmmss", [x, rest @ ..]) => {
            let x = zoned(x, rest.first())?;
            let (by, of) = match name {
                "toyyyymm" => ("%Y%m", int(32, false)),
                "toyyyymmdd" => ("%Y%m%d", int(32, false)),
                _ => ("%Y%m%d%H%M%S", UINT64),
            };
            let of_time = if matches!(x.of.kind, Kind::Date | Kind::Date32) { x.sql.clone() } else { local(&x) };
            Piece::bound(format!("strftime({of_time}, '{by}')::BIGINT"), of, CAST).room(64)
        }
        ("toweek" | "week", [x, rest @ ..]) => {
            let day = convert(x.clone(), &Kind::Date.into(), How::Plain)?;
            match rest.first().map_or(Some("0"), |m| m.fixed.as_deref()) {
                Some("3") => fun("week", &[&day], int(8, false)).room(64),
                Some("0") => Piece::bound(format!("strftime({}, '%U')::INTEGER", day.sql), int(8, false), CAST),
                _ => return Err(missing("this mode of `toWeek`")),
            }
        }
        ("todayofweek", [x, mode]) if mode.fixed.is_some() => {
            let day = convert(x.clone(), &Kind::Date.into(), How::Plain)?.sql;
            let sql = match mode.fixed.as_deref().unwrap() {
                "0" => format!("isodow({day})"),
                "1" => format!("isodow({day}) - 1"),
                "2" => format!("dayofweek({day})"),
                _ => format!("dayofweek({day}) + 1"),
            };
            let bind = if sql.ends_with(')') { ATOM } else { PLUS };
            Piece::bound(sql, int(8, false), bind).room(64)
        }
        ("tounixtimestamp", [x, rest @ ..]) => {
            let to = Kind::Time { digits: None, zone: rest.first().and_then(|z| z.fixed.clone()) };
            let time = if matches!(x.of.kind, Kind::Text | Kind::Date | Kind::Date32) {
                convert(x.clone(), &to.into(), How::Plain)?
            } else {
                x.clone()
            };
            Piece::bound(format!("epoch_ms({}) // 1000", time.sql), int(32, false), TIMES).room(64)
        }
        ("tounixtimestamp64second", [x]) => Piece::bound(format!("epoch_ms({}) // 1000", x.sql), INT64, TIMES).room(64),
        ("tounixtimestamp64milli", [x]) => fun("epoch_ms", &[x], INT64).room(64),
        ("tounixtimestamp64micro", [x]) => fun("epoch_us", &[x], INT64).room(64),
        ("tounixtimestamp64nano", [x]) => fun("epoch_ns", &[x], INT64).room(64),
        ("fromunixtimestamp", [x]) => Piece::new(format!("epoch_ms({}::BIGINT * 1000)", x.at(CAST)), DATETIME),
        ("fromunixtimestamp64second" | "fromunixtimestamp64milli" | "fromunixtimestamp64micro", [x, rest @ ..]) => {
            let (sql, digits) = match name.trim_start_matches("fromunixtimestamp64") {
                "second" => (format!("epoch_ms({}::BIGINT * 1000)", x.at(CAST)), 0),
                "milli" => (format!("epoch_ms({}::BIGINT)", x.at(CAST)), 3),
                _ => (format!("make_timestamp({}::BIGINT)", x.at(CAST)), 6),
            };
            zoned(&Piece::new(sql, Kind::Time { digits: Some(digits), zone: None }), rest.first())?
        }
        ("datediff" | "date_diff" | "timestampdiff" | "timestamp_diff", [by, from, to, rest @ ..]) => {
            let Some(unit) = by.fixed.as_deref().and_then(unit) else { return Err(missing("a unit that is computed")) };
            let time = |p: &Piece| -> Res<Piece> {
                let p = if p.of.kind == Kind::Text {
                    convert(p.clone(), &Kind::Time { digits: Some(3), zone: None }.into(), How::Plain)?
                } else {
                    p.clone()
                };
                let p = zoned(&p, rest.first())?;
                Ok(if matches!(p.of.kind, Kind::Date | Kind::Date32) { p } else { Piece::new(local(&p), p.of.clone()) })
            };
            let (from, to) = (time(from)?, time(to)?);
            let sql = if unit == "week" {
                // weeks that begin on Monday, counted by their beginnings
                format!("(date_trunc('week', {})::DATE - date_trunc('week', {})::DATE) // 7", to.sql, from.sql)
            } else {
                format!("date_diff('{unit}', {}, {})", from.sql, to.sql)
            };
            Piece::bound(sql, INT64, if unit == "week" { TIMES } else { ATOM }).room(64)
        }
        ("age", [by, from, to]) => {
            let Some(unit) = by.fixed.as_deref().and_then(unit) else { return Err(missing("a unit that is computed")) };
            Piece::new(format!("date_sub('{unit}', {}, {})", from.sql, to.sql), INT64).room(64)
        }
        (
            "dateadd" | "date_add" | "timestampadd" | "timestamp_add" | "datesub" | "date_sub" | "timestampsub" | "timestamp_sub",
            [by, n, x],
        ) => {
            let Some(unit) = by.fixed.as_deref().and_then(unit) else { return Err(missing("a unit that is computed")) };
            shift(x, n, unit, name.contains("sub"))?
        }
        (
            "dateadd" | "date_add" | "timestampadd" | "timestamp_add" | "datesub" | "date_sub" | "timestampsub" | "timestamp_sub",
            [x, by],
        ) => arithmetic(if name.contains("sub") { "minus" } else { "plus" }, x, by)?,
        ("extract" | "date_part", [by, x]) if by.fixed.as_deref().and_then(unit).is_some() => {
            let unit = by.fixed.as_deref().and_then(unit).unwrap();
            let name = if unit == "day" { "todayofmonth".to_string() } else { format!("to{unit}") };
            return part(&name, x, None);
        }
        ("monthname", [x]) => fun("monthname", &[x], Kind::Text),
        ("datename", [by, x]) if by.fixed.as_deref() == Some("month") => fun("monthname", &[x], Kind::Text),
        ("datename", [by, x]) if by.fixed.as_deref() == Some("weekday") => fun("dayname", &[x], Kind::Text),
        ("makedate" | "makedate32", [year, month, day]) => {
            // Day 30 in February spills into March. Day 32 or month 13 goes to the first representable date.
            let (kind, first) = if name == "makedate" { (Kind::Date, "1970-01-01") } else { (Kind::Date32, "1900-01-01") };
            let start = format!("try(make_date({}, {}, 1))", year.sql, month.sql);
            let sql = format!("case when {0} between 1 and 31 then {start} + {1}::INTEGER - 1 end", day.at(IN), day.at(CAST));
            let sql = format!("greatest({sql}, date '{first}')");
            let sql = if null {
                let present = a.iter().map(|p| format!("{} is not null", p.at(COMPARE))).collect::<Vec<_>>().join(" and ");
                format!("case when {present} then {sql} end")
            } else {
                sql
            };
            Piece::new(sql, kind)
        }
        ("makedatetime", [_, _, _, _, _, _]) => fun("make_timestamp", &a.iter().collect::<Vec<_>>(), DATETIME),
        ("formatdatetime" | "date_format", [x, by, rest @ ..]) => {
            let Some(by) = &by.fixed else { return Err(missing("a format that is computed")) };
            let x = zoned(x, rest.first())?;
            let of = if matches!(x.of.kind, Kind::Date | Kind::Date32) { x.sql.clone() } else { local(&x) };
            Piece::new(format!("strftime({of}, {})", text(&format(by)?)), Kind::Text)
        }
        (
            "parsedatetimebesteffort"
            | "parsedatetime64besteffort"
            | "parsedatetime32besteffort"
            | "parsedatetimebesteffortornull"
            | "parsedatetime64besteffortornull"
            | "parsedatetimebesteffortorzero"
            | "parsedatetime64besteffortorzero",
            [x, rest @ ..],
        ) => {
            let how = if name.ends_with("ornull") {
                How::OrNull
            } else if name.ends_with("orzero") {
                How::OrZero
            } else {
                How::Plain
            };
            let fine = name.contains("64");
            let digits = fine.then(|| rest.first().and_then(|d| d.fixed.as_ref()?.parse().ok()).unwrap_or(3));
            let zone = rest.get(usize::from(fine)).and_then(|z| z.fixed.clone());
            return convert(words(x)?, &Kind::Time { digits, zone }.into(), how).map(Some);
        }
        (name, [x, n])
            if ["adddays", "subtractdays"].contains(&name) || name.starts_with("add") || name.starts_with("subtract") =>
        {
            let (word, back) = name.strip_prefix("add").map_or((name.trim_start_matches("subtract"), true), |w| (w, false));
            let Some(unit) = unit(word) else { return Ok(None) };
            shift(x, n, unit, back)?
        }
        (name, [n]) if name.starts_with("tointerval") => return interval(n.clone(), &name[10..]).map(Some),
        // ---------------------------------------------------------------- arrays
        ("arraysum", [x]) => {
            let of = match element(x)?.kind {
                Kind::Float(_) => DOUBLE,
                Kind::Decimal(_, s) => Kind::Decimal(38, s),
                Kind::Int { signed, .. } => int(64, signed),
                _ => UINT64,
            };
            let numbers = if matches!(element(x)?.kind, Kind::Truth | Kind::Bool) {
                format!("list_transform({}, lambda _sin_e: _sin_e::INTEGER)", x.sql)
            } else {
                x.sql.clone()
            };
            Piece::new(format!("coalesce(list_sum({numbers}), 0)"), of).room(128)
        }
        ("arrayavg", [x]) => Piece::new(format!("coalesce(list_avg({}), 0e0)", x.sql), DOUBLE),
        ("arraymin" | "arraymax", [x]) => {
            let found = Piece::new(format!("list_{}({})", &name[5..], x.sql), element(x)?);
            if found.of.null { found } else { found.filled()? }
        }
        ("arraysort" | "arrayreversesort", [x]) => {
            fun(if name == "arraysort" { "list_sort" } else { "list_reverse_sort" }, &[x], x.of.clone())
        }
        ("arrayreverse" | "reverse", [x]) => fun("list_reverse", &[x], x.of.clone()),
        ("arraydistinct", [x]) => fun("list_distinct", &[x], list(&Type { null: false, ..element(x)? })),
        ("arrayuniq", [x]) => Piece::new(format!("len(list_distinct({}))", x.sql), int(32, false)).room(64),
        ("arrayconcat", all) if !all.is_empty() => {
            let (parts, of) = unify(all.to_vec())?;
            parts.into_iter().reduce(|a, b| fun("list_concat", &[&a, &b], of.clone())).unwrap()
        }
        ("arraypushback" | "arraypushfront", [x, y]) => {
            let of = element(x)?.both(&y.of).ok_or_else(|| mixed(&x.of, &y.of))?;
            let y = if y.of.kind == Kind::Truth { number(y.clone()) } else { y.clone() };
            if name == "arraypushback" {
                fun("list_append", &[x, &y], list(&of))
            } else {
                fun("list_prepend", &[&y, x], list(&of))
            }
        }
        ("arraypopback", [x]) => Piece::new(format!("{0}[1:len({1}) - 1]", x.at(ATOM), x.sql), x.of.clone()),
        ("arraypopfront", [x]) => Piece::new(format!("{}[2:]", x.at(ATOM)), x.of.clone()),
        ("arrayslice", [x, from]) => Piece::new(format!("{}[{}:]", x.at(ATOM), from.sql), x.of.clone()),
        ("arrayslice", [x, from, n]) => {
            match (from.fixed.as_ref().and_then(|f| f.parse::<i64>().ok()), n.fixed.as_ref().and_then(|n| n.parse::<i64>().ok()))
            {
                (Some(from), Some(n)) if from > 0 && n > 0 => {
                    Piece::new(format!("{}[{from}:{}]", x.at(ATOM), from + n - 1), x.of.clone())
                }
                (Some(from), None) if from > 0 => {
                    Piece::new(format!("{}[{from}:{} + {}]", x.at(ATOM), from - 1, n.at(TIMES)), x.of.clone())
                }
                _ => return Err(missing("this `arraySlice`")),
            }
        }
        ("has" | "arraycontains", [x, y]) => {
            element(x)?;
            return Ok(Some(match y.of.kind {
                Kind::Nothing => Piece::bound(
                    format!("len({0}) > len(list_filter({0}, lambda _sin_e: _sin_e is not null))", x.sql),
                    Kind::Truth,
                    COMPARE,
                ),
                _ => fun("list_contains", &[x, y], Kind::Truth),
            }));
        }
        ("hasany", [x, y]) => fun("list_has_any", &[x, y], Kind::Truth),
        ("hasall", [x, y]) => fun("list_has_all", &[x, y], Kind::Truth),
        ("indexof", [x, y]) => return Ok(Some(count(format!("coalesce(list_position({}, {}), 0)", x.sql, y.sql)))),
        ("arrayenumerate", [x]) => Piece::new(format!("range(1, len({}) + 1)", x.sql), list(&int(32, false).into())),
        ("range", [_] | [_, _] | [_, _, _]) => {
            // a number that went below zero is very large, and ClickHouse stops there
            let end = |p: &Piece| {
                let stop = "error('A call to function range would produce too many array elements')";
                format!("case when {0} > 500000000 then {stop} else {0} end::BIGINT", p.sql)
            };
            let turned = |p: &Piece| p.sql.ends_with("::UINTEGER") || p.sql.ends_with("::UBIGINT");
            let one = |p: &Piece| match () {
                _ if turned(p) && p.sql.contains(" & ") => end(p),
                _ if p.fixed.is_some() || p.of.room == 64 => p.sql.clone(),
                _ => format!("{}::BIGINT", p.at(CAST)),
            };
            let all: Vec<String> = a.iter().map(one).collect();
            Piece::new(format!("range({})", all.join(", ")), list(&unify(a.to_vec())?.1))
        }
        ("arrayflatten" | "flatten", [x]) => {
            let mut x = x.clone();
            while let Kind::Array(inner) = element(&x)?.kind {
                x = fun("flatten", &[&x], Kind::Array(inner));
            }
            x
        }
        ("arrayzip", all) if all.len() > 1 => {
            let parts = all.iter().map(|p| Ok((None, element(p)?))).collect::<Res<Vec<_>>>()?;
            let named = (1..=all.len()).map(|i| format!("'{i}': _sin_z[{i}]")).collect::<Vec<_>>().join(", ");
            let zip = fun("list_zip", &all.iter().collect::<Vec<_>>(), Kind::Nothing);
            let zip = format!("list_transform({}, lambda _sin_z: {{{named}}})", zip.sql);
            let uneven =
                all[1..].iter().map(|p| format!("len({}) != len({})", p.sql, all[0].sql)).collect::<Vec<_>>().join(" or ");
            let stop = "error('The argument arrays must all have the same size')";
            Piece::new(format!("case when {uneven} then {stop} else {zip} end"), list(&Kind::Tuple(parts).into()))
        }
        ("arraycumsum", [x]) => {
            let of = if let Kind::Float(_) = element(x)?.kind { DOUBLE.into() } else { INT64.room(128) };
            Piece::new(format!("list_transform({0}, lambda _sin_e, _sin_i: list_sum({0}[1:_sin_i]))", x.sql), list(&of))
        }
        ("arraydifference", [x]) => Piece::new(
            format!(
                "list_transform({0}, lambda _sin_e, _sin_i: case when _sin_i = 1 then 0 else _sin_e::BIGINT - {0}[_sin_i - 1] end)",
                x.sql
            ),
            list(&INT64.into()),
        ),
        ("arrayintersect", [x, y]) => {
            let (left, right) = (element(x)?, element(y)?);
            let item = match (&left.kind, &right.kind) {
                (Kind::Int { .. }, Kind::Int { .. }) => {
                    let (bits, signed) = left.bits().min(right.bits());
                    Kind::Int { bits, signed }
                }
                (a, b) if a == b => a.clone(),
                _ => return Err(missing("arrayIntersect with different element types")),
            };
            if left.null && right.null {
                return Err(missing("arrayIntersect with two nullable element types"));
            }
            let result = Type::from(list(&item.into()));
            let duck = result.duck().map_err(|what| missing(&format!("the type {what}")))?;
            fun("list_intersect", &[x, y], result.clone()).cast(&duck, result)
        }
        ("arraywithconstant", [n, x]) => {
            Piece::new(format!("list_transform(range({}), lambda _sin_i: {})", n.sql, x.sql), list(&x.of))
        }
        (name, []) if name.starts_with("emptyarray") => {
            let of = Type::from(list(&Type::read(&name[10..])));
            Piece::new(of.blank().map_err(|what| missing(&format!("the type {what}")))?, of)
        }
        ("countequal", [x, y]) => count(format!("len(list_filter({}, lambda _sin_e: _sin_e = {}))", x.sql, y.at(IN))),
        ("arrayreduce", [f, rest @ ..]) if f.fixed.is_some() => {
            let f = f.fixed.as_deref().unwrap().to_ascii_lowercase();
            return match (f.as_str(), rest) {
                ("sum" | "min" | "max" | "avg", [_]) => plain(&format!("array{f}"), rest),
                ("uniq" | "uniqexact", [_]) => plain("arrayuniq", rest),
                ("count", [_]) => plain("length", rest),
                ("groupuniqarray", [_]) => plain("arraydistinct", rest),
                _ => Err(missing(&format!("`arrayReduce` with `{f}`"))),
            };
        }
        // ---------------------------------------------------------------- maps
        ("map", all) if all.len() % 2 == 0 => {
            let (keys, key) = unify(all.iter().step_by(2).cloned().collect())?;
            let (values, value) = unify(all.iter().skip(1).step_by(2).cloned().collect())?;
            let all = |list: &[Piece]| list.iter().map(|p| p.sql.as_str()).collect::<Vec<_>>().join(", ");
            Piece::new(format!("map([{}], [{}])", all(&keys), all(&values)), Kind::Map(Box::new(key), Box::new(value)))
        }
        ("mapfromarrays", [x, y]) => fun("map", &[x, y], Kind::Map(Box::new(element(x)?), Box::new(element(y)?))),
        ("mapkeys" | "mapvalues", [x]) => {
            let Kind::Map(key, value) = &x.of.kind else { return Err(missing(&format!("`{name}` with {}", x.of.name()))) };
            if name == "mapkeys" { fun("map_keys", &[x], list(key)) } else { fun("map_values", &[x], list(value)) }
        }
        ("mapcontains" | "mapcontainskey", [x, y]) => fun("map_contains", &[x, y], Kind::Truth),
        _ => return Ok(None),
    };
    // nearly every function gives NULL for NULL
    let of = Type { null: piece.of.null, ..piece.of.clone() }.or_null(null);
    Ok(Some(Piece { of, ..piece }))
}
