//! Where an expression of a number or of a day reaches a limit: `round(amount) >= 100` does at 99.5, and `abs(amount) > 100` at -100 as
//! well. DuckDB computes it for some values that are far apart, and then for others between two of them that are not on the same side.
use crate::values::{Class, day_number, day_text, moment, time_text};
use std::collections::BTreeMap;

/// So many values between two that differ are tried at once.
const BETWEEN: i64 = 9;
/// Of the edges of one condition, those are looked for that are next to the usual value.
const NEAREST: usize = 4;
/// Values that no edge is likely to be beyond.
const NUMBERS: [i64; 5] = [0, 1_000, 1_000_000, 1_000_000_000, 1_000_000_000_000];
const DAYS: [&str; 5] = ["1970-01-01", "2000-01-01", "2025-01-01", "2026-03-02", "2027-03-02"];

/// The values of a type in steps of the last digit, a day or a second.
#[derive(Clone, Copy)]
pub struct Scale {
    class: Class,
    digits: u32,
}

impl Scale {
    pub fn of(class: Class, kind: &str) -> Option<Scale> {
        let digits = kind.split(['(', ',', ')']).nth(2).and_then(|d| d.trim().parse().ok());
        match class {
            Class::Float => Some(Scale { class, digits: digits.unwrap_or(2).min(6) }),
            Class::Int | Class::Date | Class::Time => Some(Scale { class, digits: 0 }),
            _ => None,
        }
    }

    pub fn place(self, value: &str) -> Option<i64> {
        match self.class {
            Class::Date => day_number(value),
            Class::Time => moment(value).filter(|_| day_number(value).is_some()).map(|at| at as i64),
            _ => value
                .parse::<f64>()
                .ok()
                .map(|v| v * 10f64.powi(self.digits as i32))
                .filter(|v| v.abs() < 1e17)
                .map(|v| v.round() as i64),
        }
    }

    pub fn value(self, place: i64) -> String {
        match self.class {
            Class::Date => day_text(place),
            Class::Time => time_text(place),
            _ if self.digits == 0 => place.to_string(),
            _ => {
                let (one, all) = (10u64.pow(self.digits), place.unsigned_abs());
                let sign = if place < 0 { "-" } else { "" };
                format!("{sign}{}.{:0digits$}", all / one, all % one, digits = self.digits as usize)
            }
        }
    }
}

/// A condition along the values of one column: on which side of the limit it is there, below, at it or above.
pub struct Axis {
    pub scale: Scale,
    usual: i64,
    sides: BTreeMap<i64, Option<i8>>,
    pub asked: Vec<i64>,
}

impl Axis {
    /// From the values that the column may have anyway, the most ordinary one first.
    pub fn new(scale: Scale, pool: &[String]) -> Option<Axis> {
        let own: Vec<i64> = pool.iter().filter_map(|v| scale.place(v)).collect();
        let far: Vec<i64> = match scale.class {
            Class::Date | Class::Time => DAYS.iter().filter_map(|day| scale.place(day)).collect(),
            _ => NUMBERS.iter().map(|n| n * 10i64.pow(scale.digits)).collect(),
        };
        let numbers = !matches!(scale.class, Class::Date | Class::Time);
        let mut asked: Vec<i64> = own.iter().chain(&far).flat_map(|v| [*v, if numbers { -v } else { *v }]).collect();
        asked.sort_unstable();
        asked.dedup();
        Some(Axis { scale, usual: *own.first()?, sides: BTreeMap::new(), asked })
    }

    /// The values that DuckDB should try next. None, if all edges are known.
    pub fn values(&self) -> Vec<String> {
        self.asked.iter().map(|k| self.scale.value(*k)).collect()
    }

    pub fn answer(&mut self, sides: Vec<Option<i8>>) {
        self.sides.extend(std::mem::take(&mut self.asked).into_iter().zip(sides));
        let between =
            |(a, b): (i64, i64)| (1..=BETWEEN).map(move |i| a + ((b - a) as i128 * i as i128 / (BETWEEN + 1) as i128) as i64);
        let mut next: Vec<i64> = self.nearest().into_iter().flat_map(between).filter(|k| !self.sides.contains_key(k)).collect();
        next.dedup();
        self.asked = next;
    }

    /// Two values next to each other that are not on the same side.
    fn nearest(&self) -> Vec<(i64, i64)> {
        let known: Vec<(i64, i8)> = self.sides.iter().filter_map(|(k, side)| Some((*k, (*side)?))).collect();
        let mut found: Vec<(i64, i64)> = known.windows(2).filter(|w| w[0].1 != w[1].1).map(|w| (w[0].0, w[1].0)).collect();
        found.sort_by_key(|(a, b)| (a - self.usual).abs().min((b - self.usual).abs()));
        found.truncate(NEAREST);
        found
    }

    pub fn edges(&self) -> Vec<String> {
        self.nearest().into_iter().filter(|(a, b)| b - a == 1).flat_map(|(a, b)| [a, b]).map(|k| self.scale.value(k)).collect()
    }
}
