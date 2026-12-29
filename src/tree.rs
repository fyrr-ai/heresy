//! SQL as DuckDB's parser writes it. Long expressions have many parts in common. Each part is there only once, so that a copy costs nothing.
use serde_json::{Number, Value};
use std::collections::HashSet;
use std::fmt::{Display, Formatter, Result};
use std::ops::Index;
use std::rc::Rc;
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tree {
    Nothing,
    Flag(bool),
    Number(Number),
    Text(Rc<str>),
    List(Rc<[Tree]>),
    Map(Rc<[(&'static str, Tree)]>),
    Hole(usize), // the place of a part that is somewhere else
}

impl Tree {
    /// An expression: its class, its type, and what else there is to say about it.
    pub fn node<const N: usize>(class: &str, kind: &str, parts: [(&'static str, Tree); N]) -> Tree {
        Tree::Map([("class", class.into()), ("type", kind.into())].into_iter().chain(parts).collect())
    }

    pub fn map<const N: usize>(parts: [(&'static str, Tree); N]) -> Tree {
        Tree::Map(Rc::new(parts))
    }

    /// What it is made of, each part with its name. In a list they have none.
    pub fn parts(&self) -> impl Iterator<Item = (&'static str, &Tree)> {
        let named: &[(&'static str, Tree)] = if let Tree::Map(all) = self { all } else { &[] };
        named.iter().map(|(name, part)| (*name, part)).chain(self.list().iter().map(|part| ("", part)))
    }

    pub fn list(&self) -> &[Tree] {
        if let Tree::List(all) = self { all } else { &[] }
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Tree::Text(text) = self { Some(text) } else { None }
    }

    pub fn as_usize(&self) -> Option<usize> {
        if let Tree::Number(n) = self { n.as_u64()?.try_into().ok() } else { None }
    }

    pub fn is_null(&self) -> bool {
        *self == Tree::Nothing
    }
}

/// The names of the parts. The parser has about a hundred of them, so they stay for good.
fn name(text: &str) -> &'static str {
    static ALL: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Mutex::default);
    let mut all = ALL.lock().unwrap();
    all.get(text).copied().unwrap_or_else(|| {
        let new: &'static str = Box::leak(text.into());
        all.insert(new);
        new
    })
}

impl From<Value> for Tree {
    fn from(value: Value) -> Tree {
        match value {
            Value::Null => Tree::Nothing,
            Value::Bool(flag) => Tree::Flag(flag),
            Value::Number(n) => Tree::Number(n),
            Value::String(text) => Tree::Text(text.into()),
            Value::Array(all) => all.into_iter().map(Tree::from).collect(),
            Value::Object(map) => Tree::Map(map.into_iter().map(|(key, part)| (name(&key), part.into())).collect()),
        }
    }
}

impl From<&str> for Tree {
    fn from(text: &str) -> Tree {
        Tree::Text(text.into())
    }
}

impl FromIterator<Tree> for Tree {
    fn from_iter<I: IntoIterator<Item = Tree>>(all: I) -> Tree {
        Tree::List(all.into_iter().collect())
    }
}

impl Index<&str> for Tree {
    type Output = Tree;

    /// The part with this name, or `Nothing`.
    fn index(&self, name: &str) -> &Tree {
        let named: &[(&'static str, Tree)] = if let Tree::Map(all) = self { all } else { &[] };
        named.iter().find(|(own, _)| *own == name).map_or(&Tree::Nothing, |(_, part)| part)
    }
}

impl Index<usize> for Tree {
    type Output = Tree;

    fn index(&self, i: usize) -> &Tree {
        self.list().get(i).unwrap_or(&Tree::Nothing)
    }
}

impl PartialEq<str> for Tree {
    fn eq(&self, text: &str) -> bool {
        self.as_str() == Some(text)
    }
}

impl PartialEq<&str> for Tree {
    fn eq(&self, text: &&str) -> bool {
        self.as_str() == Some(text)
    }
}

impl PartialEq<bool> for Tree {
    fn eq(&self, flag: &bool) -> bool {
        matches!(self, Tree::Flag(own) if own == flag)
    }
}

/// As JSON, which is what DuckDB makes SQL of.
impl Display for Tree {
    fn fmt(&self, f: &mut Formatter) -> Result {
        let comma = |i: usize| if i > 0 { "," } else { "" };
        match self {
            Tree::Nothing | Tree::Hole(_) => f.write_str("null"),
            Tree::Flag(flag) => flag.fmt(f),
            Tree::Number(n) => n.fmt(f),
            Tree::Text(text) => Value::from(&**text).fmt(f),
            Tree::List(all) => {
                f.write_str("[")?;
                all.iter().enumerate().try_for_each(|(i, part)| write!(f, "{}{part}", comma(i)))?;
                f.write_str("]")
            }
            Tree::Map(all) => {
                f.write_str("{")?;
                all.iter().enumerate().try_for_each(|(i, (name, part))| write!(f, "{}\"{name}\":{part}", comma(i)))?;
                f.write_str("}")
            }
        }
    }
}
