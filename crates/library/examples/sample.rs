//! Writes the made-up library to a folder of its own, to try the app on:
//! `cargo run -p wackchatter-library --example sample -- <folder> [--endless] [--village]`, and then
//! `WACKCHATTER_LIBRARY=<folder> cargo run -p wackchatter`.

use wackchatter_library::sample;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next().map(std::path::PathBuf::from) else {
        return eprintln!("Say which folder it should go to.");
    };
    if folder.exists() {
        return eprintln!("There is something at {} already.", folder.display());
    }
    let more: Vec<String> = args.collect();
    let wants = |what: &str| more.iter().any(|arg| arg == what);
    let written = sample::write(&folder, wants("--endless"))
        .and_then(|_| if wants("--village") { sample::village(&folder) } else { Ok(()) });
    match written {
        Ok(()) => println!("Written to {}.", folder.display()),
        Err(error) => eprintln!("{error}"),
    }
}
