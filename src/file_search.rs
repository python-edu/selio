//! Background discovery and shared search. GUI reads only bounded snapshots.
use std::{path::PathBuf, sync::{Arc, Mutex, Condvar, mpsc, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant, SystemTime}};
use crate::{files::EntryKind, search::{CandidateCorpus, Query, Settings}};

const BATCH: usize = 4096;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadDate { pub time: SystemTime, pub created: bool }

#[derive(Clone, Default)]
pub struct Snapshot {
    pub generation: u64, pub rows: Vec<(String, PathBuf, EntryKind)>,
    // Empty outside Downloads; otherwise one timestamp per displayed row.
    pub dates: Vec<Option<DownloadDate>>,
    pub count: usize, pub busy: bool, pub error: String,
}
#[derive(Default)]
struct Shared {
    query: String, generation: u64, snapshot: Option<Snapshot>, closed: bool,
    cancel: Arc<AtomicBool>,
}
type State = Arc<(Mutex<Shared>, Condvar)>;
pub struct Search { state: State, scan_cancel: Arc<AtomicBool> }
impl Search {
    pub fn start(root: PathBuf, settings: Settings) -> Self {
        Self::start_scan(root, settings, false)
    }
    pub fn start_downloads(root: PathBuf, settings: Settings) -> Self {
        Self::start_scan(root, settings, true)
    }
    fn start_scan(root: PathBuf, settings: Settings, newest_first: bool) -> Self {
        let state = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let scan_cancel = Arc::new(AtomicBool::new(false));
        let shared = state.clone();
        let token = scan_cancel.clone();
        thread::spawn(move || run(root, settings, shared, token, newest_first));
        Self { state, scan_cancel }
    }
    pub fn start_recent(settings: Settings) -> Self {
        let state = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let scan_cancel = Arc::new(AtomicBool::new(false));
        let shared = state.clone();
        let token = scan_cancel.clone();
        thread::spawn(move || run_recent(settings, shared, token));
        Self { state, scan_cancel }
    }
    pub fn query(&self, query: &str) -> u64 {
        let mut s = self.state.0.lock().unwrap();
        s.cancel.store(true, Ordering::Relaxed);
        s.cancel = Arc::new(AtomicBool::new(false));
        s.query = query.to_owned(); s.generation += 1; s.snapshot = None;
        self.state.1.notify_one(); s.generation
    }
    pub fn take(&self) -> Option<Snapshot> { self.state.0.lock().unwrap().snapshot.take() }
}
impl Drop for Search {
    fn drop(&mut self) {
        self.scan_cancel.store(true, Ordering::Relaxed);
        let mut s = self.state.0.lock().unwrap();
        s.closed = true; s.cancel.store(true, Ordering::Relaxed);
        self.state.1.notify_one();
    }
}

fn publish(state: &State, generation: u64, labels: &[String], entries: &[(PathBuf, EntryKind)],
    top: &[usize], count: usize, busy: bool, error: &str, dates: &[Option<DownloadDate>]) {
    let rows = top.iter().map(|&i| (labels[i].clone(), entries[i].0.clone(), entries[i].1)).collect();
    let dates = if dates.is_empty() { Vec::new() } else { top.iter().map(|&i| dates[i]).collect() };
    let mut s = state.0.lock().unwrap();
    if !s.closed && s.generation == generation {
        s.snapshot = Some(Snapshot { generation, rows, dates, count, busy, error: error.to_owned() });
    }
}

// Recent is a small, time-ordered native snapshot rather than a recursive
// scan. Reuse the same generation/cancellation protocol and search policy.
fn run_recent(settings: Settings, state: State, scan_cancel: Arc<AtomicBool>) {
    let (paths, error) = match crate::pick_sources::recent(&scan_cancel) {
        Ok(paths) => (paths, String::new()),
        Err(e) => (vec![], e.to_string()),
    };
    let entries: Vec<_> = paths.into_iter().map(|p| (p, EntryKind::File)).collect();
    let labels: Vec<_> = entries.iter().map(|(p, _)| crate::files::display_path(p)).collect();
    let mut previous = u64::MAX;
    loop {
        let (generation, text, cancel) = {
            let mut s = state.0.lock().unwrap();
            while !s.closed && s.generation == previous { s = state.1.wait(s).unwrap(); }
            if s.closed { return; }
            (s.generation, s.query.clone(), s.cancel.clone())
        };
        previous = generation;
        if !error.is_empty() {
            publish(&state, generation, &labels, &entries, &[], 0, false, &error, &[]);
        } else if text.trim().is_empty() {
            let top: Vec<_> = (0..entries.len().min(settings.limit as usize)).collect();
            publish(&state, generation, &labels, &entries, &top, entries.len(), false, "", &[]);
        } else {
            match crate::search::compile(&text, settings) {
                Ok(query) => {
                    if let Ok(result) = query.search(labels.iter().map(String::as_str), &cancel) {
                        let top: Vec<_> = result.hits.iter().map(|hit| hit.index).collect();
                        publish(&state, generation, &labels, &entries, &top, result.total_matches, false, "", &[]);
                    }
                }
                Err(_) => publish(&state, generation, &labels, &entries, &[], 0, false, "Invalid search query", &[]),
            }
        }
    }
}

