#[cfg(feature = "gui-eframe")]
mod gui;
#[cfg(all(feature = "gui-soft", not(feature = "gui-eframe")))]
#[path = "gui_soft.rs"]
mod gui;
#[cfg(not(any(feature = "gui-eframe", feature = "gui-soft")))]
compile_error!("Select a GUI feature");

use std::{env, io};

fn run() -> io::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [] => gui::open(false)?,
        [mode] if mode == "pass" => gui::open(true)?,
        [mode, action] if mode == "pass" && action == "list" => {
            for entry in selio::pass::entries(&selio::pass::store_path()?)? { println!("{entry}"); }
        }
        [mode, action, query] if mode == "pass" && action == "search" => {
            let mut matches: Vec<_> = selio::pass::entries(&selio::pass::store_path()?)?
                .into_iter().filter_map(|entry| selio::match_rank(query, &entry, false).map(|rank| (rank, entry))).collect();
            matches.sort();
            for (_, entry) in matches { println!("{entry}"); }
        }
        [mode, action, entry] if mode == "pass" && action == "copy" => {
            selio::pass::copy(&selio::pass::store_path()?, entry)?;
        }
        _ => eprintln!("Usage: selio | selio pass | selio pass list | selio pass search QUERY | selio pass copy ENTRY"),
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() { eprintln!("selio: {error}"); std::process::exit(1); }
}
