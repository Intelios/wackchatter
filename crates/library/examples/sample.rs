//! Writes the made-up library to a folder of its own, to try the app on:
//! `cargo run -p wackchatter-library --example sample -- <folder> [--endless] [--village] [--arena]`, and then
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
        .and_then(|library| if wants("--village") { sample::village(&folder).map(|()| library) } else { Ok(library) })
        .and_then(|library| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            if wants("--arena") { sample::arena(&library, now.as_millis() as i64) } else { Ok(()) }
        });
    match written {
        Ok(()) => println!("Written to {}.", folder.display()),
        Err(error) => eprintln!("{error}"),
    }
}
