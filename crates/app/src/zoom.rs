//! How large everything is drawn, as a browser zooms a page.

use rune::{Cx, Tx};
use wackchatter_engine::Command;

use crate::app::App;
use crate::icons;
use crate::island::Notice;

/// The steps a browser takes.
const STEPS: [f32; 11] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
/// With less room than this nothing fits beside anything else.
const LEAST: f32 = 560.0;

impl App {
    /// Draws everything as large as it was asked for, or as there is room for: in a window that is made
    /// narrower, things get smaller before they lie over each other.
    pub fn enlarge(&self, cx: &mut Cx<App>) {
        // What it measures in is as large as things were last drawn.
        let whole = (cx.window_width() * self.zoomed.get()).round();
        // Nothing is known of it until a library is open.
        let wanted = if self.view.desk.zoom > 0.0 { self.view.desk.zoom } else { 1.0 };
        self.zoomed.set(wanted.min((whole / LEAST).max(1.0)));
        cx.zoom(self.zoomed.get());
    }

    /// Takes a step up or down, or goes back to the size it was designed at.
    pub fn zoom_by(&mut self, way: i32, tx: &mut Tx) {
        let shown = self.zoomed.get();
        // Somebody who presses twice means two steps, also before the first one is there.
        let now = self.zooms.filter(|(sent, _)| !self.heard(*sent)).map_or(shown, |(_, zoom)| zoom);
        let near = |step: f32| (step - now).abs() < 0.005;
        let next = match way {
            1 => STEPS.into_iter().find(|step| *step > now && !near(*step)),
            -1 => STEPS.into_iter().rev().find(|step| *step < now && !near(*step)),
            _ => Some(1.0),
        };
        let whole = self.window.get() * shown;
        let fits = |zoom: &f32| *zoom <= 1.0 || *zoom < now || whole / zoom >= LEAST;
        let zoom = next.filter(fits).unwrap_or(now);
        if way == 0 || !near(zoom) {
            // As a file says it, and not as near as a number can get to it.
            let value = (f64::from(zoom) * 100.0).round() / 100.0;
            let sent = self.order(Command::Set { place: "zoom".into(), value: value.into() });
            self.zooms = Some((sent, zoom));
        }
        let about = match way {
            0 => "",
            1 if near(zoom) => "as large as this window has room for",
            _ if near(zoom) => "as small as it gets",
            _ if zoom == 1.0 => "",
            _ => "⌘0 goes back",
        };
        self.tell(Notice::zoomed(zoom, about), tx.clock());
    }
}

impl Notice {
    fn zoomed(zoom: f32, about: &'static str) -> Self {
        let size = if zoom == 1.0 { "Actual size".to_owned() } else { format!("{:.0}%", zoom * 100.0) };
        Self::new(&icons::SEARCH, size, about)
    }
}
