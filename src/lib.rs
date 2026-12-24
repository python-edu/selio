//! Shared search primitives. No platform or UI dependencies.

pub mod pass;
pub mod clipboard;
pub mod files;
pub mod config;
#[cfg(feature = "password-edit")]
pub mod generator;
pub mod file_search;
/// Lower ranks are better. Empty queries match every candidate.
pub fn match_rank(query: &str, candidate: &str, case_sensitive: bool) -> Option<u8> {
    let rank = query.split_whitespace().try_fold(0, |rank, term| {
        single_rank(term, candidate, case_sensitive).map(|next| rank.max(next))
    })?;
    if query.split_whitespace().count() < 2 { return Some(rank); }
    let terms: Vec<String> = query.split_whitespace().map(|t| if case_sensitive { t.to_owned() } else { t.to_lowercase() }).collect();
    let folded = if case_sensitive { candidate.to_owned() } else { candidate.to_lowercase() };
    let leaf = folded.rsplit(['/', '\\']).next().unwrap_or(&folded);
    // Longest terms first: prefer separate occurrences rather than reusing a prefix.
    let mut terms = terms;
    terms.sort_by_key(|t| (std::cmp::Reverse(t.len()), t.clone()));
    let mut used = Vec::<std::ops::Range<usize>>::new();
    for term in &terms {
        if let Some(start) = folded.char_indices().map(|(i, _)| i).find(|&i| folded[i..].starts_with(term) && used.iter().all(|r| i + term.len() <= r.start || i >= r.end)) {
            used.push(start..start + term.len());
        } else { return Some(rank + 8); }
    }
    Some(rank + if terms.iter().any(|t| leaf.contains(t)) { 0 } else { 4 })
}

fn single_rank(query: &str, candidate: &str, case_sensitive: bool) -> Option<u8> {
    let (query, candidate) = if case_sensitive {
        (query.to_owned(), candidate.to_owned())
    } else {
        (query.to_lowercase(), candidate.to_lowercase())
    };
    if query.is_empty() || candidate == query {
        return Some(0);
    }
    if candidate.starts_with(&query) {
        return Some(1);
    }
    let mut found = false;
    for (index, _) in candidate.char_indices().filter(|(index, _)| candidate[*index..].starts_with(&query)) {
        found = true;
        if candidate[..index].chars().next_back().is_some_and(|c| !c.is_alphanumeric()) {
            return Some(2);
        }
    }
    found.then_some(3)
}

/// Original UTF-8 byte ranges of all matching fragments, merged when overlapping.
pub fn match_ranges(query: &str, candidate: &str, case_sensitive: bool) -> Vec<std::ops::Range<usize>> {
    let mut folded = String::new();
    let mut positions = Vec::new();
    for (start, ch) in candidate.char_indices() {
        let part = if case_sensitive { ch.to_string() } else { ch.to_lowercase().collect() };
        positions.extend(std::iter::repeat((start, start + ch.len_utf8())).take(part.len()));
        folded.push_str(&part);
    }
    let mut ranges = Vec::new();
    for term in query.split_whitespace() {
        let term = if case_sensitive { term.to_owned() } else { term.to_lowercase() };
        for (start, _) in folded.char_indices() {
            if folded[start..].starts_with(&term) {
                ranges.push(positions[start].0..positions[start + term.len() - 1].1);
            }
        }
    }
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut() {
            if range.start <= last.end { last.end = last.end.max(range.end); continue; }
        }
        merged.push(range);
    }
    merged
}

/// Compare ASCII digit runs numerically without integer conversion or overflow.
/// Leading zeros are ignored for numeric comparison; original text breaks ties.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut x, mut y) = (a.as_bytes(), b.as_bytes());
    while !x.is_empty() && !y.is_empty() {
        let order = if x[0].is_ascii_digit() && y[0].is_ascii_digit() {
            let nx = x.iter().take_while(|c| c.is_ascii_digit()).count();
            let ny = y.iter().take_while(|c| c.is_ascii_digit()).count();
            let dx = &x[..nx];
            let dy = &y[..ny];
            let dx = &dx[dx.iter().take_while(|&&c| c == b'0').count()..];
            let dy = &dy[dy.iter().take_while(|&&c| c == b'0').count()..];
            x = &x[nx..];
            y = &y[ny..];
            dx.len().cmp(&dy.len()).then_with(|| dx.cmp(dy))
        } else {
            let order = x[0].cmp(&y[0]);
            x = &x[1..];
            y = &y[1..];
            order
        };
        if order != Ordering::Equal { return order; }
    }
    x.len().cmp(&y.len()).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort() {
        let mut rows = ["shop10/user", "shop2/user", "shop01/user", "shop1/user", "shop0/user"];
        rows.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(rows, ["shop0/user", "shop01/user", "shop1/user", "shop2/user", "shop10/user"]);
        assert!(natural_cmp("x999999999999999999999", "x1000000000000000000000").is_lt());
        assert!(natural_cmp("ż2", "ż10").is_lt());
        assert!(natural_cmp("a01/z", "a1/a").is_gt());
    }

    #[test]
    fn multiple_terms() {
        let entry = "private/sklep_abc/user";
        assert_eq!(match_rank("user abc", entry, false), Some(2));
        assert_eq!(match_rank("ABC user private", entry, false), Some(2));
        assert_eq!(match_rank("user github", entry, false), None);
        assert_eq!(match_rank("  user   abc ", entry, false), Some(2));
        assert_eq!(match_rank("   ", entry, false), Some(0));
        assert_eq!(match_rank("USER abc", entry, true), None);
    }

    #[test]
    fn distinct_path_terms() {
        for query in ["githu git", "git githu"] {
            assert!(match_rank(query, "old/github/git_intro", false) < match_rank(query, "old/github", false));
            assert!(match_rank(query, "old/github/git_intro", false) < match_rank(query, "old/github/git_intro/other", false));
        }
    }

    #[test]
    fn highlights() {
        assert_eq!(match_ranges("user abc", "private/sklep_abc/user", false), vec![14..17, 18..22]);
        assert_eq!(match_ranges("żółć", "x/ŻÓŁĆ", false), vec![2..10]);
        assert_eq!(match_ranges("ana", "banana", false), vec![1..6]);
        assert_eq!(match_ranges("i", "İ", false), vec![0..2]);
    }

    #[test]
    fn ranking() {
        assert_eq!(match_rank("git", "git", false), Some(0));
        assert_eq!(match_rank("git", "GitHub", false), Some(1));
        assert_eq!(match_rank("git", "work/git", false), Some(2));
        assert_eq!(match_rank("git", "digital", false), Some(3));
        assert_eq!(match_rank("git", "mail", false), None);
    }

    #[test]
    fn case_and_unicode() {
        assert_eq!(match_rank("Git", "git", true), None);
        assert_eq!(match_rank("żółć", "ŻÓŁĆ", false), Some(0));
        assert_eq!(match_rank("", "anything", false), Some(0));
    }
}
