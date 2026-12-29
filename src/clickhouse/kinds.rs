//! ClickHouse's types, what stands for them in DuckDB, and what ClickHouse writes where a value is missing.
use super::parse::{Lexed, Shape};

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Nothing, // of a NULL that stands alone
    Truth,   // what a comparison gives: a number to ClickHouse, and a condition to DuckDB
    Bool,
    Int { bits: u16, signed: bool },
    Float(u16),
    Decimal(u8, u8),
    Text,
    Enum(Vec<String>), // its names in the order of their numbers
    Uuid,
    Date,
    Date32,
    Time { digits: Option<u8>, zone: Option<String> }, // DateTime has no digits
    Interval(String),
    Array(Box<Type>),
    Map(Box<Type>, Box<Type>),
    Tuple(Vec<(Option<String>, Type)>),
    Other(String), // one that sin does not know
}

/// Only a type that says `Nullable` has NULLs.
#[derive(Clone, Debug)]
pub struct Type {
    pub kind: Kind,
    pub null: bool,
    pub room: u16, // a whole number has at least so many bits in DuckDB, one of them for its sign
    pub nan: bool, // it can be `nan`: to ClickHouse that is not larger than any number, and to DuckDB it is larger than all
}

impl PartialEq for Type {
    fn eq(&self, other: &Type) -> bool {
        self.kind == other.kind && self.null == other.null
    }
}

pub const UINT8: Kind = Kind::Int { bits: 8, signed: false };
pub const UINT64: Kind = Kind::Int { bits: 64, signed: false };
pub const INT64: Kind = Kind::Int { bits: 64, signed: true };
pub const DOUBLE: Kind = Kind::Float(64);
pub const DATETIME: Kind = Kind::Time { digits: None, zone: None };

impl From<Kind> for Type {
    fn from(kind: Kind) -> Type {
        let room = if let Kind::Int { bits, signed: true } = kind { bits } else { 0 };
        Type { kind, null: false, room, nan: false }
    }
}

impl Kind {
    pub fn or_null(self, null: bool) -> Type {
        Type::from(self).or_null(null)
    }

    fn small(&self) -> bool {
        matches!(self, Kind::Bool | Kind::Truth | Kind::Int { bits: 8, signed: false })
    }

    /// A whole number that DuckDB computes with so many bits.
    pub fn room(self, bits: u16) -> Type {
        Type { room: bits, ..self.into() }
    }
}

impl Type {
    pub fn read(text: &str) -> Type {
        let lexed = Lexed::new(text);
        let mut at = 0;
        one(&lexed, &mut at).unwrap_or(Kind::Other(text.trim().to_string()).into())
    }

    pub fn or_null(mut self, null: bool) -> Type {
        self.null |= null && !matches!(self.kind, Kind::Array(_) | Kind::Map(..) | Kind::Tuple(_));
        self
    }

    /// The type in DuckDB, or the name of the one that has none.
    pub fn duck(&self) -> Result<String, String> {
        Ok(match &self.kind {
            Kind::Nothing => "INTEGER".into(),
            Kind::Truth => "UTINYINT".into(),
            Kind::Bool => "BOOLEAN".into(),
            Kind::Int { bits, signed } => {
                let name = match bits {
                    8 => "TINYINT",
                    16 => "SMALLINT",
                    32 => "INTEGER",
                    64 => "BIGINT",
                    _ => "HUGEINT",
                };
                format!("{}{name}", if *signed { "" } else { "U" })
            }
            Kind::Float(32) => "FLOAT".into(),
            Kind::Float(_) => "DOUBLE".into(),
            Kind::Decimal(all, after) => format!("DECIMAL({}, {after})", all.min(&38)),
            Kind::Text => "VARCHAR".into(),
            Kind::Enum(names) => format!("ENUM({})", names.iter().map(|n| crate::sql::text(n)).collect::<Vec<_>>().join(", ")),
            Kind::Uuid => "UUID".into(),
            Kind::Date | Kind::Date32 => "DATE".into(),
            Kind::Time { .. } => "TIMESTAMP".into(),
            Kind::Array(of) => format!("{}[]", of.duck()?),
            Kind::Map(key, value) => format!("MAP({}, {})", key.duck()?, value.duck()?),
            Kind::Tuple(parts) => {
                let part = |(i, (name, of)): (usize, &(Option<String>, Type))| {
                    let name = name.clone().unwrap_or(format!("{}", i + 1));
                    Ok(format!("{} {}", crate::sql::quote(&name), of.duck()?))
                };
                format!("STRUCT({})", parts.iter().enumerate().map(part).collect::<Result<Vec<_>, String>>()?.join(", "))
            }
            Kind::Interval(_) => return Err("an interval".into()),
            Kind::Other(name) => return Err(name.clone()),
        })
    }

