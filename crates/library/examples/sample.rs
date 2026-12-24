//! Writes the made-up library to a folder of its own, to try the app on:
//! `cargo run -p wackchatter-library --example sample -- <folder> [--endless]`, and then
//! `WACKCHATTER_LIBRARY=<folder> cargo run -p wackchatter`.

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next().map(std::path::PathBuf::from) else {
        return eprintln!("Say which folder it should go to.");
    };
    if folder.exists() {
        return eprintln!("There is something at {} already.", folder.display());
    }
    match wackchatter_library::sample::write(&folder, args.any(|arg| arg == "--endless")) {
        Ok(_) => println!("Written to {}.", folder.display()),
        Err(error) => eprintln!("{error}"),
    }
}
