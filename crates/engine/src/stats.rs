//! What was spent here is TokenTrail's to show. It is an app of its own, which is asked by a link.

use std::fmt::Write;
use std::process::{Command, Stdio};

/// The link to what was spent in a library, and on one character of it.
/// `docs/tokentrail-integration.md` has its shape.
pub fn link(library: &str, character: Option<&str>) -> String {
    let mut link = format!("tokentrail://wackchatter?library={}", escaped(library));
    if let Some(character) = character {
        let _ = write!(link, "&character={}", escaped(character));
    }
    link
}

fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, "%{byte:02X}");
        }
    }
    escaped
}

/// Has the system open it. False when there is nobody here for such a link.
pub fn open(link: &str) -> bool {
    let mut opens = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open")
    } else if cfg!(windows) {
        let mut opens = Command::new("rundll32");
        opens.arg("url.dll,FileProtocolHandler");
        opens
    } else {
        Command::new("xdg-open")
    };
    let opened = opens.arg(link).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    opened.is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::link;

    #[test]
    fn a_link_names_the_library_and_the_character() {
        let library = "2026-01-02T03:04:05.678Z";
        assert_eq!(link(library, None), "tokentrail://wackchatter?library=2026-01-02T03%3A04%3A05.678Z");
        assert_eq!(link("a", Some("A & É.png")), "tokentrail://wackchatter?library=a&character=A%20%26%20%C3%89.png");
    }
}
