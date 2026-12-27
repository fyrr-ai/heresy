//! Questions about whole groups: a total of coarser groups, a place among them, the period before, a running total.
//! First come the groups, then the coarser ones, each computed from rows; only then what is asked of them.
//! So `margin per month` is the margin of the month and never an average of margins.

use crate::ast::*;
use crate::check::{Checker, Ty, kept};
use crate::fault::{Fault, Result};
use crate::show::canon;
use crate::sql::{Asked, Gen, apart, bare_number, ours, q, said};

/// The questions that must be answered first: the groups themselves, then the coarser ones.
pub struct Parts {
    pub questions: Vec<&'static Question>,
    /// one SELECT over them; `⟦0⟧` stands for the first
    pub sql: String,
    pub dims: Vec<String>,
    pub numbers: Vec<String>,
}

struct Coarse {
    id: String,
    by: Vec<Named>,
    items: Vec<Named>,
    on: Vec<String>,
}

struct Over<'g, 'a> {
    g: &'g Gen<'a>,
    q: &'a Question,
    names: Vec<String>,
    time: Option<(usize, String)>,
    root: Option<String>,
    items: Vec<Named>,
    coarse: Vec<Coarse>,
    before: Vec<u32>,
}

pub fn asks(q: &Question) -> bool {
    q.each.is_none() && q.items.iter().map(|i| &i.expr).chain(&q.having).any(X::asks_groups)
}

impl<'a> Gen<'a> {
    pub fn parts(&self, question: &'a Question) -> Result<Parts> {
        let names: Vec<String> = question.by.iter().enumerate().map(|(i, d)| d.name.clone().unwrap_or_else(|| said(&d.expr, i))).collect();
        let root = self.types.borrow().root(question)?.map(|e| e.name.clone());
        let mut o = Over { g: self, q: question, names: names.clone(), time: Checker::time_dim(question), root, items: vec![], coarse: vec![], before: vec![] };
        let mut cols: Vec<String> = names.iter().map(|n| format!("g.{0} AS {0}", q(n))).collect();
        let mut numbers = vec![];
        for (i, item) in question.items.iter().enumerate() {
            let v = o.text(&item.expr, "g")?;
            let ty = self.types.borrow_mut().number(kept(item.expr.clone()), None)?.ty;
            let n = item.name.clone().unwrap_or_else(|| said(&item.expr, i));
            cols.push(format!("{} AS {}", self.d.cast(&v, ty), q(&n)));
            numbers.push(n);
        }
        let having = question.having.as_ref().map(|h| o.text(h, "g")).transpose()?;
        if o.items.is_empty() {
            o.items.push(Named { expr: question.items.iter().find_map(|i| number_in(&i.expr)).expect("a question has a number"), name: Some(o.number(0)) });
        }
        let w = if self.world { "g.w__ AS w__, " } else { "" };
        let mut from = "⟦0⟧ AS g".to_string();
        for (j, c) in o.coarse.iter().enumerate() {
            let mut on = c.on.clone();
            if self.world {
                on.push(format!("t{j}.w__ = g.w__"));
            }
            from += &format!("\nLEFT JOIN ⟦{}⟧ AS t{j} ON {}", j + 1, if on.is_empty() { "true".into() } else { on.join(" AND ") });
        }
        for n in &o.before {
            let (at, word) = o.time.clone().expect("checked");
            let mut on: Vec<String> = names.iter().enumerate().map(|(i, d)| if i == at { format!("p{n}.{} = {}", q(d), self.d.earlier(&format!("g.{}", q(d)), &word, *n)) } else { format!("p{n}.{0} IS NOT DISTINCT FROM g.{0}", q(d)) }).collect();
            if self.world {
                on.push(format!("p{n}.w__ = g.w__"));
            }
            from += &format!("\nLEFT JOIN ⟦0⟧ AS p{n} ON {}", on.join(" AND "));
        }
        let all: Vec<&String> = names.iter().chain(&numbers).collect();
        let tables: Vec<String> = std::iter::once("g".into()).chain((0..o.coarse.len()).map(|j| format!("t{j}"))).chain(o.before.iter().map(|n| format!("p{n}"))).collect();
        let apart = apart(&mut cols, &all, &tables);
        let sql = if apart.is_none() && having.is_none() {
            format!("SELECT {w}{}\nFROM {from}", cols.join(",\n       "))
        } else {
            let list = apart.unwrap_or_else(|| all.iter().map(|n| q(n)).collect::<Vec<_>>().join(", "));
            let (picked, only) = having.map_or_else(Default::default, |h| (format!(",\n         {h} AS picked__"), "\nWHERE picked__"));
            format!("SELECT {}{list}\nFROM (\n  SELECT {w}{}{picked}\n  FROM {from}\n) AS u{only}", if self.world { "w__, " } else { "" }, cols.join(",\n         "))
        };
        let part = |items: Vec<Named>, by: Vec<Named>| kept(Question { items, by, each: None, only: question.only.clone(), having: None, span: question.span });
        let mut questions = vec![part(o.items, question.by.clone())];
        questions.extend(o.coarse.into_iter().map(|c| part(c.items, c.by)));
        Ok(Parts { questions, sql, dims: names, numbers })
    }

