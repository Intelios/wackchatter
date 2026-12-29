//! Where the window was and how large, so that it opens as it was left.

use std::path::PathBuf;

use rune::WindowPlacement;
use serde_json::{Value, json};
use wackchatter_library::Whereabouts;

/// Where it is now, with where it goes back to from being filled, which a Mac doesn't say. `before` is what
/// was known until now. Out of sight it has no place worth going back to.
pub fn now(before: Option<WindowPlacement>, now: WindowPlacement) -> Option<WindowPlacement> {
    let own = |of: WindowPlacement| {
        let fills = of.maximized || of.full_screen;
        if fills { of.restore } else { Some((of.position, of.content_size)) }
    };
    if now.minimized {
        return before;
    }
    let restore = now.restore.or_else(|| before.and_then(own)).filter(|_| now.maximized || now.full_screen);
    Some(WindowPlacement { restore, ..now })
}

fn file() -> Option<PathBuf> {
    Whereabouts::find()?.beside("window.json")
}

/// As it was left the last time.
pub fn left() -> Option<WindowPlacement> {
    read(&std::fs::read_to_string(file()?).ok()?)
}

/// Writes it down, when the app ends. There is nothing to do about it if that fails.
pub fn leave(placement: &WindowPlacement) {
    if let Some(file) = file()
        && file.parent().is_some_and(|folder| folder.is_dir())
    {
        let _ = std::fs::write(file, format!("{:#}\n", written(placement)));
    }
}

fn written(placement: &WindowPlacement) -> Value {
    let WindowPlacement { position, content_size, scale, maximized, full_screen, restore, .. } = placement;
    // Filled is what it is, and this is where it goes back to.
    let (position, size) = restore.unwrap_or((*position, *content_size));
    json!({ "position": position, "size": size, "scale": scale, "filled": maximized, "fullScreen": full_screen })
}

fn read(text: &str) -> Option<WindowPlacement> {
    let json: Value = serde_json::from_str(text).ok()?;
    let whole = |of: &str, at: usize| json[of][at].as_i64().and_then(|n| i32::try_from(n).ok());
    let size = |at| whole("size", at).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
    let is = |what: &str| json[what].as_bool().unwrap_or_default();
    let (position, content_size) = ((whole("position", 0)?, whole("position", 1)?), (size(0)?, size(1)?));
    let (maximized, full_screen) = (is("filled"), is("fullScreen"));
    Some(WindowPlacement {
        position,
        content_size,
        scale: json["scale"].as_f64().filter(|scale| *scale > 0.0)?,
        maximized,
        full_screen,
        restore: (maximized || full_screen).then_some((position, content_size)),
        ..WindowPlacement::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_as_it_was_left() {
        let own = ((-400, 96), (2200, 1500));
        let left = WindowPlacement { position: own.0, content_size: own.1, scale: 2.0, ..WindowPlacement::default() };
        let again = |left: &WindowPlacement| read(&written(left).to_string()).unwrap();
        assert_eq!(again(&left), left);

        // Filled, it still knows where it goes back to, also after another start.
        let whole = WindowPlacement { position: (0, 0), content_size: (3360, 2100), maximized: true, ..left };
        let filled = now(Some(left), whole).unwrap();
        assert_eq!((filled.content_size, filled.restore), (whole.content_size, Some(own)));
        let opened = again(&filled);
        assert!(opened.maximized && opened.restore == Some(own));
        assert_eq!(now(Some(opened), whole).unwrap().restore, Some(own));
        assert_eq!(now(Some(filled), left), Some(left));
        let gone = WindowPlacement { minimized: true, ..WindowPlacement::default() };
        assert_eq!(now(Some(left), gone), Some(left));
        for nothing in ["", "{}", r#"{ "position": [0, 0], "size": [0, 0], "scale": 2 }"#] {
            assert_eq!(read(nothing), None);
        }
    }
}
