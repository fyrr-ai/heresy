//! Which promise is missing? A failure that happens only where some rule is broken would be gone if somebody promised that rule.
use crate::fields::nested;
use crate::lab::{Lab, W};
use crate::origin::{Col, FIXED, Note, OWN, Term, column_name, columns_of, fixed, says_null, written_in};
use crate::project::Promise;
use crate::runs::key_of;
use crate::space::{Pair, Rule};
use crate::sql::{Kind, Sql, quote};
use crate::tree::Tree;
use crate::values::{Class, alike, class, moment, written};
use std::collections::{BTreeSet, HashMap, HashSet};

/// A promise about a table that nobody made yet: the node and the rule in names.
pub type Need = (usize, Promise);

/// A rule that somebody could promise, and how plausible that is.
pub struct Guess {
    pub table: usize,
    pub rule: Rule,
    pub trust: f64,
    pub worlds: Option<HashSet<u32>>, // those that break it, if only the engine can say that
    sql: String,                      // and what it is asked
}

/// The first world that the engine is asked about.
const SINCE: &str = "/* since */ 0";

impl Guess {
    fn new(table: usize, rule: Rule, trust: f64) -> Guess {
        Guess { table, rule, trust, worlds: None, sql: String::new() }
    }

    /// What to ask the engine about the worlds from this number on.
    pub fn since(&self, world: usize) -> Option<String> {
        self.worlds.is_some().then(|| self.sql.replace(SINCE, &world.to_string()))
    }
}

/// Which of 256 numbers are there.
type Bits = [u64; 4];

/// Which of the guesses a state breaks.
pub type Broken = Bits;

pub fn has(bits: &Bits, n: usize) -> bool {
    bits[n / 64] >> (n % 64) & 1 == 1
}

fn bits(all: impl Iterator<Item = usize>) -> Bits {
    all.fold([0; 4], |mut bits, n| {
        bits[n / 64] |= 1 << (n % 64);
        bits
    })
}