    /// What ClickHouse writes where there is no value: for the row that a join did not find, and for the largest of no numbers.
    pub fn blank(&self) -> Result<String, String> {
        if self.null {
            return Ok("null".into());
        }
        Ok(match &self.kind {
            Kind::Nothing => "null".into(),
            Kind::Truth | Kind::Bool => "false".into(),
            Kind::Int { .. } | Kind::Decimal(..) => "0".into(),
            Kind::Float(_) => "0e0".into(),
            Kind::Text => "''".into(),
            Kind::Enum(names) => crate::sql::text(names.first().map_or("", String::as_str)),
            Kind::Uuid => "'00000000-0000-0000-0000-000000000000'::UUID".into(),
            Kind::Date | Kind::Date32 => "date '1970-01-01'".into(),
            Kind::Time { .. } => "timestamp '1970-01-01 00:00:00'".into(),
            Kind::Array(_) | Kind::Map(..) => match self.kind {
                Kind::Array(_) => format!("[]::{}", self.duck()?),
                _ => format!("MAP {{}}::{}", self.duck()?),
            },
            Kind::Tuple(parts) => {
                let parts = parts.iter().map(|(_, of)| of.blank()).collect::<Result<Vec<_>, String>>()?;
                format!("row({})::{}", parts.join(", "), self.duck()?)
            }
            Kind::Interval(_) | Kind::Other(_) => return Err(self.duck().unwrap_err()),
        })
    }

    pub fn number(&self) -> bool {
        matches!(self.kind, Kind::Int { .. } | Kind::Float(_) | Kind::Decimal(..) | Kind::Truth | Kind::Bool)
    }

    pub fn whole(&self) -> bool {
        matches!(self.kind, Kind::Int { .. } | Kind::Truth | Kind::Bool)
    }

    /// The bits of a whole number, and whether it can be negative.
    pub fn bits(&self) -> (u16, bool) {
        match self.kind {
            Kind::Int { bits, signed } => (bits, signed),
            _ => (8, false),
        }
    }

    /// The type that `if(…, a, b)` gives.
    pub fn both(&self, other: &Type) -> Option<Type> {
        let null = self.null || other.null;
        let kind = match (&self.kind, &other.kind) {
            (a, b) if a == b => a.clone(),
            (Kind::Nothing, b) => b.clone(),
            (a, Kind::Nothing) => a.clone(),
            // `Bool` is another name for a small number, and the first name wins
            (a, b) if [a, b].contains(&&Kind::Bool) && a.small() && b.small() => a.clone(),
            (Kind::Truth | Kind::Int { .. }, Kind::Truth | Kind::Int { .. }) => {
                let ((a, plus), (b, minus)) = (self.bits(), other.bits());
                let signed = plus || minus;
                // a number without a sign needs one bit more where the other one has a sign
                let need = |bits: u16, own: bool| if signed && !own { bits * 2 } else { bits };
                let bits = need(a, plus).max(need(b, minus));
                if bits > a.max(b).max(64) {
                    return None;
                }
                Kind::Int { bits, signed }
            }
            (Kind::Decimal(p, s), Kind::Decimal(q, t)) => Kind::Decimal(*p.max(q), *s.max(t)),
            (Kind::Decimal(p, s), Kind::Int { bits, .. }) | (Kind::Int { bits, .. }, Kind::Decimal(p, s)) => {
                Kind::Decimal(*p.max(if *bits > 32 { &38 } else { &18 }), *s)
            }
            (Kind::Decimal(p, s), Kind::Truth) | (Kind::Truth, Kind::Decimal(p, s)) => Kind::Decimal(*p.max(&18), *s),
            (Kind::Float(_), Kind::Float(_)) => DOUBLE,
            // a number of 64 bits has more digits than a float, so there is no type for both
            (Kind::Float(_), _) | (_, Kind::Float(_))
                if self.whole() && self.bits().0 < 64 || other.whole() && other.bits().0 < 64 =>
            {
                DOUBLE
            }
            (Kind::Bool, Kind::Int { .. }) | (Kind::Int { .. }, Kind::Bool) => {
                Type::from(UINT8).both(if self.kind == Kind::Bool { other } else { self })?.kind
            }
            (Kind::Text | Kind::Enum(_), Kind::Text | Kind::Enum(_)) => Kind::Text,
            (Kind::Time { digits, zone }, Kind::Time { digits: more, zone: same }) => {
                Kind::Time { digits: *digits.max(more), zone: zone.clone().or(same.clone()) }
            }
            (Kind::Date, Kind::Date32) | (Kind::Date32, Kind::Date) => Kind::Date32,
            (time @ Kind::Time { .. }, Kind::Date | Kind::Date32) | (Kind::Date | Kind::Date32, time @ Kind::Time { .. }) => {
                time.clone()
            }
            (Kind::Array(a), Kind::Array(b)) => Kind::Array(Box::new(a.both(b)?)),
            (Kind::Map(a, b), Kind::Map(c, d)) => Kind::Map(Box::new(a.both(c)?), Box::new(b.both(d)?)),
            (Kind::Tuple(a), Kind::Tuple(b)) if a.len() == b.len() => {
                let parts = a.iter().zip(b).map(|((name, a), (_, b))| Some((name.clone(), a.both(b)?)));
                Kind::Tuple(parts.collect::<Option<Vec<_>>>()?)
            }
            _ => return None,
        };
        let room = match (&self.kind, &other.kind) {
            (Kind::Nothing, _) => other.room,
            (_, Kind::Nothing) => self.room,
            _ if self.room.min(other.room) > 0 => self.room.max(other.room),
            _ => 0,
        };
        Some(Type { room, nan: self.nan || other.nan, ..kind.or_null(null) })
    }

