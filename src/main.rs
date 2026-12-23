mod gui;

use std::{env, io};

fn run() -> io::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [] => gui::open(false, None)?,
        [mode] if mode == "pass" => gui::open(true, None)?,
        [mode] if mode == "files" => gui::open(false, Some(env::current_dir()?))?,
        [mode, root] if mode == "files" => gui::open(false, Some(std::fs::canonicalize(root)?))?,
        [mode, action] if mode == "pass" && action == "list" => {
            for entry in selio::pass::entries(&selio::pass::store_path()?)? { println!("{entry}"); }
        }
        [mode, action, query] if mode == "pass" && action == "search" => {
            let mut matches: Vec<_> = selio::pass::entries(&selio::pass::store_path()?)?
                .into_iter().filter_map(|entry| selio::match_rank(query, &entry, false).map(|rank| (rank, entry))).collect();
            matches.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| selio::natural_cmp(&a.1, &b.1)));
            for (_, entry) in matches { println!("{entry}"); }
        }
        [mode, action, entry] if mode == "pass" && action == "copy" => {
            selio::pass::copy(&selio::pass::store_path()?, entry)?;
        }
        _ => eprintln!("Usage: selio | selio files [DIRECTORY] | selio pass | selio pass list | selio pass search QUERY | selio pass copy ENTRY"),
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() { eprintln!("selio: {error}"); std::process::exit(1); }
}
