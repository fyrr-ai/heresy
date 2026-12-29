//! Does a name fit a pattern? Only for `columns('^price_')` and `* except('_raw$')`, which speak of names and not of data.

/// Nothing if the pattern has more in it than letters, `|`, `^` and `$`.
pub fn fits(pattern: &str, name: &str) -> Option<bool> {
    let mut found = false;
    for one in pattern.split('|') {
        let (start, one) = one.strip_prefix('^').map_or((false, one), |rest| (true, rest));
        let (end, one) = one.strip_suffix('$').map_or((false, one), |rest| (true, rest));
        if !one.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return None;
        }
        found |= match (start, end) {
            (true, true) => name == one,
            (true, false) => name.starts_with(one),
            (false, true) => name.ends_with(one),
            _ => name.contains(one),
        };
    }
    Some(found)
}
