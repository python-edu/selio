//! Shared search policy for Files, Passwords, Applications and Windows. Control lists stay literal.
pub use rust_common_search::{CandidateCorpus, Mode, Profile, Query, Settings};
use std::io;

/// Read the common TOML section with context-specific defaults.
pub fn settings(text: &str, profile: Profile) -> io::Result<Settings> {
    let mut defaults = Settings::preset(profile);
    // Keep selector lists broadly accessible; Files retains its 1000-row cap.
    if profile == Profile::Selector { defaults.limit = Settings::MAX_LIMIT; }
    Settings::from_toml(text, defaults).map_err(|_| io::Error::other("Invalid [search] configuration"))
}

/// An empty query always browses the complete list, including in Typo mode.
pub fn compile(text: &str, mut settings: Settings) -> Result<Query, String> {
    if text.trim().is_empty() { settings.mode = Mode::Substring; return Query::new("", settings); }
    Query::new(text, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn smart_default_and_explicit_modes() {
        let defaults = settings("", Profile::Files).unwrap();
        assert_eq!(defaults.mode, Mode::Smart);
        let q = compile("cfg", defaults).unwrap();
        assert!(q.rank("config.toml").is_some());
        assert!(q.match_ranges("config.toml").is_some());
        for (name, mode) in [("smart", Mode::Smart), ("exact", Mode::Exact),
            ("prefix", Mode::Prefix), ("substring", Mode::Substring), ("terms", Mode::Terms),
            ("fuzzy", Mode::Fuzzy), ("regex", Mode::Regex), ("typo", Mode::Typo)] {
            let config = settings(&format!("[search]\nmode = '{name}'"), Profile::Files).unwrap();
            assert_eq!(config.mode, mode);
            assert!(compile("", config).unwrap().rank("any.txt").is_some());
        }
        let terms = settings("[search]\nmode = 'terms'", Profile::Files).unwrap();
        assert!(compile("cfg", terms).unwrap().rank("config.toml").is_none());
        let regex = settings("[search]\nmode = 'regex'", Profile::Files).unwrap();
        assert!(compile("[", regex).is_err());
        let result = compile(r"\.py$", regex).unwrap()
            .search(["main.py", "main.py.bak"], &AtomicBool::new(false)).unwrap();
        assert_eq!(result.total_matches, 1);
        assert_eq!(result.hits[0].index, 0);
        assert!(settings("[search]\nmode = 'invalid'", Profile::Files).is_err());
    }
}
