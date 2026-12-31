//! Shared search primitives. No platform or UI dependencies.

pub mod pass;
pub mod clipboard;
pub mod files;
pub mod applications;
pub mod windows;
pub mod config;
#[cfg(feature = "password-edit")]
pub mod generator;
pub mod file_search;
pub mod pick_sources;
pub mod network;
pub mod search;
// Preserve Selio's public compatibility API and its established AND-term,
// overlapping fragment highlighting and case-sensitive natural ordering.
pub use rust_common_matching::path_terms::{match_rank, match_ranges, natural_cmp, Query as PathQuery};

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
    fn legacy_query_is_not_smart_or_fuzzy() {
        assert_eq!(match_rank("*.py", "main.py", false), None);
        assert_eq!(match_rank("^main", "main.py", false), None);
        assert_eq!(match_rank("my-share", "my_share", false), None);
        assert_eq!(match_rank("githu git", "github", false), Some(9));
        assert_eq!(match_ranges("alpha missing", "alpha", false), vec![0..5]);
        assert!(natural_cmp("A2", "a1").is_lt());
        assert!(natural_cmp("x01", "x1").is_lt());
        let compiled = PathQuery::new("GIT alpha", false);
        assert_eq!(compiled.rank("old/Git/alpha2.py"), Some(2));
        assert_eq!(compiled.rank("old/Git/beta.py"), None);
    }

    #[test]
    fn case_and_unicode() {
        assert_eq!(match_rank("Git", "git", true), None);
        assert_eq!(match_rank("żółć", "ŻÓŁĆ", false), Some(0));
        assert_eq!(match_rank("", "anything", false), Some(0));
    }
}
