//! Where the window was and how large, so that it opens as it was left.

use std::path::PathBuf;

use rune::WindowPlacement;
use serde_json::{Value, json};
use wackchatter_library::Whereabouts;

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
    let WindowPlacement { position, content_size, scale, maximized, full_screen, .. } = placement;
    json!({
        "position": position, "size": content_size, "scale": scale, "filled": maximized, "fullScreen": full_screen,
    })
}

fn read(text: &str) -> Option<WindowPlacement> {
    let json: Value = serde_json::from_str(text).ok()?;
    let whole = |of: &str, at: usize| json[of][at].as_i64().and_then(|n| i32::try_from(n).ok());
    let size = |at| whole("size", at).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
    let is = |what: &str| json[what].as_bool().unwrap_or_default();
    Some(WindowPlacement {
        position: (whole("position", 0)?, whole("position", 1)?),
        content_size: (size(0)?, size(1)?),
        scale: json["scale"].as_f64().filter(|scale| *scale > 0.0)?,
        maximized: is("filled"),
        full_screen: is("fullScreen"),
        ..WindowPlacement::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_as_it_was_left() {
        let left = WindowPlacement {
            position: (-400, 96),
            content_size: (2560, 1720),
            scale: 2.0,
            maximized: true,
            ..WindowPlacement::default()
        };
        assert_eq!(read(&written(&left).to_string()), Some(left));
        for nothing in ["", "{}", r#"{ "position": [0, 0], "size": [0, 0], "scale": 2 }"#] {
            assert_eq!(read(nothing), None);
        }
    }
}