// Merge a new batch with the previous top-k by letting the shared library
// rank both together. Keep discovery indices in order for deterministic ties
// and Sort::Input; do not duplicate or interpret the library's scoring.
// Discarded hits cannot enter the top-k of the same query later. All labels
// remain available to a changed query, where even Smart's broadened hits count.
fn merge(query: &Query, labels: &[String], top: &[usize], new: std::ops::Range<usize>,
    cancel: &AtomicBool) -> Result<(Vec<usize>, usize), rust_common_search::Cancelled> {
    let mut indices = top.to_vec();
    indices.sort_unstable();
    indices.extend(new);
    let result = query.search(indices.iter().map(|&i| labels[i].as_str()), cancel)?;
    let count = result.total_matches - top.len();
    Ok((result.hits.iter().map(|h| indices[h.index]).collect(), count))
}

// Prefer the last modification time; fall back to creation time.
fn download_time(path: &std::path::Path) -> Option<DownloadDate> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    metadata.modified().map(|time| DownloadDate { time, created: false })
        .or_else(|_| metadata.created().map(|time| DownloadDate { time, created: true })).ok()
}

// The date order is a separate, bounded top-k of the complete discovery
// stream. It must not be built by reordering only the alphabetic search hits.
// Equal dates have deterministic native-path order; unknown dates are last.
fn merge_newest(top: &mut Vec<usize>, dates: &[Option<DownloadDate>],
    entries: &[(PathBuf, EntryKind)], new: std::ops::Range<usize>, limit: usize) {
    top.extend(new);
    top.sort_unstable_by(|&a, &b| dates[b].map(|d| d.time).cmp(&dates[a].map(|d| d.time)).then_with(|| entries[a].0.cmp(&entries[b].0)));
    top.truncate(limit);
}

