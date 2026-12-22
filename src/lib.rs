//! Shared search primitives. No platform or UI dependencies.

pub mod pass;
/// Lower ranks are better. Empty queries match every candidate.
pub fn match_rank(query: &str, candidate: &str, case_sensitive: bool) -> Option<u8> {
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
    for (index, _) in candidate.match_indices(&query) {
        found = true;
        if candidate[..index].chars().next_back().is_some_and(|c| !c.is_alphanumeric()) {
            return Some(2);
        }
    }
    found.then_some(3)
}

#[cfg(test)]
mod tests {
    use super::*;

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
