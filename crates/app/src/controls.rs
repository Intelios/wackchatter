//! Small controls that turn up everywhere.

use rune::{
    Align, Anim, Color, Cursor, Curve, Easing, El, Icon, ScrollSpec, Side, TextEdit, TextStyle, Tx, col, el, row, text,
    text_input,
};
use rune_kit::{ScrollBar, ScrollBarStyle};

use crate::app::App;
use crate::icons::{self, icon};
use crate::popup::{OPEN, shadow};
use crate::theme::{GLIDE, Theme, body};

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

/// The quieter pill of a form, with or without a sign before its words.
pub fn plain(sign: Option<&'static Icon>, label: &'static str, theme: &Theme) -> El {
    const TALL: f32 = 32.0;
    let sign = sign.map(|sign| icon(sign, icons::SMALL, theme.soft).group_color(theme.text));
    row()
        .h(TALL)
        .items_center()
        .gap(6.0)
        .px(13.0)
        .radius(TALL / 2.0)
        .border(1.0, theme.line_strong)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .children(sign)
        .child(text(label).font(body(12.5, 500.0)).color(theme.soft).group_color(theme.text).nowrap())
}

/// Something that can't be used now.
pub fn off(control: El) -> El {
    control.disabled(true).opacity(0.45).cursor(Cursor::Default)
}

/// A field's letters.
pub const FIELD: TextStyle = body(13.5, 400.0);

/// Somewhere to write: no box, only a line around it that lights up. It grows with what is in it.
pub fn field(edit: &TextEdit, key: impl Into<String>, font: TextStyle, hint: &'static str, theme: &Theme) -> El {
    text_input(edit, font)
        .key(key.into())
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .py(8.0)
        .wrap_anywhere()
        .radius(12.0)
        .fill(theme.raised)
        .border(1.0, theme.line)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.text, theme.selection)
}

/// One that has room for this many lines from the start.
pub fn lines(field: El, font: TextStyle, count: f32) -> El {
    field.min_h(count * font.line_height + 16.0).spellcheck(true)
}

/// What a field is for, above it, and what else there is to say about it, below.
pub fn labelled(label: &'static str, field: El, about: Option<&'static str>, theme: &Theme) -> El {
    let about = about.map(|about| text(about).font(body(11.0, 400.0)).color(theme.faint).wrap().mt(4.0));
    let label = text(label).font(body(13.0, 500.0)).color(theme.muted).mb(8.0);
    col().w_full().min_w(0.0).child(label).child(field).children(about)
}

/// One of a few, side by side. Each is a word, whether it is the one, and whether it would be if
/// nobody had picked any.
pub fn segments(
    label: &'static str,
    all: impl IntoIterator<Item = (&'static str, bool, bool)>,
    theme: &Theme,
    pick: impl Fn(&mut App, usize, &mut Tx) + Clone + 'static,
) -> El {
    let all = all.into_iter().enumerate().map(|(n, (words, here, likely))| {
        let pick = pick.clone();
        let ink = if here || likely { theme.text } else { theme.faint };
        let one = row()
            .key(words)
            // A longer word gets more of the room.
            .grow(1.0)
            .flex_basis(6.0 * words.len() as f32 + 8.0)
            .h(28.0)
            .center()
            .px(4.0)
            .radius(7.0)
            .border(1.0, if likely { theme.line_strong } else { Color::TRANSPARENT })
            .cursor(Cursor::Pointer)
            .role("radio")
            .checked(here)
            .label_static(words)
            .preserve_focus_on_press(true)
            .on_press(move |app: &mut App, tx: &mut Tx| pick(app, n, tx))
            .child(text(words).font(body(12.0, 400.0)).color(ink).nowrap());
        if here { one.fill(theme.hover) } else { one }
    });
    let row = row().w_full().padding(3.0).radius(10.0).fill(theme.raised).role("radiogroup").label_static(label);
    row.children(all)
}

/// Lets something scroll. Its bar comes and goes as the system's own do.
pub fn scrolls(place: El, theme: &Theme) -> El {
    let bar = ScrollBarStyle::neutral(true).thumb(theme.line_strong).thumb_hover(theme.faint);
    place.scroll(ScrollSpec { stick_bottom: false }).scroll_bar_styled(bar)
}

/// Something that is on or off.
pub fn switch(on: bool, theme: &Theme) -> El {
    const KNOB: f32 = 12.0;
    let knob = el()
        .absolute(3.0, 3.0)
        .w(KNOB)
        .h(KNOB)
        .radius(KNOB / 2.0)
        .fill(if on { theme.accent_ink } else { theme.muted })
        .offset(if on { KNOB } else { 0.0 }, 0.0)
        .offset_motion(Anim::new(Curve::tween(0.25, GLIDE)));
    let switch = el().w(30.0).h(18.0).radius(9.0).role("switch").checked(on).cursor(Cursor::Pointer).child(knob);
    if on { switch.fill(theme.accent) } else { switch.fill(theme.hover).border(1.0, theme.line_strong) }
}

/// A field that opens a list to choose from. The list is [`choices`].
pub fn select(key: &'static str, label: &'static str, chosen: &'static str, open: bool, theme: &Theme) -> El {
    row()
        .key(key)
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(12.0)
        .fill(theme.raised)
        .border(1.0, if open { theme.accent_line } else { theme.line })
        .cursor(Cursor::Pointer)
        .role("combobox")
        .label_static(label)
        .a11y_value(chosen)
        .expanded(open)
        .child(text(chosen).font(FIELD).color(theme.text).truncate().grow(1.0).min_w(0.0))
        .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint).rotate(if open {
            std::f32::consts::PI
        } else {
            0.0
        }))
}

/// What there is to choose from, under the field with this key.
pub fn choices(
    key: &'static str,
    width: f32,
    choices: impl IntoIterator<Item = (&'static str, bool)>,
    theme: &Theme,
    choose: impl Fn(&mut App, usize, &mut Tx) + Clone + 'static,
) -> El {
    let choices = choices.into_iter().enumerate().map(|(n, (label, chosen))| {
        let choose = choose.clone();
        let choice = row()
            .w_full()
            .px(13.0)
            .py(9.0)
            .radius(4.0)
            .role("option")
            .checked(chosen)
            .label_static(label)
            .cursor(Cursor::Pointer)
            .on_press(move |app: &mut App, tx: &mut Tx| choose(app, n, tx))
            .child(text(label).font(body(13.0, 400.0)).color(theme.text).nowrap());
        if chosen {
            choice.fill(theme.accent_soft).border(1.0, theme.accent_line)
        } else {
            choice.border(1.0, Color::TRANSPARENT).hover_fill(theme.hover).hover_motion(Anim::INSTANT, Anim::INSTANT)
        }
    });
    let list = col()
        .key("choices")
        .role("listbox")
        .w(width)
        .gap(2.0)
        .padding(5.0)
        .radius(8.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        .box_shadow(shadow())
        .children(choices);
    list.anchored_fit(key, Side::Bottom, Align::Start, 4.0)
        .transition(rune::Transition { insertion: rune::Effect::opacity(0.0), ..rune::Transition::none() })
        .transition_motion(OPEN, Anim::INSTANT)
}
