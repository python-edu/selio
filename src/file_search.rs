//! Background discovery and cancellable ranking. GUI reads only bounded snapshots.
use std::{cmp::Ordering, collections::BinaryHeap, path::PathBuf, sync::{Arc, Mutex, Condvar, mpsc}, thread, time::{Duration, Instant}};
use crate::files::EntryKind;
const LIMIT: usize = 1000;
#[derive(Clone, Default)]
pub struct Snapshot { pub generation: u64, pub rows: Vec<(String, PathBuf, EntryKind)>, pub count: usize, pub busy: bool, pub error: String }
#[derive(Default)]
struct Shared { query: String, generation: u64, snapshot: Option<Snapshot>, closed: bool }
type State = Arc<(Mutex<Shared>, Condvar)>;
pub struct Search(State);
impl Search {
    pub fn start(root: PathBuf) -> Self {
        let shared = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let state = shared.clone();
        thread::spawn(move || run(root, state));
        Self(shared)
    }
    pub fn query(&self, query: &str) -> u64 {
        let mut s = self.0.0.lock().unwrap();
        s.query = query.to_owned(); s.generation += 1; s.snapshot = None; self.0.1.notify_one(); s.generation
    }
    pub fn take(&self) -> Option<Snapshot> { self.0.0.lock().unwrap().snapshot.take() }
}
impl Drop for Search { fn drop(&mut self) { self.0.0.lock().unwrap().closed = true; self.0.1.notify_one(); } }
#[derive(Eq, PartialEq)]
struct Hit { rank: u8, depth: usize, label: String, path: PathBuf, kind: EntryKind }
impl Ord for Hit {
    fn cmp(&self, other: &Self) -> Ordering { self.rank.cmp(&other.rank).then(self.depth.cmp(&other.depth)).then_with(|| crate::natural_cmp(&self.label, &other.label)).then_with(|| self.path.cmp(&other.path)) }
}
impl PartialOrd for Hit { fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) } }
// Every old term must still be required by a new term. Compare folded terms
// rather than raw prefixes (Unicode lowercase can change with context).
fn narrows(old: &str, new: &str) -> bool {
    let new: Vec<_> = new.split_whitespace().map(str::to_lowercase).collect();
    old.split_whitespace().all(|term| {
        let term = term.to_lowercase();
        new.iter().any(|next| next.contains(&term))
    })
}
fn run(root: PathBuf, state: State) {
    let (tx, rx) = mpsc::sync_channel(256);
    let (err_tx, err_rx) = mpsc::channel();
    let scan_root = root.clone();
    thread::spawn(move || {
        // Keep the channel open until any root error has been published.
        if let Err(e) = crate::files::scan(&scan_root, tx.clone()) { let _ = err_tx.send(e.to_string()); }
        drop(tx);
    });
    let mut entries = Vec::<(PathBuf, EntryKind)>::new();
    let mut heap = BinaryHeap::<Hit>::new();
    let (mut generation, mut cursor, mut count) = (u64::MAX, 0, 0);
    let mut query = String::new();
    let mut compiled = crate::PathQuery::new("", false);
    let mut candidates = Vec::<usize>::new();
    let mut matches = Vec::<usize>::new();
    let mut covered = 0;
    let mut processed_prefix = 0;
    let mut scanning = true;
    let mut dirty = true;
    let mut last = Instant::now() - Duration::from_secs(1);
    let mut error = String::new();
    loop {
        { let s = state.0.lock().unwrap(); if s.closed { return; } if s.generation != generation { generation = s.generation;
            // Reuse even a partially processed prefix; unprocessed entries remain candidates.
            if cursor >= candidates.len() && narrows(&query, &s.query) {
                candidates = std::mem::take(&mut matches);
                covered = processed_prefix;
            } else { candidates.clear(); matches.clear(); covered = 0; }
            query = s.query.clone(); compiled = crate::PathQuery::new(&query, false); cursor = 0; count = 0; heap.clear(); dirty = true; } }
        if scanning && cursor >= candidates.len() + entries.len() - covered { for _ in 0..256 { match rx.try_recv() { Ok(p) => entries.push(p), Err(mpsc::TryRecvError::Empty) => break, Err(mpsc::TryRecvError::Disconnected) => { scanning = false; dirty = true; break; } } } }
        if let Ok(e) = err_rx.try_recv() { error = e; dirty = true; }
        let total = candidates.len() + entries.len() - covered;
        let end = (cursor + 1024).min(total);
        let first_hit = count == 0;
        for position in cursor..end {
            let index = if position < candidates.len() { candidates[position] } else { covered + position - candidates.len() };
            let (path, kind) = &entries[index];
            let Ok(relative) = path.strip_prefix(&root) else { continue; };
            let label = relative.to_string_lossy();
            if let Some(rank) = compiled.rank(&label) {
                let rank = path.file_name().and_then(|n| n.to_str()).and_then(|n| compiled.rank(n)).map_or(rank, |r| r.min(rank));
                matches.push(index);
                count += 1;
                let hit = Hit { rank, depth: relative.components().count(), label: label.into_owned(), path: path.clone(), kind: *kind };
                if heap.len() < LIMIT { heap.push(hit); } else if heap.peek().is_some_and(|worst| &hit < worst) { heap.pop(); heap.push(hit); }
            }
        }
        dirty |= cursor != end; cursor = end;
        let busy = scanning || cursor < total;
        processed_prefix = if cursor >= candidates.len() { covered + cursor - candidates.len() } else { 0 };
        if dirty && (!busy || (first_hit && count > 0) || last.elapsed() >= Duration::from_millis(50)) {
            let mut rows: Vec<_> = heap.iter().collect(); rows.sort_unstable();
            let snapshot = Snapshot { generation, rows: rows.into_iter().map(|h| (h.label.clone(), h.path.clone(), h.kind)).collect(), count, busy, error: error.clone() };
            let mut s = state.0.lock().unwrap(); if s.generation == generation { s.snapshot = Some(snapshot); }
            dirty = false; last = Instant::now();
        }
        if cursor == total {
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
    fn narrowing_is_safe() {
        assert!(narrows("p", "python"));
        assert!(narrows("alpha nested", "nested alpha2"));
        assert!(!narrows("python", "py"));
        assert!(!narrows("alpha nested", "alpha"));
    }
    #[test]
    fn unavailable_root_reports_error() {
        let dir = tempfile::tempdir().unwrap();
        let search = Search::start(dir.path().join("missing"));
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
        let search = Search::start(root.clone());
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