    /// The same in one SELECT, nothing stored on the way.
    pub fn over_groups(&self, question: &'a Question) -> Result<Asked> {
        let p = self.parts(question)?;
        let mut sql = p.sql;
        let mut reads = vec![];
        let mut with = vec![];
        for (i, part) in p.questions.iter().enumerate() {
            let a = self.question(part, None)?;
            reads.extend(a.reads);
            with.push(format!("part{i} AS (\n{}\n)", self.indent(&a.sql)));
            sql = sql.replace(&format!("⟦{i}⟧"), &format!("part{i}"));
        }
        Ok(Asked { sql: format!("WITH {}\n{sql}", with.join(",\n")), dims: p.dims, numbers: p.numbers, reads })
    }

}

impl Over<'_, '_> {
    /// What number `i` is called beside the names of the program.
    fn number(&self, i: usize) -> String {
        ours(&format!("n{i}"), self.names.iter())
    }

    /// A number that the groups already have.
    fn own(&mut self, x: &X, from: &str) -> String {
        let i = self.items.iter().position(|i| canon(&i.expr) == canon(x)).unwrap_or_else(|| {
            self.items.push(Named { expr: x.clone(), name: Some(self.number(self.items.len())) });
            self.items.len() - 1
        });
        format!("{from}.{}", self.number(i))
    }

    /// `month` after `per`: a dimension, or a longer time than the one of the groups.
    fn per(&self, n: &str) -> String {
        if self.names.iter().any(|d| d == n) {
            return format!("g.{}", q(n));
        }
        let (i, _) = self.time.as_ref().expect("checked");
        self.g.function(n, &[format!("g.{}", q(&self.names[*i]))], &|_| Ty::Date)
    }

    /// Does it speak of a name after `by`?
    fn about_groups(&self, x: &X) -> bool {
        matches!(&x.e, E::Path(p) if p[0].is_empty()) || x.parts().into_iter().any(|p| self.about_groups(p))
    }

    fn adds_up(&self, x: &X) -> bool {
        self.g.types.borrow_mut().number(kept(x.clone()), None).is_ok_and(|i| matches!(i.sum, crate::check::Sum::Flow(_)))
    }

    /// Numbers of which one is taken.
    fn choices(&mut self, all: &[&X], from: &str) -> Result<Vec<String>> {
        let types: Vec<Ty> = all.iter().map(|x| self.g.number_type(x, None)).collect();
        let v = all.iter().map(|x| self.text(x, from)).collect::<Result<Vec<_>>>()?;
        Ok(self.g.agree(v, all, &types))
    }

    /// The type of a number, nothing known about a name after `by`.
    fn type_of(&self, x: &X) -> Ty {
        if self.about_groups(x) && !x.asks_groups() { Ty::Unknown } else { self.g.number_type(x, None) }
    }