fn run(root: PathBuf, settings: Settings, state: State, scan_cancel: Arc<AtomicBool>, newest_first: bool) {
    let (tx, rx) = mpsc::sync_channel(256);
    let (err_tx, err_rx) = mpsc::channel();
    let scan_root = root.clone();
    let token = scan_cancel.clone();
    thread::spawn(move || {
        if let Err(e) = crate::files::scan(&scan_root, tx.clone(), &token) { let _ = err_tx.send(e.to_string()); }
        drop(tx);
    });
    let mut entries = Vec::<(PathBuf, EntryKind)>::new();
    let mut labels = Vec::<String>::new();
    let mut corpus = None::<CandidateCorpus>;
    let mut dates = Vec::<Option<DownloadDate>>::new();
    let mut newest_top = Vec::<usize>::new();
    let mut date_browse = false;
    let mut scanning = true;
    let mut generation = u64::MAX;
    let mut cancel = Arc::new(AtomicBool::new(false));
    let mut compiled = None::<Query>;
    let mut query_error = "";
    let mut scan_error = String::new();
    let (mut top, mut count, mut cursor) = (Vec::<usize>::new(), 0, 0);
    let mut last = Instant::now() - Duration::from_secs(1);
    let mut dirty = true;
    loop {
        let changed = {
            let s = state.0.lock().unwrap();
            if s.closed { return; }
            (s.generation != generation).then(|| (s.generation, s.query.clone(), s.cancel.clone()))
        };
        if let Some((new_generation, text, token)) = changed {
            generation = new_generation;
            cancel = token;
            date_browse = newest_first && text.trim().is_empty();
            compiled = crate::search::compile(&text, settings).ok();
            query_error = if compiled.is_none() { "Invalid search query" } else { "" };
            top.clear(); count = 0; cursor = 0; dirty = true;
            last = Instant::now() - Duration::from_secs(1);
        }
        // Drain discovery independently of the active query, even if it is invalid.
        if scanning {
            let start = entries.len();
            for _ in 0..BATCH {
                match rx.try_recv() {
                    Ok((path, kind)) => {
                        if let Ok(relative) = path.strip_prefix(&root) {
                            labels.push(relative.to_string_lossy().into_owned());
                            if newest_first { dates.push(download_time(&path)); }
                            entries.push((path, kind));
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => { scanning = false; dirty = true; break; }
                }
            }
            if newest_first && start < entries.len() {
                merge_newest(&mut newest_top, &dates, &entries, start..entries.len(), settings.limit as usize);
            }
        }
        if let Ok(e) = err_rx.try_recv() { scan_error = e; dirty = true; }
        let error = if query_error.is_empty() { scan_error.as_str() } else { query_error };
        if let Some(corpus) = &corpus {
            if dirty {
                if date_browse {
                    top.clone_from(&newest_top);
                    count = entries.len();
                } else if let Some(query) = &compiled {
                    let result = corpus.search_progressive(query, &cancel, &mut |result| {
                        let top = result.hits.iter().map(|h| h.index).collect::<Vec<_>>();
                        publish(&state, generation, corpus.values(), &entries, &top, result.total_matches, true, error, &dates);
                    });
                    let Ok((result, _)) = result else { continue; };
                    top = result.hits.iter().map(|h| h.index).collect();
                    count = result.total_matches;
                }
                publish(&state, generation, corpus.values(), &entries, &top, count, false, error, &dates);
                dirty = false;
            }
        } else {
            let end = (cursor + BATCH).min(entries.len());
            if cursor < end {
                if date_browse {
                    top.clone_from(&newest_top);
                    count = entries.len();
                } else if let Some(query) = &compiled {
                    let Ok((next, new_count)) = merge(query, &labels, &top, cursor..end, &cancel) else { continue; };
                    top = next; count += new_count;
                }
                cursor = end; dirty = true;
            }
            let busy = scanning || cursor < entries.len();
            if dirty && (!busy || last.elapsed() >= Duration::from_millis(50)) {
                publish(&state, generation, &labels, &entries, &top, count, busy, error, &dates);
                dirty = false; last = Instant::now();
            }
            if !busy {
                // Build once per scope; subsequent queries reuse the library's
                // complete candidate index, not the previous visible hits.
                // Preparation is cancellable when the scope is closed.
                let Ok(prepared) = CandidateCorpus::new_cancellable(std::mem::take(&mut labels), &scan_cancel) else { return; };
                corpus = Some(prepared);
            }
        }
        if corpus.is_some() || cursor == entries.len() {
            let guard = state.0.lock().unwrap();
            if !guard.closed && guard.generation == generation {
                if scanning { drop(state.1.wait_timeout(guard, Duration::from_millis(20)).unwrap()); }
                else { drop(state.1.wait(guard).unwrap()); }
            }
        } else { thread::yield_now(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn newest_top_k_keeps_complete_discovery_ordering() {
        let entries = ["a-old", "z-new", "b-new", "unknown", "c-mid"]
            .map(|name| (PathBuf::from(name), EntryKind::File));
        let stamp = |seconds| Some(DownloadDate { time: std::time::UNIX_EPOCH + Duration::from_secs(seconds), created: false });
        let dates = [stamp(1), stamp(3), stamp(3), None, stamp(2)];
        let mut top = vec![];
        merge_newest(&mut top, &dates, &entries, 0..2, 3);
        merge_newest(&mut top, &dates, &entries, 2..5, 3);
        assert_eq!(top, vec![2, 1, 4]);
        let mut all = vec![];
        merge_newest(&mut all, &dates, &entries, 0..5, 5);
        assert_eq!(all, vec![2, 1, 4, 0, 3]);
    }

    #[test]
    fn merging_preserves_shared_ranking_count_and_indices() {
        use rust_common_search::{Mode, Profile, Sort};
        let labels = ["docs/Config3.toml", "config.toml", "config2.toml", "other.txt",
            "deep/config.toml", "config.toml", "config10.toml"].map(str::to_owned);
        let cancel = AtomicBool::new(false);
        for mode in [Mode::Smart, Mode::Terms, Mode::Regex] {
            for sort in [Sort::Rank, Sort::Input, Sort::Natural] {
                let settings = Settings { mode, sort, limit: 2, ..Settings::preset(Profile::Files) };
                let q = crate::search::compile("config", settings).unwrap();
                let expected = q.search(labels.iter().map(String::as_str), &cancel).unwrap();
                let (mut top, mut count) = (Vec::new(), 0);
                for start in (0..labels.len()).step_by(2) {
                    let end = (start + 2).min(labels.len());
                    let (next, new_count) = merge(&q, &labels, &top, start..end, &cancel).unwrap();
                    top = next;
                    count += new_count;
                }
                assert_eq!(count, expected.total_matches);
                assert_eq!(top, expected.hits.iter().map(|h| h.index).collect::<Vec<_>>());
            }
        }
    }
    fn wait_final(search: &Search, generation: u64) -> Snapshot {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(s) = search.take() { if s.generation == generation && !s.busy { return s; } }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn query_reuses_full_scope_after_limit_and_recovers_from_invalid_regex() {
        let root = tempfile::tempdir().unwrap();
        for name in ["config.toml", "other.py", "third.txt"] {
            std::fs::write(root.path().join(name), "").unwrap();
        }
        let settings = Settings { mode: crate::search::Mode::Regex, limit: 1,
            ..Settings::preset(crate::search::Profile::Files) };
        let search = Search::start(root.path().into(), settings);
        let all = wait_final(&search, search.query(""));
        assert_eq!(all.count, 3);
        assert_eq!(all.rows.len(), 1);
        let bad = wait_final(&search, search.query("["));
        assert!(!bad.error.is_empty());
        assert!(bad.rows.is_empty());
        // Pick a name deliberately absent from the initial top-1.
        let name = ["config.toml", "other.py", "third.txt"].into_iter()
            .find(|name| *name != all.rows[0].0.as_str()).unwrap();
        let recovered = wait_final(&search, search.query(&format!("^{}$", name.replace('.', r"\."))));
        assert!(recovered.error.is_empty());
        assert_eq!(recovered.count, 1);
        assert_eq!(recovered.rows[0].1, root.path().join(name));
    }

    #[test]
    fn download_date_uses_modification_not_creation() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let time = std::time::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        file.as_file().set_times(std::fs::FileTimes::new().set_modified(time)).unwrap();
        let date = download_time(file.path()).unwrap();
        assert_eq!(date.time, std::fs::metadata(file.path()).unwrap().modified().unwrap());
        assert!(!date.created);
    }

    #[test]
    fn downloads_empty_query_is_newest_then_searches_entire_scope() {
        let root = tempfile::tempdir().unwrap();
        let mut expected = Vec::new();
        for name in ["z-first.txt", "a-second.txt", "m-third.txt"] {
            let path = root.path().join(name);
            std::fs::write(&path, "").unwrap();
            expected.push(path);
        }
        // Compare timestamps actually available on this filesystem. Their
        // resolution and creation-time support vary between Linux and Windows.
        expected.sort_by(|a, b| download_time(b).map(|d| d.time).cmp(&download_time(a).map(|d| d.time)).then_with(|| a.cmp(b)));
        let settings = Settings { mode: crate::search::Mode::Regex, limit: 1,
            ..Settings::preset(crate::search::Profile::Files) };
        let search = Search::start_downloads(root.path().into(), settings);
        let all = wait_final(&search, search.query(""));
        assert_eq!(all.count, 3);
        assert_eq!(all.rows.len(), 1);
        assert_eq!(all.rows[0].1, expected[0]);
        assert_eq!(all.dates, vec![download_time(&expected[0])]);
        let other = expected[2].file_name().unwrap().to_str().unwrap();
        let matched = wait_final(&search, search.query(&format!("^{}$", other.replace('.', r"\."))));
        assert_eq!(matched.count, 1);
        assert_eq!(matched.rows[0].1, expected[2]);
        assert_eq!(matched.dates, vec![download_time(&expected[2])]);
        let all = wait_final(&search, search.query(""));
        assert_eq!(all.count, 3);
        assert_eq!(all.rows[0].1, expected[0]);
        assert_eq!(all.dates, vec![download_time(&expected[0])]);
    }

    #[test]
    fn unavailable_root_reports_error() {
        let dir = tempfile::tempdir().unwrap();
        let search = Search::start(dir.path().join("missing"), Settings::preset(crate::search::Profile::Files));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(s) = search.take() { if !s.busy {
                assert!(!s.error.is_empty());
                assert_eq!(s.count, 0);
                assert!(s.rows.is_empty());
                break;
            } }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
    }
    #[test]
    fn background_query_changes() {
        let root = std::env::temp_dir().join(format!("selio-search-{}", std::process::id()));
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("nested/alpha10.txt"), "").unwrap();
        std::fs::write(root.join("nested/alpha2.txt"), "").unwrap();
        let search = Search::start(root.clone(), Settings { mode: crate::search::Mode::Terms, ..Settings::preset(crate::search::Profile::Files) });
        let generation = search.query("alpha nested");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(s) = search.take() { if s.generation == generation && !s.busy {
                assert_eq!(s.count, 2);
                assert_eq!(s.rows[0].0, std::path::Path::new("nested").join("alpha2.txt").to_string_lossy());
                assert_eq!(s.rows[0].1, root.join("nested/alpha2.txt"));
                assert_eq!(s.rows[0].2, EntryKind::File);
                break;
            } }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
        let generation = search.query("selio-search-");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(s) = search.take() { if s.generation == generation && !s.busy { assert_eq!(s.count, 0); break; } }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
        drop(search);
        std::fs::remove_dir_all(root).unwrap();
    }
}
