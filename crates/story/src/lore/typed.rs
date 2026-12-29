//! A list of keys as somebody types it: on one line, with commas between them.

use crate::js;

/// The keys on a line.
///
/// A pattern can have commas of its own: `/red,blue/i` is one key. It begins where a key begins with
/// a slash, and goes on to the next slash that isn't behind a backslash.
pub fn split(line: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let (mut from, mut pattern, mut escaped) = (0, false, false);
    for (at, letter) in line.char_indices() {
        match letter {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            // Anywhere else in a key it is only a slash, as in `and/or`.
            '/' => pattern = !pattern && js::trim(&line[from..at]).is_empty(),
            ',' if !pattern => {
                keys.push(&line[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    keys.push(&line[from..]);
    keys.into_iter().map(js::trim).filter(|key| !key.is_empty()).map(str::to_owned).collect()
}

/// The line for some keys.
pub fn join(keys: &[&str]) -> String {
    keys.join(", ")
}
