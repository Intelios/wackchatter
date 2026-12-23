//! Small buttons that turn up everywhere.

use rune::{Anim, Color, Cursor, Curve, Easing, El, TextStyle, col, el, row, text};

use crate::theme::{Theme, body};

/// How things that turn up or change under the pointer do it.
pub const QUICK: Anim = Anim::new(Curve::tween(0.2, Easing::EASE));

/// Words to press, underlined under the pointer.
pub fn words(label: &'static str, font: TextStyle, color: Color) -> El {
    let line = el().w_full().h(1.0).fill(color).group_opacity(0.0, 1.0).group_motion(Anim::INSTANT, Anim::INSTANT);
    col()
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(text(label).font(font).color(color))
        .child(line.pin(Some(0.0), None, Some(0.0), Some(0.0)))
}

/// One that is a pill with only a line around it.
pub fn ghost(label: &'static str, theme: &Theme) -> El {
    pill(label, theme.soft).border(1.0, theme.line_strong).hover_fill(theme.hover).hover_motion(QUICK, QUICK)
}

/// The one that does what this is all about.
pub fn solid(label: &'static str, fill: Color, ink: Color) -> El {
    pill(label, ink).fill(fill).hover_brightness(1.06).hover_motion(QUICK, QUICK)
}

fn pill(label: &'static str, ink: Color) -> El {
    const TALL: f32 = 30.0;
    row()
        .h(TALL)
        .center()
        .px(13.0)
        .radius(TALL / 2.0)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(text(label).font(body(12.5, 600.0)).color(ink).nowrap())
}

/// Something that can't be used now.
pub fn off(control: El) -> El {
    control.disabled(true).opacity(0.45).cursor(Cursor::Default)
}