    /// How ClickHouse writes the type.
    pub fn name(&self) -> String {
        let name = match &self.kind {
            Kind::Nothing => "Nothing".into(),
            Kind::Truth => "UInt8".into(),
            Kind::Bool => "Bool".into(),
            Kind::Int { bits, signed } => format!("{}Int{bits}", if *signed { "" } else { "U" }),
            Kind::Float(bits) => format!("Float{bits}"),
            Kind::Decimal(all, after) => format!("Decimal({all}, {after})"),
            Kind::Text => "String".into(),
            Kind::Enum(_) => "Enum".into(),
            Kind::Uuid => "UUID".into(),
            Kind::Date => "Date".into(),
            Kind::Date32 => "Date32".into(),
            Kind::Time { digits, zone } => {
                let zone = zone.as_ref().map(|z| format!("'{z}'"));
                let inside: Vec<String> = digits.map(|d| d.to_string()).into_iter().chain(zone).collect();
                let name = if digits.is_some() { "DateTime64" } else { "DateTime" };
                if inside.is_empty() { name.into() } else { format!("{name}({})", inside.join(", ")) }
            }
            Kind::Interval(unit) => format!("Interval {unit}"),
            Kind::Array(of) => format!("Array({})", of.name()),
            Kind::Map(key, value) => format!("Map({}, {})", key.name(), value.name()),
            Kind::Tuple(parts) => {
                let part =
                    |(name, of): &(Option<String>, Type)| name.as_ref().map_or(of.name(), |name| format!("{name} {}", of.name()));
                format!("Tuple({})", parts.iter().map(part).collect::<Vec<_>>().join(", "))
            }
            Kind::Other(name) => name.clone(),
        };
        if self.null { format!("Nullable({name})") } else { name }
    }

