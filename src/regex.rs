//! Texts that a regular expression finds. This reads the common part of the language, and DuckDB says which of the texts really fit.
use std::iter::Peekable;
use std::str::Chars;

/// What a set of characters is filled with: the ordinary ones first.
const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ -_.,:;/@#%&+=*!?()[]{}<>|'\"\\~^$`";

struct Reader<'a> {
    rest: Peekable<Chars<'a>>,
    sets: usize, // so many sets were read, and each of them gets characters of its own
}

/// A few texts that fit, one for each alternative.
pub fn fitting(pattern: &str) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for text in (Reader { rest: pattern.chars().peekable(), sets: 0 }).either() {
        if !text.is_empty() && !all.contains(&text) {
            all.push(text);
        }
    }
    all.truncate(8);
    all
}

fn belongs(c: char, class: char) -> bool {
    match class {
        'd' => c.is_ascii_digit(),
        'w' => c.is_ascii_alphanumeric() || c == '_',
        's' => c == ' ',
        'D' | 'W' | 'S' => !belongs(c, class.to_ascii_lowercase()),
        _ => c == class,
    }
}

impl Reader<'_> {
    /// `a|b`, up to a closing bracket or the end.
    fn either(&mut self) -> Vec<String> {
        let mut all = self.row();
        while self.rest.next_if_eq(&'|').is_some() {
            all.extend(self.row());
        }
        all
    }

    /// One thing after the other. The first text takes the first choice everywhere, the second one the second, and so on.
    fn row(&mut self) -> Vec<String> {
        let mut parts: Vec<Vec<String>> = vec![];
        while let Some(c) = self.rest.next_if(|c| !['|', ')'].contains(c)) {
            let mut part = match c {
                '(' => self.group(),
                '[' => self.set(),
                '\\' => self.escaped(),
                '.' => self.one(|_| true),
                '^' | '$' => vec![String::new()],
                c => vec![c.to_string()],
            };
            if self.rest.next_if(|c| ['?', '*'].contains(c)).is_some() {
                part.push(String::new());
            } else if self.rest.next_if_eq(&'{').is_some() {
                // `{2}`, `{2,}` or `{2,5}`
                let mut number = || {
                    let digits: String = std::iter::from_fn(|| self.rest.next_if(char::is_ascii_digit)).collect();
                    digits.parse::<usize>().ok().map(|n| n.min(40))
                };
                let least = number().unwrap_or(0);
                let more = self.rest.next_if_eq(&',').is_some();
                let mut number = || {
                    let digits: String = std::iter::from_fn(|| self.rest.next_if(char::is_ascii_digit)).collect();
                    digits.parse::<usize>().ok().map(|n| n.min(40))
                };
                let most = if more { number().unwrap_or(least + 1).min(least + 3) } else { least };
                while self.rest.next().is_some_and(|c| c != '}') {}
                part = (least..=most).flat_map(|n| part.iter().map(move |p| p.repeat(n))).collect();
            } else {
                self.rest.next_if_eq(&'+');
            }
            self.rest.next_if_eq(&'?'); // as few of them as possible
            parts.push(part);
        }
        let ways = parts.iter().map(Vec::len).max().unwrap_or(1);
        (0..ways).map(|way| parts.iter().map(|p| p[way % p.len()].as_str()).collect()).collect()
    }

    /// `(…)`, `(?:…)`, `(?<name>…)` and `(?i)`.
    fn group(&mut self) -> Vec<String> {
        if self.rest.next_if_eq(&'?').is_some() {
            let named = self.rest.next_if(|c| ['P', '<'].contains(c)).is_some();
            while let Some(c) = self.rest.next_if(|c| *c != ')') {
                if c == if named { '>' } else { ':' } {
                    break;
                }
            }
        }
        let inside = self.either();
        self.rest.next_if_eq(&')');
        inside
    }

    /// `[a-z_]`, `[^/]` and `[[:alpha:]]`.
    fn set(&mut self) -> Vec<String> {
        let other = self.rest.next_if_eq(&'^').is_some();
        let mut inside: Vec<char> = vec![];
        while let Some(c) = self.rest.next_if(|c| *c != ']' || inside.is_empty()) {
            if c == '\\' {
                let class = self.rest.next().unwrap_or('\\');
                inside.extend(LETTERS.chars().filter(|l| belongs(*l, class)));
            } else if c == '[' && self.rest.next_if_eq(&':').is_some() {
                let class: String = std::iter::from_fn(|| self.rest.next_if(|c| *c != ']')).collect();
                self.rest.next();
                let of = |l: &char| match class.trim_end_matches(':') {
                    "digit" => l.is_ascii_digit(),
                    "alpha" => l.is_ascii_alphabetic(),
                    "alnum" => l.is_ascii_alphanumeric(),
                    "lower" => l.is_ascii_lowercase(),
                    "upper" => l.is_ascii_uppercase(),
                    "punct" => l.is_ascii_punctuation(),
                    _ => *l == ' ',
                };
                inside.extend(LETTERS.chars().filter(of));
            } else if c == '-' && self.rest.peek().is_some_and(|c| *c != ']') && !inside.is_empty() {
                inside.extend(inside.last().copied().unwrap()..=self.rest.next().unwrap());
            } else {
                inside.push(c);
            }
        }
        self.rest.next();
        if other || LETTERS.chars().any(|l| inside.contains(&l)) {
            self.one(|l| inside.contains(&l) != other)
        } else {
            vec![inside.first().map(char::to_string).unwrap_or_default()]
        }
    }

    fn escaped(&mut self) -> Vec<String> {
        match self.rest.next() {
            Some(class @ ('d' | 'D' | 'w' | 'W' | 's' | 'S')) => self.one(|l| belongs(l, class)),
            Some('n') => vec!["\n".into()],
            Some('t') => vec!["\t".into()],
            Some(c) if c.is_ascii_alphanumeric() => vec![String::new()], // the edge of a word and the like
            Some(c) => vec![c.to_string()],
            None => vec![String::new()],
        }
    }

    /// Two of the characters that fit.
    fn one(&mut self, fits: impl Fn(char) -> bool) -> Vec<String> {
        let all: Vec<char> = LETTERS.chars().filter(|l| fits(*l)).collect();
        self.sets += 1;
        if all.is_empty() {
            vec![String::new()]
        } else {
            [self.sets - 1, self.sets].map(|i| all[i % all.len()].to_string()).to_vec()
        }
    }
}