impl Lab<'_> {
    /// Collects the rules that are worth asking for: those that an ordinary day keeps, the plausible ones first.
    pub fn guess(&mut self) {
        if !self.guesses.is_empty() {
            return;
        }
        let tables = &self.space.tables;
        let live = |t: usize| (0..tables[t].columns.len()).filter(move |c| tables[t].columns[*c].live);
        let partners = self.partners();
        let mut list: Vec<Guess> = vec![];
        let mut all: Vec<(usize, Vec<usize>)> = vec![];
        let mut lines: Vec<Col> = vec![];
        for (t, table) in tables.iter().enumerate() {
            let mut add = |rule: Rule, trust: f64| list.push(Guess::new(t, rule, trust));
            let known = self.known_keys(t);
            let of = |term: &Term| {
                term.from.iter().filter(|c| c.0 == t && table.columns[c.1].live).map(|c| c.1).collect::<Vec<usize>>()
            };
            // the columns that find a partner in another table; those that are the key there, and not here, are no key here
            let mut shared: Vec<usize> = vec![];
            let mut foreign: Vec<usize> = vec![];
            add(Rule::Filled, 0.8);
            // whoever puts every row beside this one counts on there being only one
            if self.origin.crossed.contains(&t) && !partners.iter().any(|p| p.0 == t) {
                add(Rule::Unique(vec![], true), 0.7);
            }
            for (_, other, pairs) in partners.iter().filter(|p| p.0 == t) {
                pairs.iter().for_each(|p| add(Rule::Related(vec![*p], *other), 1.0));
                shared.extend(pairs.iter().map(|p| p.here));
                foreign.extend(
                    pairs
                        .iter()
                        .filter(|p| {
                            tables[*other].rules.contains(&Rule::Unique(vec![p.there], false)) && !known.contains(&vec![p.here])
                        })
                        .map(|p| p.here),
                );
                // two columns that look for the same one do so in joins of their own
                let one = |i: &usize| pairs[..*i].iter().all(|p| p.there != pairs[*i].there);
                let whole: Vec<Pair> = (0..pairs.len()).filter(one).map(|i| pairs[i]).collect();
                if whole.len() > 1 {
                    add(Rule::Related(whole, *other), 1.0);
                }
            }
            // a column in which others look for what an expression gives
            let looked = self.values.links.iter().filter(|l| l.from.0 != t).flat_map(|l| &l.to);
            shared.extend(looked.filter(|c| c.0 == t && table.columns[c.1].live).map(|c| c.1));
            // where two tables are also joined by `>=`, several rows with one key are meant to be there
            let ranged = self.origin.active().any(|n| matches!(&n.note, Note::Clause(all) if ranged(all, t)));
            let mut keys: Vec<(Vec<usize>, f64)> = vec![(shared.clone(), if ranged { 0.5 } else { 1.0 })];
            let own = self.own_key(t);
            keys.extend(own.map(|key| (key.clone(), 0.95)));
            let mut grouped: HashSet<usize> = shared.iter().copied().collect();
            // nobody adds up the rows of a table by its key, but by the day of a moment that may be one
            let mut often: Vec<Vec<usize>> = vec![];
            let mut asked: Vec<Vec<usize>> = vec![];
            for noted in self.origin.active() {
                if let Note::Keys(terms, many) = &noted.note {
                    let mut key: Vec<usize> = vec![];
                    terms.iter().flat_map(of).for_each(|c| {
                        if !key.contains(&c) {
                            key.push(c)
                        }
                    });
                    grouped.extend(&key);
                    if noted.test && !key.is_empty() && terms.iter().all(|t| !t.copy.is_empty()) {
                        asked.push(key.clone());
                    }
                    // whoever finds a partner may find only one in each group
                    if !noted.test && !key.is_empty() && key.iter().any(|c| !shared.contains(c)) {
                        keys.push(([shared.as_slice(), &key].concat(), 0.95));
                    }
                    // if there is one row for each key, it is the rows of another table that are many
                    let one = known.iter().any(|k| k.iter().all(|c| key.contains(c)));
                    match many.contains(&t) {
                        true if one => {}
                        true => {
                            let mut key: Vec<usize> = terms.iter().filter(|t| !t.copy.is_empty()).flat_map(of).collect();
                            key.sort_unstable();
                            key.dedup();
                            often.extend((!key.is_empty()).then_some(key));
                        }
                        false => keys.push((key, 1.0)),
                    }
                }
            }
            // an amount or a flag tells no rows apart, nor does a column with a few known values, unless it is one of several
            let kind = |c: usize| class(&table.columns[c].kind);
            let able = |c: &usize| {
                !matches!(kind(*c), Class::Float | Class::Bool | Class::List) && !self.origin.amounts.contains(&(t, *c))
            };
            let alone = |c: usize| {
                if foreign.contains(&c) || self.few((t, c)) {
                    0.3
                } else if ranged && shared.contains(&c) || kind(c) == Class::Time {
                    0.5
                } else {
                    0.9
                }
            };
            keys.extend(live(t).filter(able).map(|c| (vec![c], alone(c))));
            // what a test asks to be unique may be so together with one more column
            let longer: Vec<Vec<usize>> = asked
                .iter()
                .flat_map(|key| live(t).filter(able).filter(|c| !key.contains(c)).map(|c| [key.as_slice(), &[c]].concat()))
                .collect();
            keys.extend(longer.iter().map(|key| (key.clone(), 0.75)));
            keys.extend(
                live(t).filter(able).flat_map(|a| live(t).filter(able).filter(move |b| *b > a).map(move |b| (vec![a, b], 0.6))),
            );
            let mut seen: HashSet<Vec<usize>> = HashSet::new();
            for (mut key, trust) in keys {
                key.sort_unstable();
                key.dedup();
                // a part of a known key cannot be a key as well, and more than a known key is one already
                let part = own.is_some_and(|k| key.len() < k.len() && key.iter().all(|c| k.contains(c)));
                let settled = part
                    || known.iter().any(|k| key.iter().all(|c| k.contains(c)) || k.iter().all(|c| key.contains(c)))
                    || often.iter().any(|k| key.iter().all(|c| k.contains(c)));
                if !key.is_empty() && !settled && seen.insert(key.clone()) {
                    // a window and a `group by` put the rows with NULL together, a join does not
                    add(Rule::Unique(key.clone(), false), trust);
                    if key.iter().any(|c| table.columns[*c].pool.iter().any(Option::is_none)) {
                        add(Rule::Unique(key, true), trust);
                    }
                }
            }
            // where a model draws a line, both sides are expected; where a test does, only one is
            let mut drawn: BTreeSet<usize> = BTreeSet::new();
            for noted in self.origin.active() {
                let Note::Compared { left, sign, right } = &noted.note else { continue };
                if !sign.starts_with(['<', '>']) || *sign == "<>" {
                    continue;
                }
                if !noted.test {
                    let sides = [left, right].into_iter().filter(|_| left.settled() || right.settled());
                    drawn.extend(sides.flat_map(|side| side.copy.iter().filter(|c| c.0 == t).map(|c| c.1)));
                    continue;
                }
                for (one, other) in [(left, right), (right, left)] {
                    let value =
                        |e: &Tree| e["literal"]["text"].as_str().filter(|v| moment(v).is_some()).map(|v| Err(v.to_string()));
                    let sides: Vec<Result<usize, String>> = if other.from.is_empty() {
                        other.sql.iter().filter_map(value).collect()
                    } else {
                        of(other).into_iter().map(Ok).collect()
                    };
                    for c in of(one) {
                        // 500 as the limit of `cents / 100` is 50000 for `cents`, but the day that `date_trunc` cuts off is one for the date too
                        let own = one.copy.contains(&(t, c)) || !other.from.is_empty();
                        let day = matches!(kind(c), Class::Date | Class::Time);
                        let fits = |v: &String| own || if day { v.parse::<f64>().is_err() } else { moment(v) == Some(0.0) };
                        let turn = |v: &&String| moment(v).is_some() && self.values.edges.contains(&((t, c), v.to_string()));
                        let edges = table.columns[c].pool.iter().flatten().filter(|v| !own && !day && turn(v));
                        let sides = sides.iter().filter(|s| s.as_ref().err().is_none_or(fits)).cloned();
                        for side in sides.chain(edges.map(|v| Err(v.clone()))).filter(|s| *s != Ok(c)) {
                            [">=", ">", "<=", "<"].into_iter().for_each(|sign| add(Rule::Compared(c, sign, side.clone()), 0.9));
                        }
                    }
                    // the hours from a start to an end are below zero if the end is before the start
                    let zero = |e: &Tree| e["literal"]["text"].as_str().is_some_and(|v| moment(v) == Some(0.0));
                    if let ([a, b], true) = (&of(one)[..], other.from.is_empty() && other.sql.iter().any(zero))
                        && kind(*a) == kind(*b)
                    {
                        for (a, b) in [(*a, *b), (*b, *a)] {
                            ["<=", "<"].into_iter().for_each(|sign| add(Rule::Compared(a, sign, Ok(b)), 0.9));
                        }
                    }
                }
            }
            // `where updated_at > (select max(ordered_at) from {{ this }})`
            for cursor in self.cursors.iter().filter(|c| c.table == t) {
                cursor.with.into_iter().for_each(|other| add(Rule::Compared(cursor.column, ">=", Ok(other)), 0.85));
            }
            // an amount that is never below zero, or never zero
            for c in live(t).filter(|c| matches!(kind(*c), Class::Int | Class::Float) && !drawn.contains(c)) {
                let least = table.columns[c].pool.iter().flatten().filter_map(|v| moment(v)).fold(1.0, f64::min);
                let limits = [(">=", least < 0.0, 0.8), (">", least <= 0.0, 0.65)];
                limits.into_iter().filter(|l| l.1).for_each(|l| add(Rule::Compared(c, l.0, Err("0".into())), l.2));
            }
            for c in live(t) {
                let column = &table.columns[c];
                // where nothing is what an ordinary row has, nobody promises that there is something
                if column.pool.iter().any(Option::is_none) && column.pool[0].is_some() {
                    add(Rule::NotNull(c), 1.0);
                }
                if let Some(expected) = self.values.known.get(&(t, c)).filter(|e| !self.pointless((t, c), e)) {
                    add(Rule::Known(c, expected.clone()), 0.9);
                }
                // a history is there because something changes
                let past = table.rules.iter().any(|r| matches!(r, Rule::History { key, .. } if key.contains(&c)));
                if !past && grouped.contains(&c) && !known.contains(&vec![c]) && !matches!(kind(c), Class::Time | Class::Float) {
                    // whoever adds something up expects several of them, and so does nearly everybody who asks for the latest day; `max(name)` only picks one
                    let sure = |b: usize| if kind(b) != Class::Text && self.origin.limits.contains(&(t, b)) { 0.25 } else { 0.7 };
                    // a key leads to the columns of another table, and there can be many of these as well
                    let leads = |b: usize| {
                        let far = partners.iter().filter(|p| p.0 == t && p.2.iter().any(|pair| pair.here == b)).map(|p| p.1);
                        far.into_iter().any(|other| self.origin.spread.iter().any(|c| c.0 == other))
                    };
                    // and whoever goes by a date expects a newer row for each of those that many rows belong to
                    let many = foreign.contains(&c) || often.iter().any(|key| key.contains(&c));
                    live(t)
                        .filter(|b| *b != c && !(many && table.mark == Some(*b)) && !self.origin.spread.contains(&(t, *b)))
                        .filter(|b| !table.columns[*b].stands && !leads(*b))
                        .for_each(|b| add(Rule::Fixed(vec![c], b), sure(b)));
                    longer.iter().filter(|key| !key.contains(&c)).for_each(|key| add(Rule::Fixed(key.clone(), c), 0.72));
                }
            }
            all.extend(often.into_iter().map(|key| (t, key)));
            lines.extend(drawn.into_iter().map(|c| (t, c)));
        }
        for test in self.project.tests.iter().filter(|t| t.error) {
            let (Some(Promise::Accepted { column, values }), Some(node)) = (&test.promise, test.node) else { continue };
            for (t, c) in self
                .origin
                .column(node, column)
                .into_iter()
                .flat_map(|term| term.copy.iter().copied())
                .filter(|c| c.0 < tables.len())
            {
                // the same values, written as in this table
                let own = |v: &String| tables[t].columns[c].pool.iter().flatten().find(|p| alike(p, v)).unwrap_or(v).clone();
                list.push(Guess::new(t, Rule::Known(c, values.iter().map(own).collect()), 0.95));
            }
        }
        list.retain(|g| !self.space.breaks(&self.space.states[0], g.table, &g.rule));
        // there has to be room for some that `never` finds, and columns without an expression could take it all
        let mut derived = self.derived();
        derived.retain(|g| g.worlds.as_ref().is_some_and(|w| !w.is_empty() && !w.contains(&0)));
        let trusted = |a: &Guess, b: &Guess| b.trust.total_cmp(&a.trust);
        derived.sort_by(trusted);
        derived.truncate(64);
        list.sort_by(trusted);
        let mut known: Vec<Guess> = vec![];
        for guess in list {
            if known.len() < 224 - derived.len() && !known.iter().any(|g| g.table == guess.table && g.rule == guess.rule) {
                known.push(guess);
            }
        }
        let mut list = known;
        list.extend(derived);
        list.sort_by(trusted);
        (self.guesses, self.often, self.drawn) = (list, all, lines);
    }

    /// Values with which it nearly always goes wrong. That nobody ever puts them there is the last thing to ask for, but then it says what
    /// the matter is: a division by zero, a text that is no date, a status that the SQL does not know.
    pub fn never(&mut self, bad: &[u32], good: &[u32]) {
        for t in 0..self.space.tables.len() {
            let table = &self.space.tables[t];
            let known = self.known_keys(t);
            let tells = |c: usize| {
                !known.iter().any(|k| k.contains(&c))
                    && !self.values.has_twin((t, c))
                    && !self.drawn.contains(&(t, c))
                    && !matches!(class(&table.columns[c].kind), Class::Date | Class::Time | Class::Bool | Class::List)
                    && !nested(&table.columns[c].kind)
            };
            let mut found: Vec<Guess> = vec![];
            for c in
                (0..table.columns.len()).filter(|c| table.columns[*c].live && self.origin.busy.contains(&(t, *c)) && tells(*c))
            {
                let pool = &table.columns[c].pool;
                // which of the values are there
                let there = |w: &u32| {
                    let rows = self.space.states[*w as usize].iter().filter(|p| p.0 as usize == t);
                    bits(rows.map(|p| table.rows[p.1 as usize][c] as usize))
                };
                let (mut left, good): (Vec<Bits>, Vec<Bits>) =
                    (bad.iter().map(there).collect(), good.iter().map(there).collect());
                let count = |worlds: &[Bits], v: usize| worlds.iter().filter(|w| has(w, v)).count();
                // the worst value first: what it explains says nothing against the others
                let mut wrong = vec![];
                while let Some((.., v)) = (0..pool.len())
                    .filter(|v| pool[*v].is_some())
                    .map(|v| (count(&left, v), count(&good, v), v))
                    .filter(|(hits, waste, _)| *hits > 0 && *hits >= 4 * waste)
                    .max_by(|a, b| (a.0 * b.1, a.0, b.2).cmp(&(b.0 * a.1, b.0, a.2)))
                {
                    left.retain(|w| !has(w, v));
                    wrong.push(v);
                }
                let (values, others): (Vec<_>, Vec<_>) =
                    (0..pool.len()).filter_map(|v| Some((v, pool[v].clone()?))).partition(|(v, _)| wrong.contains(v));
                // several numbers, or one that any row could have, say nothing that somebody could promise
                let number = matches!(class(&table.columns[c].kind), Class::Int | Class::Float);
                let edge = |value: &String| self.values.edges.contains(&((t, c), value.clone()));
                let any = number && (values.len() > 1 || values.iter().any(|(v, text)| *v < 3 || edge(text)));
                let [values, others] = [values, others].map(|all| all.into_iter().map(|(_, text)| text).collect::<Vec<String>>());
                let picks =
                    |v: &String| self.origin.picked.iter().any(|(column, wanted)| *column == (t, c) && wanted.contains(v));
                let parts = values.iter().any(|v| v.starts_with(['{', '[']));
                let none = any || parts || values.is_empty() || values.iter().any(picks) || self.pointless((t, c), &others);
                let rule = Rule::Never(c, values);
                if !none && !self.space.breaks(&self.space.states[0], t, &rule) {
                    found.push(Guess::new(t, rule, 0.35));
                }
            }
            let room = 256 - self.guesses.len();
            self.guesses.extend(found.into_iter().take(room));
        }
    }

    /// Does the column say of what kind a row is, as a status does? Many rows are of one kind.
    fn few(&self, column: Col) -> bool {
        self.values.known.contains_key(&column) || self.origin.picked.iter().any(|(picked, _)| *picked == column)
    }

    /// Would anybody promise this so that the order of the rows does not matter? That no two rows have the same place in the order, and not
    /// that an amount is never below zero, which only happens to leave fewer of them, nor that there is one row of each kind.
    pub fn settles(&self, guess: &Guess) -> bool {
        let of = |c: &usize| (guess.table, *c);
        match &guess.rule {
            Rule::Unique(key, _) if key.iter().all(|c| self.few(of(c))) => false,
            Rule::Unique(key, _) if key.len() == 1 => self.known_keys(guess.table).is_empty(),
            Rule::Unique(key, _) => key.iter().any(|c| self.origin.sorted.contains(&of(c))),
            Rule::Fixed(..) => guess.trust > 0.5,
            Rule::Compared(..) | Rule::Never(..) | Rule::Short(_) => false,
            _ => true,
        }
    }

    /// Does the test that the model has to pass ask no more than this promise, so that it only watches the data? If the table has a key of its
    /// own, a column that is there once among some of its rows can be there many times in all of them, as the customers of the open orders.
    pub fn watched(&self, need: &Need, good: &[Broken]) -> bool {
        let known = self.space.tables.iter().position(|t| t.node == need.0).is_some_and(|t| !self.known_keys(t).is_empty());
        let more = || self.chosen(std::slice::from_ref(need)).iter().any(|g| good.iter().any(|b| has(b, *g)));
        let kept = matches!(need.1, Promise::Unique { .. }) && known && more();
        // whoever promises the same of some of the rows knows that it is not true of the others
        let some = self.project.tests.iter().filter_map(|t| t.narrow.as_ref().zip(t.node));
        let narrow = some.into_iter().any(|(asked, node)| {
            (node, asked) == (need.0, &need.1) || self.views.contains(&node) && self.passes(node, asked, need)
        });
        !narrow && !kept
    }

    /// If there were no other texts than these in a column, a model would not pick the rows that have one of them.
    fn pointless(&self, place: Col, texts: &[String]) -> bool {
        self.origin.picked.iter().any(|(column, wanted)| *column == place && texts.iter().all(|t| wanted.contains(t)))
    }

    /// Which rows look for a partner in another table, by which columns: for each clause of the SQL, and in both directions.
    pub fn partners(&self) -> Vec<(usize, usize, Vec<Pair>)> {
        let live = |(t, c): (usize, usize)| self.space.tables[t].columns[c].live;
        let mut found: Vec<(usize, usize, Vec<Pair>)> = vec![];
        let mut add = |a: (usize, usize), b: (usize, usize), by: Option<usize>| {
            let pair = Pair { here: a.1, there: b.1, by };
            match found.iter_mut().find(|f| f.0 == a.0 && f.1 == b.0) {
                Some((_, _, pairs)) if pairs.contains(&pair) => {}
                Some((_, _, pairs)) => pairs.push(pair),
                None => found.push((a.0, b.0, vec![pair])),
            }
        };
        for noted in self.origin.active() {
            let Note::Compared { left, sign, right } = &noted.note else { continue };
            if !["=", "<>"].contains(sign) {
                continue;
            }
            let family =
                |term: &Term| term.from.iter().copied().filter(|c| c.0 < self.space.tables.len() && live(*c)).collect::<Vec<_>>();
            for a in family(left) {
                for b in family(right).into_iter().filter(|b| b.0 != a.0 && self.values.root(*b) == self.values.root(a)) {
                    add(a, b, None);
                    add(b, a, None);
                }
            }
        }
        for (i, link) in self.values.links.iter().enumerate() {
            for to in link.to.iter().copied().filter(|t| t.0 != link.from.0 && live(*t) && live(link.from)) {
                add(link.from, to, Some(i));
            }
        }
        found
    }

    /// Does each row of this table belong to one row of another one of these, that may have several of its kind?
    pub fn belongs(&self, t: usize, among: &BTreeSet<usize>) -> bool {
        self.partners().iter().filter(|p| p.0 == t && among.contains(&p.1)).any(|(_, other, pairs)| {
            let there = self.known_keys(*other).iter().any(|key| key.iter().all(|c| pairs.iter().any(|p| p.there == *c)));
            there && !self.known_keys(t).iter().any(|key| key.iter().all(|c| pairs.iter().any(|p| p.here == *c)))
        })
    }

    /// Is this table joined by nothing but a range, so that everybody finds many of its rows, as with the months in which a contract runs?
    pub fn spreads(&self, t: usize) -> bool {
        let clauses = self.origin.active().filter_map(|n| if let Note::Clause(all) = &n.note { Some(all) } else { None });
        let across = |term: &&Term| [true, false].iter().all(|own| term.from.iter().any(|c| (c.0 == t) == *own));
        let mut kinds = clauses.flatten().filter(across).map(|term| term.sql.iter().any(|e| e["type"] == "COMPARE_EQUAL"));
        kinds.next().is_some_and(|equal| !equal && !kinds.any(|equal| equal))
    }

    /// Promises about what the SQL makes of the rows. Only the engine knows which worlds break them.
    fn derived(&mut self) -> Vec<Guess> {
        let mut trees: Vec<&Tree> = vec![];
        let mut places: HashMap<&Tree, usize> = HashMap::new();
        let mut tree = |e| {
            *places.entry(e).or_insert_with(|| {
                trees.push(e);
                trees.len() - 1
            })
        };
        let count = self.inputs.len();
        // the only input table that an expression is made of
        let only = |all: &BTreeSet<Col>| all.first().map(|c| c.0).filter(|t| *t < count && all.iter().all(|c| c.0 == *t));
        let mut rules: Vec<(usize, Rule, f64)> = vec![];
        let mut often: Vec<Vec<usize>> = vec![];
        // the key by which an incremental model finds its rows again, if it is more than columns
        if self.key.iter().all(|t| t.sql.len() == 1) && self.key.iter().any(|t| !t.plain()) {
            let of = only(&self.key.iter().flat_map(|t| columns_of(&t.sql[0])).collect());
            rules.extend(of.map(|t| (t, Rule::Distinct(self.key.iter().map(|t| tree(&t.sql[0])).collect()), 0.95)));
        }
        for noted in self.origin.active() {
            match &noted.note {
                Note::Keys(terms, many) if !many.is_empty() => often.extend(
                    (0..terms.iter().map(|t| t.sql.len()).min().unwrap_or(0))
                        .map(|i| terms.iter().map(|t| tree(&t.sql[i])).collect()),
                ),
                // a column that has to be in a table that always contains the same, as every day in a calendar
                Note::Compared { left, sign: "=" | "<>", right } => {
                    for (this, other) in [(left, right), (right, left)] {
                        let Some(place) = other.from.first().filter(|c| other.from.len() == 1 && fixed(c).is_some()) else {
                            continue;
                        };
                        for (e, with) in this.sql.iter().zip(other.sql.iter().cycle()) {
                            rules.extend(
                                only(&columns_of(e))
                                    .map(|t| (t, Rule::Listed { what: tree(e), other: place.0, with: tree(with) }, 1.0)),
                            );
                        }
                    }
                }
                // a list that becomes rows
                Note::Compared { left, sign: ">", .. } => {
                    for e in left.sql.iter().filter(|e| e["function_name"] == "len") {
                        rules.extend(only(&columns_of(e)).map(|t| (t, Rule::Short(tree(e)), 0.55)));
                    }
                }
                // rows of one table, or of several one below the other, that nothing but an expression tells apart
                Note::Keys(terms, _) => {
                    let terms: Vec<&Term> = terms.iter().filter(|t| !t.from.is_empty()).collect();
                    if terms.is_empty() || terms.iter().any(|t| t.sql.is_empty()) {
                        continue;
                    }
                    let ways = terms.iter().map(|t| t.sql.len()).max().unwrap_or(0);
                    let way = |i: usize| {
                        terms
                            .iter()
                            .map(|t| unhashed(&t.sql[i % t.sql.len()]))
                            .filter(|e| !columns_of(e).is_empty())
                            .collect::<Vec<&Tree>>()
                    };
                    let of = |way: &[&Tree]| only(&way.iter().flat_map(|e| columns_of(e)).collect());
                    let ways: Vec<(usize, Vec<&Tree>)> = (0..ways).map(way).filter_map(|w| Some((of(&w)?, w))).collect();
                    for (i, (t, way)) in ways.iter().enumerate() {
                        let what: Vec<usize> = way.iter().map(|e| tree(e)).collect();
                        if way.iter().any(|e| e["class"] != "COLUMN_REF") {
                            rules.push((*t, Rule::Distinct(what.clone()), 0.65));
                        }
                        for (other, with) in ways[..i].iter().filter(|(o, w)| o != t && w.len() == what.len()) {
                            rules.push((
                                *t,
                                Rule::Apart { what: what.clone(), other: *other, with: with.iter().map(|e| tree(e)).collect() },
                                0.8,
                            ));
                        }
                    }
                }
                // joins by more than equal columns, as in `on a.day between b.first and b.last`: every row finds a partner, and never two
                Note::Clause(terms) => {
                    let tables = |term: &Term| term.from.iter().map(|c| c.0).collect::<BTreeSet<usize>>();
                    let known = |t: &BTreeSet<usize>| {
                        t.len() == 2 && *t.first().unwrap() < count && t.iter().all(|t| *t < count || fixed(&(*t, 0)).is_some())
                    };
                    // what a third table asks for, as the kind in `on b.kind = c.kind and a.day between b.first and b.last`
                    let same = |a: usize, b: usize| -> Vec<usize> {
                        let third = |t: &&Term| {
                            t.sql.len() == 1
                                && t.sql[0]["type"] == "COMPARE_EQUAL"
                                && tables(t).len() > 1
                                && !tables(t).contains(&a)
                        };
                        let there = |t: &Term| t.from.iter().filter(|c| c.0 == b).map(|c| c.1).collect::<Vec<usize>>();
                        terms.iter().filter(third).map(there).filter(|c| c.len() == 1).flatten().collect()
                    };
                    for pair in terms.iter().map(tables).filter(known).collect::<BTreeSet<_>>() {
                        let says = |t: &&Term| t.sql.iter().any(|e| !columns_of(e).is_empty());
                        let parts: Vec<&Term> = terms.iter().filter(|t| says(t) && tables(t).is_subset(&pair)).collect();
                        // equal columns are told as such
                        if parts.iter().all(|t| t.sql.len() == 1) && parts.iter().any(|t| t.sql[0]["type"] != "COMPARE_EQUAL") {
                            let on: Vec<usize> = parts.iter().map(|t| tree(&t.sql[0])).collect();
                            let pair: Vec<usize> = pair.into_iter().collect();
                            for (a, b) in [(pair[0], pair[1]), (pair[1], pair[0])].into_iter().filter(|(a, _)| *a < count) {
                                rules.push((a, Rule::Joined { other: b, on: on.clone(), once: None }, 0.8));
                                // dbt sees to it that no two versions of one thing are true at a time: if a row finds two, the SQL is to blame
                                if b >= count || !self.space.tables[b].rules.iter().any(|r| matches!(r, Rule::History { .. })) {
                                    rules.push((a, Rule::Joined { other: b, on: on.clone(), once: Some(same(a, b)) }, 0.8));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // nobody adds up the rows of a table by its key
        rules.retain(
            |(_, rule, _)| !matches!(rule, Rule::Distinct(what) if often.iter().any(|k| what.iter().all(|e| k.contains(e)))),
        );
        // a row whose key is NULL is not found again by the next run, as with `md5(nullif(name, ''))`
        let own = |term: &Term| term.from.iter().any(|c| c.0 == OWN);
        let found = self.origin.active().filter_map(|noted| match &noted.note {
            Note::Compared { left, sign: "=" | "<>", right } if own(left) != own(right) => {
                Some(if own(left) { right } else { left })
            }
            _ => None,
        });
        let again = self.project.nodes[self.model].again.as_ref().and_then(|again| again.as_ref().ok());
        let key = again.into_iter().flat_map(|again| key_of(&self.origin, self.model, again)).flatten();
        for e in key.chain(found).flat_map(|t| &t.sql).filter(|e| e["class"] != "COLUMN_REF" && !says_null(e)) {
            rules.extend(only(&columns_of(e)).map(|t| (t, Rule::Gives { what: tree(e), test: None }, 0.6)));
        }
        // what a test expects of a column that is made of others
        for (i, test) in self.project.tests.iter().enumerate().filter(|(_, t)| t.error) {
            let (Some(Promise::NotNull { column } | Promise::Accepted { column, .. }), Some(node)) = (&test.promise, test.node)
            else {
                continue;
            };
            let Some(term) = self.origin.column(node, column).filter(|t| !t.plain()) else { continue };
            // if the SQL itself has a value that the test does not know, no data can be to blame
            let own = |e: &Tree| match &test.promise {
                Some(Promise::Accepted { values, .. }) => written_in(e).iter().any(|v| !values.iter().any(|k| alike(k, v))),
                Some(Promise::NotNull { .. }) => says_null(e),
                _ => false,
            };
            for e in term.sql.iter().filter(|e| !own(e)) {
                rules.extend(only(&columns_of(e)).map(|t| (t, Rule::Gives { what: tree(e), test: Some(i) }, 0.6)));
            }
        }
        let texts = written(self.engine, &trees);
        self.conditions = texts.iter().map(|t| t.clone().unwrap_or_default()).collect();
        // nobody reads a promise that is as long as a query
        rules.retain(|(_, rule, _)| match rule {
            Rule::Distinct(what) | Rule::Apart { what, .. } | Rule::Joined { on: what, .. } => {
                what.iter().map(|i| self.readable(&self.conditions[*i]).len()).sum::<usize>() < 250
            }
            _ => true,
        });
        let text = |i: &usize| texts[*i].as_ref().map(|t| format!("({t})"));
        let named = |t: usize| {
            let (table, columns): (String, Vec<&str>) = match fixed(&(t, 0)) {
                Some(node) => (format!("sin.always{node}"), self.always[&node].iter().map(String::as_str).collect()),
                None => (self.table(self.inputs[t]), self.space.tables[t].columns.iter().map(|c| c.name.as_str()).collect()),
            };
            let columns = columns.iter().enumerate().map(|(c, name)| format!(", {} as {}", quote(name), column_name((t, c))));
            format!(
                "(select {}, rowid as _sin_r{} from {table}{})",
                if t < FIXED { W.to_string() } else { format!("1 as {W}") },
                columns.collect::<String>(),
                if t < FIXED { format!(" where {W} >= {SINCE}") } else { String::new() }
            )
        };
        let asked = |t: usize, rule: &Rule| -> Option<String> {
            let rows = named(t);
            Some(match rule {
                Rule::Listed { what, other, with } => {
                    let (what, with) = (text(what)?, text(with)?);
                    format!(
                        "select distinct {W} as w from {rows} where {what} is not null and {what} not in (select {with} from {} where {with} is not null)",
                        named(*other)
                    )
                }
                Rule::Distinct(what) => {
                    let what = what.iter().map(text).collect::<Option<Vec<String>>>()?.join(", ");
                    // what is the same for every row, like `day - day`, tells none apart
                    format!(
                        "select distinct w from (select {W} as w from {rows} group by {W}, {what} having count(*) > 1) where (select count(distinct ({what})) from {rows}) > 1"
                    )
                }
                Rule::Apart { what, other, with } => {
                    let on = what
                        .iter()
                        .zip(with)
                        .map(|(a, b)| Some(format!("{} = {}", text(a)?, text(b)?)))
                        .collect::<Option<Vec<String>>>()?
                        .join(" and ");
                    format!(
                        "select distinct _sin_a.{W} as w from {rows} _sin_a join {} _sin_b on _sin_a.{W} = _sin_b.{W} and {on}",
                        named(*other)
                    )
                }
                Rule::Joined { other, on, once } => {
                    let on = on.iter().map(text).collect::<Option<Vec<String>>>()?.join(" and ");
                    let world = if *other < FIXED { format!("_sin_a.{W} = _sin_b.{W} and ") } else { String::new() };
                    let join = |kind: &str| format!("from {rows} _sin_a {kind} join {} _sin_b on {world}{on}", named(*other));
                    if let Some(same) = once {
                        let same: String = same.iter().map(|c| format!(", _sin_b.{}", column_name((*other, *c)))).collect();
                        format!(
                            "select distinct w from (select _sin_a.{W} as w {} group by _sin_a.{W}, _sin_a._sin_r{same} having count(*) > 1)",
                            join("inner")
                        )
                    } else {
                        format!("select distinct _sin_a.{W} as w {} where _sin_b.{W} is null", join("left"))
                    }
                }
                Rule::Gives { what, test } => {
                    let what = text(what)?;
                    let bad = match test.and_then(|t| self.project.tests[t].promise.as_ref()) {
                        Some(Promise::Accepted { values, .. }) => format!(
                            "{what} not in ({})",
                            values.iter().map(|v| crate::sql::text(v)).collect::<Vec<_>>().join(", ")
                        ),
                        _ => format!("{what} is null"),
                    };
                    format!("select distinct {W} as w from {rows} where {bad}")
                }
                Rule::Short(what) => format!("select distinct {W} as w from {rows} where {} > 1", text(what)?),
                _ => return None,
            })
        };
        let mut questions: Vec<(usize, Rule, f64, String)> = vec![];
        for (t, rule, trust) in rules {
            if let Some(sql) = asked(t, &rule).filter(|_| !questions.iter().any(|q| q.0 == t && q.1 == rule)) {
                questions.push((t, rule, trust, sql));
            }
        }
        let mut guess = |(table, rule, trust, sql): (usize, Rule, f64, String)| {
            let worlds = self.worlds(&sql).unwrap_or_default().into_iter().collect();
            Guess { worlds: Some(worlds), sql, ..Guess::new(table, rule, trust) }
        };
        questions.into_iter().map(&mut guess).collect()
    }

    /// The columns that an expression names.
    pub fn columns_in(&self, sql: &str) -> BTreeSet<Col> {
        let sql = Sql::new(sql);
        (0..sql.tokens.len()).filter_map(|i| place(&sql.low(i))).collect()
    }

    /// An expression over the columns of the tables as people can read it. The columns of one table need not say which.
    pub fn readable(&self, sql: &str) -> String {
        let alone = self.columns_in(sql).into_iter().map(|c| c.0).collect::<BTreeSet<usize>>().len() == 1;
        let sql = Sql::new(sql);
        let name = |i: usize| {
            let (t, c) = place(&sql.low(i))?;
            let (table, column) = match fixed(&(t, c)) {
                Some(node) => (&self.project.nodes[node].name, self.always.get(&node)?.get(c)?.clone()),
                None => {
                    (&self.project.nodes[self.space.tables.get(t)?.node].name, self.space.tables[t].columns.get(c)?.name.clone())
                }
            };
            Some(if alone { column } else { format!("{table}.{column}") })
        };
        // DuckDB quotes some names that need no quotes
        let bare = |i: usize| {
            Some(sql.low(i)).filter(|n| {
                sql.kind(i) == Some(Kind::Quoted)
                    && sql.raw(i) == format!("\"{n}\"")
                    && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            })
        };
        // `to_months(CAST(trunc(CAST(1 AS DOUBLE)) AS INTEGER))` was `interval 1 month`
        let interval = |i: usize| {
            let unit = sql.low(i).strip_prefix("to_")?.strip_suffix('s')?.to_string();
            let (mut deep, mut at) = (0, i + 1);
            while at < sql.tokens.len() && (deep > 0 || at == i + 1) {
                deep += i32::from(sql.is(at, "(")) - i32::from(sql.is(at, ")"));
                at += 1;
            }
            let numbers: Vec<usize> = (i + 1..at).filter(|j| sql.kind(*j) == Some(Kind::Number)).collect();
            let known = ["(", ")", "cast", "trunc", "as", "double", "integer", "bigint"];
            let plain = (i + 1..at).all(|j| numbers.contains(&j) || known.contains(&sql.low(j).as_str()));
            let [n] = numbers[..] else { return None };
            (plain && deep == 0).then(|| (at, format!("interval {} {unit}", sql.raw(n))))
        };
        let (mut edits, mut i) = (vec![], 0);
        while i < sql.tokens.len() {
            if let Some((end, said)) = interval(i) {
                edits.push((sql.tokens[i].a, sql.tokens[end - 1].b, said));
                i = end;
                continue;
            }
            if let Some(said) = Some(i).filter(|i| sql.name(*i)).and_then(|i| name(i).or_else(|| bare(i))) {
                edits.push((sql.tokens[i].a, sql.tokens[i].b, said));
            }
            i += 1;
        }
        sql.replace(edits)
    }

    /// The keys of a table that somebody has promised, there or for a model that is made from it.
    fn known_keys(&self, t: usize) -> Vec<Vec<usize>> {
        let table = &self.space.tables[t];
        let own = table.rules.iter().filter_map(|r| match r {
            Rule::Unique(key, _) => Some(key.clone()),
            Rule::History { key, from, .. } => Some([key.as_slice(), &[*from]].concat()),
            _ => None,
        });
        own.chain(self.keys_on_the_way(t, 2)).collect()
    }

    /// The columns by which an incremental model finds its rows again, if all of them come from this table.
    fn own_key(&self, t: usize) -> Option<&Vec<usize>> {
        self.taken.get(t).filter(|key| !self.key.is_empty() && !key.is_empty())
    }

    /// The columns of a table of which a model before this one promises that they tell its own rows apart, if they are so many.
    fn keys_on_the_way(&self, t: usize, least: usize) -> Vec<Vec<usize>> {
        let keys = self.project.tests.iter().filter_map(|test| match &test.promise {
            Some(Promise::Unique { columns, .. })
                if columns.len() >= least && test.node.is_some_and(|n| n != self.model && self.views.contains(&n)) =>
            {
                let from = |c: &String| self.origin.column(test.node?, c)?.copy.iter().find(|c| c.0 == t).map(|c| c.1);
                columns.iter().map(from).collect::<Option<Vec<usize>>>()
            }
            _ => None,
        });
        keys.collect()
    }

    pub fn broken(&self, world: u32) -> Broken {
        let broken = |guess: &Guess| match &guess.worlds {
            Some(worlds) => worlds.contains(&world),
            None => self.space.breaks(&self.space.states[world as usize], guess.table, &guess.rule),
        };
        bits(self.guesses.iter().enumerate().filter(|(_, guess)| broken(guess)).map(|(i, _)| i))
    }

    /// The fewest promises that would prevent every failure, without ruling out much else. If there are failures in which every promise
    /// is kept that somebody could make, then which.
    pub fn cover(&self, bad: &[Broken], good: &[Broken], fits: &dyn Fn(&Guess) -> bool) -> Result<Vec<Need>, Vec<usize>> {
        let waste: Vec<usize> = (0..self.guesses.len()).map(|g| good.iter().filter(|b| has(b, g)).count()).collect();
        let fit: Vec<usize> = (0..self.guesses.len()).filter(|g| fits(&self.guesses[*g])).collect();
        // the best one beside those that are chosen, for what is left, and whether it is enough
        let next = |chosen: &[usize], left: &[usize]| {
            // where nearly everything goes wrong, the few that do not count as much as all the others
            let rare = (left.len() as f64 / good.len().max(1) as f64).max(1.0);
            let score = |g: usize| {
                let (hits, trust) = (left.iter().filter(|i| has(&bad[**i], g)).count() as f64, self.guesses[g].trust);
                let share = hits / left.len() as f64;
                (share == 1.0 && trust > 0.5, trust * share.sqrt() * hits / (hits + waste[g] as f64 * rare).max(1.0))
            };
            let sane = |g: &usize| !self.absurd(&[chosen, &[*g]].concat());
            let scores = fit.iter().copied().filter(sane).map(|g| (score(g), g)).filter(|(score, _)| score.1 > 0.0);
            let best = scores.max_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)).then(b.1.cmp(&a.1)));
            best.map(|((enough, _), g)| (enough, g))
        };
        let mut left: Vec<usize> = (0..bad.len()).collect();
        let mut chosen: Vec<usize> = vec![];
        while !left.is_empty() {
            let Some((_, best)) = next(&chosen, &left) else { return Err(left) };
            chosen.push(best);
            left.retain(|i| !has(&bad[*i], best));
        }
        // an early choice may be of no use beside the later ones
        for g in chosen.clone() {
            let rest: Vec<usize> = chosen.iter().copied().filter(|c| *c != g).collect();
            if bad.iter().all(|b| rest.iter().any(|c| has(b, *c))) {
                chosen = rest;
            }
        }
        // or ask for more than it has to
        for i in 0..if chosen.len() > 1 { chosen.len() } else { 0 } {
            let mut rest = chosen.clone();
            rest.remove(i);
            let left: Vec<usize> = (0..bad.len()).filter(|b| !rest.iter().any(|c| has(&bad[*b], *c))).collect();
            if let Some((true, best)) = next(&rest, &left) {
                chosen[i] = best;
            }
        }
        // two that everybody knows are better than one that rules out much more than it has to
        let limit = |g: &usize| matches!(self.guesses[*g].rule, Rule::Compared(..));
        let known: Vec<usize> = fit.iter().copied().filter(|g| self.guesses[*g].trust >= 0.9).filter(|g| !limit(g)).collect();
        let mut best = self.worth(&chosen, bad, good);
        for (i, a) in known.iter().enumerate() {
            let left: Vec<&Broken> = bad.iter().filter(|b| !has(b, *a)).collect();
            for b in known[i + 1..].iter().filter(|b| !left.is_empty() && left.iter().all(|one| has(one, **b))) {
                let pair = [*a, *b];
                let worth = self.worth(&pair, bad, good);
                if worth > best && !self.absurd(&pair) {
                    (chosen, best) = (pair.to_vec(), worth);
                }
            }
        }
        Ok(chosen.iter().map(|g| self.named(self.guesses[*g].table, &self.guesses[*g].rule)).collect())
    }

    /// How good a reason some promises are: how likely somebody is to make them, and how much they rule out that did no harm.
    pub fn worth(&self, all: &[usize], bad: &[Broken], good: &[Broken]) -> f64 {
        let trust: f64 = all.iter().map(|g| self.guesses[*g].trust).product();
        let waste = good.iter().filter(|b| all.iter().any(|g| has(b, *g))).count() as f64;
        let (hits, more) = (bad.len() as f64, 0.8f64.powi(all.len() as i32 - 1));
        more * trust * hits / (hits + waste * (hits / good.len().max(1) as f64).max(1.0))
    }

    /// Which of the guesses are these?
    pub fn chosen(&self, needs: &[Need]) -> Vec<usize> {
        let one = |g: &usize| needs.contains(&self.named(self.guesses[*g].table, &self.guesses[*g].rule));
        (0..self.guesses.len()).filter(one).collect()
    }

    /// Would the promises that prevent the old failures prevent the new ones as well? What went wrong whatever is promised is no worse now.
    pub fn same_reasons(&self, old: &[Broken], good: &[Broken], new: &[Broken]) -> bool {
        self.cover(old, good, &|_| true).map_or(true, |needs| {
            let chosen = self.chosen(&needs);
            new.iter().all(|b| chosen.iter().any(|g| has(b, *g)))
        })
    }

    /// Promises that make sense one by one can say together that a part of a known key is a key by itself, and whoever wrote down the
    /// longer key knows better. Or that there is only one row where a model adds up many. Or that a column has only one value.
    pub fn absurd(&self, chosen: &[usize]) -> bool {
        let limits = chosen.iter().map(|g| &self.guesses[*g]).filter_map(|g| {
            if let Rule::Compared(c, sign, other) = &g.rule { Some((g.table, *c, sign.starts_with('<'), other)) } else { None }
        });
        let limits: Vec<(usize, usize, bool, &Result<usize, String>)> = limits.collect();
        let meet = |up: &Result<usize, String>, low: &Result<usize, String>| match (up, low) {
            (Err(up), Err(low)) => moment(up).zip(moment(low)).is_some_and(|(up, low)| up <= low),
            _ => up == low,
        };
        if limits.iter().any(|up| up.2 && limits.iter().any(|low| !low.2 && (up.0, up.1) == (low.0, low.1) && meet(up.3, low.3)))
        {
            return true;
        }
        self.space.tables.iter().enumerate().any(|(t, table)| {
            let asked: Vec<&Rule> = chosen.iter().map(|g| &self.guesses[*g]).filter(|g| g.table == t).map(|g| &g.rule).collect();
            let keys = self.known_keys(t);
            // a model on the way may leave one row for each value of a column, and then that is the key of what is added up
            let left = self.keys_on_the_way(t, 1);
            let unique = |mut known: Vec<usize>, asked: &[&Rule]| {
                let rules: Vec<&Rule> = table.rules.iter().chain(asked.iter().copied()).collect();
                for _ in &rules {
                    let told = |r: &&Rule| match r {
                        Rule::Fixed(by, column) => by.iter().all(|c| known.contains(c)).then_some(*column),
                        _ => None,
                    };
                    let told: Vec<usize> = rules.iter().filter_map(told).collect();
                    known.extend(told);
                }
                let made = rules.iter().filter_map(|r| if let Rule::Unique(key, _) = r { Some(key) } else { None });
                made.chain(&keys).chain(&left).any(|key| key.iter().all(|c| known.contains(c)))
            };
            // what is so without them is not their fault
            let told = |key: Vec<usize>| unique(key.clone(), &asked) && !unique(key, &[]);
            let short = |key: &Vec<usize>| key.iter().any(|gone| told(key.iter().copied().filter(|c| c != gone).collect()));
            keys.iter().chain(self.own_key(t)).filter(|key| key.len() > 1).any(short)
                || self.often.iter().filter(|o| o.0 == t).any(|o| told(o.1.clone()))
        })
    }

    pub fn named(&self, t: usize, rule: &Rule) -> Need {
        let name = |t: usize, c: usize| self.space.tables[t].columns[c].name.clone();
        let promise = match rule {
            Rule::NotNull(c) => Promise::NotNull { column: name(t, *c) },
            Rule::Unique(k, nulls) => {
                let never = |c: &usize| self.space.tables[t].columns[*c].pool.iter().all(Option::is_some);
                Promise::Unique {
                    columns: k.iter().map(|c| name(t, *c)).collect(),
                    nulls: *nulls || k.len() > 1 && k.iter().all(never),
                }
            }
            Rule::Known(c, values) => Promise::Accepted { column: name(t, *c), values: values.clone() },
            Rule::Never(c, values) => Promise::Never { column: name(t, *c), values: values.clone() },
            Rule::Related(pairs, o) => Promise::Related {
                columns: pairs
                    .iter()
                    .map(|p| {
                        let link = p.by.map(|l| &self.values.links[l]).filter(|l| !l.number);
                        link.map_or_else(|| name(t, p.here), |l| self.readable(&l.how))
                    })
                    .collect(),
                to: self.space.tables[*o].node,
                fields: pairs.iter().map(|p| name(*o, p.there)).collect(),
            },
            Rule::Fixed(by, column) => Promise::Fixed { by: by.iter().map(|c| name(t, *c)).collect(), column: name(t, *column) },
            Rule::Compared(c, sign, other) => {
                Promise::Compared { column: name(t, *c), sign, other: other.as_ref().map_or_else(String::clone, |o| name(t, *o)) }
            }
            Rule::Joined { other, on, once } => {
                let to = fixed(&(*other, 0)).unwrap_or_else(|| self.space.tables[*other].node);
                let on: Vec<String> = on.iter().map(|i| self.conditions[*i].clone()).collect();
                let there = |c: &usize| match fixed(&(*other, 0)) {
                    Some(node) => self.always[&node][*c].clone(),
                    None => name(*other, *c),
                };
                let once = once.as_ref().map(|same| same.iter().map(there).collect());
                Promise::Joined { to, on: self.readable(&on.join(" and ")), once }
            }
            Rule::Listed { what, other, with } => {
                let [what, with] = [what, with].map(|i| self.readable(&self.conditions[*i]));
                Promise::Related { columns: vec![what], to: fixed(&(*other, 0)).unwrap(), fields: vec![with] }
            }
            Rule::Distinct(what) => {
                let mut columns: Vec<String> = vec![];
                for text in what.iter().map(|i| self.readable(&self.conditions[*i])) {
                    if !columns.contains(&text) {
                        columns.push(text);
                    }
                }
                Promise::Unique { columns, nulls: true }
            }
            Rule::Apart { what, other, with } => {
                let all = |list: &[usize]| list.iter().map(|i| self.readable(&self.conditions[*i])).collect();
                Promise::Apart { columns: all(what), from: self.space.tables[*other].node, fields: all(with) }
            }
            Rule::Gives { what, test } => {
                let columns = self.columns_in(&self.conditions[*what]).into_iter().filter(|c| c.0 == t);
                let asked = test.and_then(|t| self.project.tests[t].promise.as_ref());
                Promise::Gives {
                    columns: columns.map(|c| name(t, c.1)).collect(),
                    what: match asked {
                        Some(Promise::Accepted { values, .. }) => format!("one of {}", values.join(", ")),
                        Some(Promise::NotNull { column }) => {
                            format!("a{} {column}", if column.starts_with(['a', 'e', 'i', 'o']) { "n" } else { "" })
                        }
                        _ => "a key".into(),
                    },
                    how: self.readable(&self.conditions[*what]),
                    values: if let Some(Promise::Accepted { values, .. }) = asked { values.clone() } else { vec![] },
                }
            }
            Rule::Short(what) => {
                Promise::Compared { column: self.readable(&self.conditions[*what]), sign: "<=", other: "1".into() }
            }
            Rule::Filled => Promise::Filled,
            Rule::History { .. } => unreachable!("dbt keeps this one, so nobody has to promise it"),
        };
        (self.space.tables[t].node, promise)
    }
}

/// Is a table joined to another one by something like `sold_at >= valid_from`?
fn ranged(clause: &[Term], table: usize) -> bool {
    clause.iter().any(|term| {
        let more =
            |e: &Tree| ["GREATERTHAN", "LESSTHAN", "BETWEEN"].iter().any(|k| e["type"].as_str().is_some_and(|t| t.contains(k)));
        term.sql.iter().any(more) && term.from.iter().any(|c| c.0 == table) && term.from.iter().any(|c| c.0 != table)
    })
}

/// The column that a name in an expression stands for.
fn place(name: &str) -> Option<Col> {
    let (t, c) = name.strip_prefix("_sin_")?.split_once('_')?;
    Some((t.parse().ok()?, c.parse().ok()?))
}

/// A hash tells apart what its argument tells apart, and people can read the argument.
fn unhashed(e: &Tree) -> &Tree {
    let name = e["function_name"].as_str().unwrap_or_default();
    match e["arguments"].list() {
        [one] if ["md5", "hash", "sha1", "sha256", "md5_number"].contains(&name) => unhashed(&one["expression"]),
        _ => e,
    }
}
