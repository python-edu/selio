//! Background discovery and cancellable ranking. GUI reads only bounded snapshots.
use std::{cmp::Ordering, collections::BinaryHeap, path::PathBuf, sync::{Arc, Mutex, mpsc}, thread, time::{Duration, Instant}};
const LIMIT: usize = 1000;
#[derive(Clone, Default)]
pub struct Snapshot { pub generation: u64, pub rows: Vec<(String, PathBuf)>, pub count: usize, pub busy: bool, pub error: String }
#[derive(Default)]
struct Shared { query: String, generation: u64, snapshot: Option<Snapshot>, closed: bool }
pub struct Search(Arc<Mutex<Shared>>);
impl Search {
    pub fn start(root: PathBuf) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let state = shared.clone();
        thread::spawn(move || run(root, state));
        Self(shared)
    }
    pub fn query(&self, query: &str) -> u64 {
        let mut s = self.0.lock().unwrap();
        s.query = query.to_owned(); s.generation += 1; s.snapshot = None; s.generation
    }
    pub fn take(&self) -> Option<Snapshot> { self.0.lock().unwrap().snapshot.take() }
}
impl Drop for Search { fn drop(&mut self) { self.0.lock().unwrap().closed = true; } }
#[derive(Eq, PartialEq)]
struct Hit { rank: u8, depth: usize, label: String, path: PathBuf }
impl Ord for Hit {
    fn cmp(&self, other: &Self) -> Ordering { self.rank.cmp(&other.rank).then(self.depth.cmp(&other.depth)).then_with(|| crate::natural_cmp(&self.label, &other.label)).then_with(|| self.path.cmp(&other.path)) }
}
impl PartialOrd for Hit { fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) } }
fn run(root: PathBuf, state: Arc<Mutex<Shared>>) {
    let (tx, rx) = mpsc::sync_channel(256);
    let (err_tx, err_rx) = mpsc::channel();
    let scan_root = root.clone();
    thread::spawn(move || { if let Err(e) = crate::files::scan(&scan_root, tx) { let _ = err_tx.send(e.to_string()); } });
    let mut entries = Vec::<PathBuf>::new();
    let mut heap = BinaryHeap::<Hit>::new();
    let (mut generation, mut cursor, mut count) = (u64::MAX, 0, 0);
    let mut query = String::new();
    let mut scanning = true;
    let mut dirty = true;
    let mut last = Instant::now() - Duration::from_secs(1);
    let mut error = String::new();
    loop {
        { let s = state.lock().unwrap(); if s.closed { return; } if s.generation != generation { generation = s.generation; query = s.query.clone(); cursor = 0; count = 0; heap.clear(); dirty = true; } }
        if scanning { for _ in 0..256 { match rx.try_recv() { Ok(p) => entries.push(p), Err(mpsc::TryRecvError::Empty) => break, Err(mpsc::TryRecvError::Disconnected) => { scanning = false; dirty = true; break; } } } }
        if let Ok(e) = err_rx.try_recv() { error = e; dirty = true; }
        let end = (cursor + 256).min(entries.len());
        for path in &entries[cursor..end] {
            let Ok(relative) = path.strip_prefix(&root) else { continue; };
            let label = relative.to_string_lossy();
            if let Some(rank) = crate::match_rank(&query, &label, false) {
                let rank = path.file_name().and_then(|n| n.to_str()).and_then(|n| crate::match_rank(&query, n, false)).map_or(rank, |r| r.min(rank));
                count += 1;
                let hit = Hit { rank, depth: relative.components().count(), label: label.into_owned(), path: path.clone() };
                if heap.len() < LIMIT { heap.push(hit); } else if heap.peek().is_some_and(|worst| &hit < worst) { heap.pop(); heap.push(hit); }
            }
        }
        dirty |= cursor != end; cursor = end;
        let busy = scanning || cursor < entries.len();
        if dirty && (!busy || last.elapsed() >= Duration::from_millis(100)) {
            let mut rows: Vec<_> = heap.iter().collect(); rows.sort_unstable();
            let snapshot = Snapshot { generation, rows: rows.into_iter().map(|h| (h.label.clone(), h.path.clone())).collect(), count, busy, error: error.clone() };
            let mut s = state.lock().unwrap(); if s.generation == generation { s.snapshot = Some(snapshot); }
            dirty = false; last = Instant::now();
        }
        if cursor == entries.len() { thread::sleep(Duration::from_millis(20)); } else { thread::yield_now(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