    /// Two types with the same values, as far as a check goes: a text is a text, however long it may be, and so is a number.
    pub fn like(&self, other: &Type) -> bool {
        self.null == other.null
            && match (&self.kind, &other.kind) {
                (a, b) if a == b => true,
                (Kind::Text | Kind::Enum(_), Kind::Text | Kind::Enum(_)) => true,
                (Kind::Int { .. } | Kind::Truth | Kind::Bool, Kind::Int { .. } | Kind::Truth | Kind::Bool) => true,
                (Kind::Float(_), Kind::Float(_)) | (Kind::Time { .. }, Kind::Time { .. }) => true,
                (Kind::Decimal(_, a), Kind::Decimal(_, b)) => a == b,
                (Kind::Array(a), Kind::Array(b)) => a.like(b) || a.kind == Kind::Nothing || b.kind == Kind::Nothing,
                (Kind::Map(a, b), Kind::Map(c, d)) => a.like(c) && b.like(d),
                (Kind::Tuple(a), Kind::Tuple(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.1.like(&b.1)),
                (Kind::Nothing, _) | (_, Kind::Nothing) => true,
                _ => false,
            }
    }
}

/// One type, from this token on.
pub fn one(lexed: &Lexed, at: &mut usize) -> Option<Type> {
    let token = lexed.tokens.get(*at)?;
    let name = token.text.to_ascii_lowercase();
    *at += 1;
    let mut open = lexed.is(*at, "(");
    *at += usize::from(open);
    // `DOUBLE PRECISION`, `INT UNSIGNED`
    while !open
        && lexed.tokens.get(*at).is_some_and(|t| t.shape == Shape::Word)
        && ["precision", "unsigned", "varying"].iter().any(|w| lexed.is(*at, w))
    {
        *at += 1;
        open = lexed.is(*at, "(");
        *at += usize::from(open);
    }
    let mut numbers = vec![];
    let mut texts = vec![];
    let mut inside = vec![];
    while open && !lexed.is(*at, ")") {
        let next = lexed.tokens.get(*at)?;
        match next.shape {
            Shape::Number => {
                numbers.push(next.text.parse::<i64>().ok()?);
                *at += 1;
            }
            Shape::Text => {
                texts.push(next.text.clone());
                *at += 1;
            }
            Shape::Word | Shape::Quoted => {
                // a tuple can give names to its parts
                let named = lexed.tokens.get(*at + 1).is_some_and(|t| matches!(t.shape, Shape::Word | Shape::Quoted));
                let part = named.then(|| next.text.clone());
                *at += usize::from(named);
                inside.push((part, one(lexed, at)?));
            }
            Shape::Sign => {
                let minus = next.text == "-";
                *at += 1;
                if minus {
                    numbers.push(-lexed.tokens.get(*at)?.text.parse::<i64>().ok()?);
                    *at += 1;
                }
            }
        }
    }
    *at += usize::from(open);
    let kind = match name.as_str() {
        "nullable" => {
            let mut of = inside.pop()?.1;
            of.null = true;
            return Some(of);
        }
        "lowcardinality" => return Some(inside.pop()?.1),
        "simpleaggregatefunction" => return Some(inside.pop()?.1),
        "string" | "fixedstring" | "varchar" | "text" | "char" | "character" | "nvarchar" | "longtext" | "tinytext"
        | "mediumtext" | "bytea" => Kind::Text,
        "bool" | "boolean" => Kind::Bool,
        "uuid" => Kind::Uuid,
        "date" => Kind::Date,
        "date32" => Kind::Date32,
        "datetime" | "timestamp" | "datetime32" => Kind::Time { digits: None, zone: texts.pop() },
        "datetime64" => Kind::Time { digits: Some(numbers.first().map_or(3, |n| *n as u8)), zone: texts.pop() },
        "float32" | "float" | "real" => Kind::Float(32),
        "float64" | "double" => DOUBLE,
        "decimal" | "dec" | "numeric" | "fixed" => {
            Kind::Decimal(numbers.first().map_or(10, |n| *n as u8), numbers.get(1).map_or(0, |n| *n as u8))
        }
        "decimal32" => Kind::Decimal(9, *numbers.first()? as u8),
        "decimal64" => Kind::Decimal(18, *numbers.first()? as u8),
        "decimal128" => Kind::Decimal(38, *numbers.first()? as u8),
        "decimal256" => Kind::Decimal(76, *numbers.first()? as u8),
        "tinyint" | "byte" => Kind::Int { bits: 8, signed: true },
        "smallint" => Kind::Int { bits: 16, signed: true },
        "int" | "integer" => Kind::Int { bits: 32, signed: true },
        "bigint" => INT64,
        "enum8" | "enum16" | "enum" => {
            let mut names: Vec<(i64, String)> =
                texts.into_iter().enumerate().map(|(i, t)| (numbers.get(i).copied().unwrap_or(i as i64 + 1), t)).collect();
            names.sort();
            Kind::Enum(names.into_iter().map(|n| n.1).collect())
        }
        "array" => Kind::Array(Box::new(inside.pop()?.1)),
        "map" => {
            let value = inside.pop()?.1;
            Kind::Map(Box::new(inside.pop()?.1), Box::new(value))
        }
        "tuple" => Kind::Tuple(inside),
        "nested" => Kind::Array(Box::new(Kind::Tuple(inside).into())),
        "nothing" => Kind::Nothing,
        other => {
            let bits = other.trim_start_matches('u').strip_prefix("int").and_then(|n| n.parse::<u16>().ok());
            match bits {
                Some(bits @ (8 | 16 | 32 | 64 | 128)) => Kind::Int { bits, signed: !other.starts_with('u') },
                _ => Kind::Other(token.text.clone()),
            }
        }
    };
    Some(kind.into())
}
