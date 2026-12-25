//! The test bench beside a preset.

use std::sync::Arc;

use rune::{El, row, text};
use wackchatter_engine::cocreator::Test;

use crate::app::App;
use crate::icons::{self, icon};
use crate::theme::{Theme, body};

/// A test the model would like to see run, where it asked for it.
pub fn proposed(_: &App, _: &Arc<Test>, theme: &Theme) -> El {
    row()
        .items_center()
        .gap(7.0)
        .child(icon(&icons::PLAY, icons::SMALL, theme.accent))
        .child(text("Would like to try something").font(body(13.0, 500.0)).color(theme.soft).nowrap())
}
