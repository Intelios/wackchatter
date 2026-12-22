//! Copies a library, or writes the made-up one. Prints counts and never what is in a chat.
//!
//! ```sh
//! cargo run -p wackchatter-library --example copy_library -- ~/wackchatter/data /tmp/copy
//! cargo run -p wackchatter-library --example copy_library -- --sample /tmp/sample
//! ```

use std::path::Path;
use std::time::Instant;

use wackchatter_library::{Library, copy, sample};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = arguments.as_slice() else { return Err("Give a library, or --sample, and a new folder.".into()) };
    let (to, started) = (Path::new(to), Instant::now());
    if from == "--sample" {
        sample::write(to, true)?;
    } else {
        let copied = copy(Path::new(from), to, |_| ())?;
        println!("{copied:?}");
    }
    println!("Written in {:.1?}", started.elapsed());

    let started = Instant::now();
    let library = Library::open(to)?;
    let chats = library.chats()?;
    let list = chats.list()?;
    println!("{} chats listed in {:.1?}", list.len(), started.elapsed());
    if let Some(longest) = list.iter().max_by_key(|chat| chat.messages) {
        let started = Instant::now();
        let chat = chats.get(&longest.id)?.ok_or("It was there a moment ago.")?;
        println!("The longest, {} messages, read in {:.1?}", chat.messages.len(), started.elapsed());
    }
    let started = Instant::now();
    let files = library.character_files()?;
    let count = files.len();
    let unread: Vec<_> = files.into_iter().filter_map(|file| file.read().err()).collect();
    println!("{count} characters read in {:.1?}, {} of them unreadable", started.elapsed(), unread.len());
    Ok(())
}