    fn text(&mut self, x: &X, from: &str) -> Result<String> {
        match &x.e {
            E::Num(n) => return Ok(self.g.d.number(n)),
            E::Text(t) => return Ok(self.g.d.text(t)),
            E::Bool(b) => return Ok(b.to_string()),
            E::Null => return Ok("NULL".into()),
            E::Date(d) => return Ok(self.g.d.said_day(d)),
            E::Path(p) if p[0].is_empty() => return Ok(format!("g.{}", q(&p[1]))),
            E::Call(c) if !x.asks_groups() && !c.name.is_empty() && self.about_groups(x) => {
                let a = c.args.iter().map(|a| self.text(a, from)).collect::<Result<Vec<_>>>()?;
                return Ok(self.g.calls(c, &a, &|_| Ty::Date));
            }
            _ if x.of_rows() && !x.asks_groups() && !self.about_groups(x) && !matches!(&x.e, E::Bin("and" | "or" | "=" | "!=" | "<" | ">" | "<=" | ">=", ..) | E::Not(_)) => return Ok(self.own(x, from)),
            _ => (),
        }
        Ok(match &x.e {
            E::Call(c) if c.of_groups() => {
                let a = &c.args[0];
                if a.asks_groups() {
                    return Err(Fault::new(a.span, "a question about groups inside another one is a gap of this prototype"));
                }
                let per: Vec<String> = c.per.iter().flat_map(|p| &p.0).filter_map(|p| if let E::Path(n) = &p.e { Some(n.join(".")) } else { None }).filter(|n| n != "all").collect();
                let w = if self.g.world { vec!["g.w__".to_string()] } else { vec![] };
                let within = |v: Vec<String>| if v.is_empty() { String::new() } else { format!("PARTITION BY {} ", v.join(", ")) };
                let others = |s: &Self| -> Vec<String> { s.names.iter().enumerate().filter(|(i, _)| s.time.as_ref().is_none_or(|t| t.0 != *i)).map(|(_, n)| format!("g.{}", q(n))).collect() };
                // `complete(revenue)`: as long as one of those that are compared or added is not known, nothing is
                fn strict(x: &X, p: &Program) -> bool {
                    match &x.e {
                        E::Call(c) if c.name == "complete" => true,
                        E::Path(n) if n.len() == 1 => p.measure(&n[0]).is_some_and(|m| strict(&m.expr, p)),
                        _ => x.parts().into_iter().any(|x| strict(x, p)),
                    }
                }
                let known = |v: &str, over: &str, what: String| if strict(a, self.g.p) { format!("CASE WHEN count({v}) OVER ({over}) = count(*) OVER ({over}) THEN {what} END") } else { what };
                match c.name.as_str() {
                    "rank" => {
                        let (part, v) = (within(w.into_iter().chain(per.iter().map(|n| self.per(n))).collect()), self.own(a, "g"));
                        let [by] = self.g.in_order([v.clone()], [self.g.number_type(a, None)]);
                        known(&v, part.trim_end(), format!("rank() OVER ({part}ORDER BY {})", self.g.d.sorted(&by, true)))
                    }
                    "running" | "trailing" => {
                        let t = format!("g.{}", q(&self.names[self.time.as_ref().expect("checked").0]));
                        let mut part: Vec<String> = w.into_iter().chain(others(self)).collect();
                        part.extend(per.iter().map(|n| self.per(n)).filter(|p| !others(self).contains(p)));
                        let frame = if c.name == "running" {
                            "ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW".to_string()
                        } else {
                            let E::Num(n) = &c.args[1].e else { unreachable!("checked") };
                            let n = n.parse::<u32>().unwrap_or(1).max(1) - 1;
                            self.g.d.last_days(n)
                        };
                        let (over, v) = (format!("{}ORDER BY {} {frame}", within(part), self.g.d.sorted(&t, false)), self.own(a, "g"));
                        known(&v, &over, format!("sum({v}) OVER ({over})"))
                    }
                    "previous" => {
                        let n = c.args.get(1).and_then(|a| if let E::Num(n) = &a.e { n.parse().ok() } else { None }).unwrap_or(1);
                        if !self.before.contains(&n) {
                            self.before.push(n);
                        }
                        let v = self.own(a, &format!("p{n}"));
                        // nothing was sold in a period without rows; a ratio of nothing stays unknown
                        if self.adds_up(a) { format!("coalesce({v}, 0)") } else { v }
                    }
                    _ => {
                        let id = per.join(",");
                        let j = match self.coarse.iter().position(|c| c.id == id) {
                            Some(j) => j,
                            None => {
                                let j = self.coarse.len();
                                let (mut by, mut on) = (vec![], vec![]);
                                for n in &per {
                                    let here = self.per(n);
                                    match self.names.iter().position(|d| d == n) {
                                        Some(i) => {
                                            // seen from another root the name needs its entity
                                            let d = &self.q.by[i];
                                            let calendar = |p: &[String]| p.len() == 1 && matches!(p[0].as_str(), "day" | "week" | "month" | "quarter" | "year");
                                            let expr = match (&d.expr.e, &self.root) {
                                                (E::Path(p), Some(r)) if self.g.entity(r).link(&p[0]).is_some() || !calendar(p) && self.g.p.entity(&p[0]).is_none() => X { e: E::Path(std::iter::once(r.clone()).chain(p.iter().cloned()).collect()), span: d.expr.span },
                                                _ => d.expr.clone(),
                                            };
                                            by.push(Named { expr, name: Some(n.clone()) });
                                            on.push(format!("t{j}.{} {} {here}", q(n), if self.time.as_ref().is_some_and(|t| t.0 == i) { "=" } else { "IS NOT DISTINCT FROM" }));
                                        }
                                        None => {
                                            by.push(Named { expr: X::path(&[n], x.span), name: Some(n.clone()) });
                                            on.push(format!("t{j}.{} = {here}", q(n)));
                                        }
                                    }
                                }
                                self.coarse.push(Coarse { id, by, items: vec![], on });
                                j
                            }
                        };
                        let items = &self.coarse[j].items;
                        let i = items.iter().position(|i| canon(&i.expr) == canon(a)).unwrap_or(items.len());
                        let n = self.number(i);
                        if i == items.len() {
                            self.coarse[j].items.push(Named { expr: a.clone(), name: Some(n.clone()) });
                        }
                        format!("t{j}.{n}")
                    }
                }
            }
            E::Not(a) => format!("NOT ({})", self.text(a, from)?),
            E::Neg(a) => format!("-({})", self.text(a, from)?),
            E::Bin("/", a, b) => {
                let (va, vb) = (self.text(a, from)?, self.text(b, from)?);
                format!("({})", self.g.over(&va, &vb, b))
            }
            E::Bin("%", a, b) => {
                let (va, vb) = (self.text(a, from)?, self.text(b, from)?);
                self.g.d.rest(&va, &vb, [self.g.number_type(a, None), self.g.number_type(b, None)])
            }
            E::Bin(op, a, b) => {
                let (va, vb) = (self.text(a, from)?, self.text(b, from)?);
                let ty = [self.type_of(a), self.type_of(b)];
                self.g.d.days(op, &va, &vb, ty).unwrap_or_else(|| self.g.compared(op, va, vb, ty))
            }
            E::Else(a, b) => {
                let v = self.choices(&[a, b], from)?;
                format!("coalesce({}, {})", v[0], v[1])
            }
            E::IsNull(a, not) => format!("({} IS {}NULL)", self.text(a, from)?, if *not { "NOT " } else { "" }),
            E::Like(a, b, not) => self.g.d.like(&self.text(a, from)?, *not, &self.text(b, from)?),
            E::In(a, l, not, _) => format!("({}{} IN ({}))", self.text(a, from)?, if *not { " NOT" } else { "" }, l.iter().map(|v| bare_number(v).map_or_else(|| self.text(v, from), Ok)).collect::<Result<Vec<_>>>()?.join(", ")),
            E::Between(a, b, c) => {
                let v = [self.text(a, from)?, self.text(b, from)?, self.text(c, from)?];
                self.g.between(v, [a, b, c].map(|x| self.type_of(x)))
            }
            E::Case(whens, other) => {
                let v = self.choices(&whens.iter().map(|w| &w.1).chain(other.as_deref()).collect::<Vec<_>>(), from)?;
                let all = whens.iter().zip(&v).map(|((c, _), v)| Ok((self.text(c, from)?, self.g.may_be_empty(c), v.clone()))).collect::<Result<_>>()?;
                self.g.case(all, v.get(whens.len()).cloned())
            }
            E::Call(c) => {
                let all: Vec<&X> = c.args.iter().collect();
                let a = if matches!(c.name.as_str(), "greatest" | "least") { self.choices(&all, from)? } else { all.iter().map(|a| self.text(a, from)).collect::<Result<Vec<_>>>()? };
                self.g.both_there(c, &a, self.g.calls(c, &a, &|i| c.args.get(i).map_or(Ty::Unknown, |a| self.g.number_type(a, None))), &|_| true)
            }
            _ => return Err(Fault::new(x.span, "this is not an expression over numbers")),
        })
    }
}

fn number_in(x: &X) -> Option<X> {
    match &x.e {
        E::Call(c) if c.of_groups() => c.args.first().cloned(),
        _ => x.parts().into_iter().find_map(number_in),
    }
}
