//! Small controls that turn up everywhere.

use std::borrow::Cow;
use std::f32::consts::FRAC_PI_2;
use std::ops::RangeInclusive;

use rune::{
    Align, Anim, Color, Cursor, Curve, Easing, Effect, El, Icon, ScrollSpec, Shadow, TextEdit, TextStyle, Transition,
    Tx, Vec2, col, el, oklcha, row, text, text_input,
};
use rune_kit::headless::{Slider, SliderChangePhase};
use rune_kit::{ScrollBar, ScrollBarStyle};
use wackchatter_story::js;

use crate::app::App;
use crate::choice::{Choices, opens};
use crate::icons::{self, icon};
use crate::theme::{GLIDE, LEADING, SETTLE, Theme, body, mono};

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
pub fn lines(field: El, font: TextStyle, count: f32, theme: &Theme) -> El {
    field.min_h(count * font.line_height + 16.0).spellcheck(theme.spells)
}

/// Has a button that asks for another press forget about it once somebody goes elsewhere, with the
/// pointer or with the keyboard: they have thought better of it.
pub fn disarms(button: El, disarm: fn(&mut App)) -> El {
    let goes = move |app: &mut App, here: bool, _: &mut Tx| {
        if !here {
            disarm(app);
        }
    };
    button.on_hover_change(goes).on_focus_change(goes)
}

/// Names what is under it in a tool, and runs on as a line to whatever else there is to say.
pub fn heading(words: &str, aside: Option<String>, theme: &Theme) -> El {
    let small = TextStyle { line_height: 13.0, ..mono(10.0) };
    let words = text(words.to_uppercase()).font(TextStyle { tracking: 0.8, ..small }).color(theme.faint);
    let aside = aside.map(|aside| text(aside).font(small).color(theme.faint).nowrap());
    let line = el().grow(1.0).min_w(8.0).h(1.0).fill(theme.line);
    row().w_full().items_center().gap(8.0).child(words.nowrap()).child(line).children(aside)
}

/// Small print.
pub fn hint(words: impl Into<String>, theme: &Theme) -> El {
    text(words.into()).font(body(12.5, 400.0)).color(theme.faint).wrap().shrink().min_w(0.0)
}

/// The way back to a list from one of the things in it.
pub fn back(label: &'static str, theme: &Theme, go: fn(&mut App, &mut Tx)) -> El {
    let link = row()
        .items_center()
        .gap(6.0)
        .ml(-6.0)
        .pt(4.0)
        .pr(10.0)
        .pb(4.0)
        .pl(6.0)
        .radius(14.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .on_press(go)
        .child(icon(&icons::CHEVRON_LEFT, icons::SMALL, theme.muted).group_color(theme.text))
        .child(text(label).font(body(13.0, 400.0)).color(theme.muted).group_color(theme.text).nowrap());
    row().child(link)
}

/// Where somebody types to find something in a tool. What comes of it is up to whoever has it.
pub fn seek(edit: &TextEdit, key: &'static str, label: &'static str, hint: String, theme: &Theme) -> El {
    text_input(edit, FIELD)
        .key(key)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .label_static(label)
}

/// The box around that.
pub fn sought(field: El, theme: &Theme) -> El {
    row()
        .grow(1.0)
        .min_w(0.0)
        .h(38.0)
        .items_center()
        .gap(8.0)
        .px(13.0)
        .radius(12.0)
        .fill(theme.raised)
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .child(icon(&icons::SEARCH, icons::SMALL, theme.faint))
        .child(field)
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

/// The same as small as its words, for the end of a line.
pub fn few(
    label: &'static str,
    all: impl IntoIterator<Item = (&'static str, bool)>,
    theme: &Theme,
    pick: impl Fn(&mut App, usize, &mut Tx) + Clone + 'static,
) -> El {
    let all = all.into_iter().enumerate().map(|(n, (words, here))| {
        let pick = pick.clone();
        let one = row()
            .key(words)
            .h(26.0)
            .center()
            .px(10.0)
            .radius(7.0)
            .cursor(Cursor::Pointer)
            .role("radio")
            .checked(here)
            .label_static(words)
            .preserve_focus_on_press(true)
            .on_press(move |app: &mut App, tx: &mut Tx| pick(app, n, tx))
            .child(text(words).font(body(12.0, 400.0)).color(if here { theme.text } else { theme.faint }).nowrap());
        if here { one.fill(theme.hover) } else { one }
    });
    row().padding(3.0).radius(10.0).fill(theme.raised).role("radiogroup").label_static(label).children(all)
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

/// The smaller one of a list, without a line around it.
pub fn small_switch(on: bool, theme: &Theme) -> El {
    const KNOB: f32 = 12.0;
    let knob = el()
        .absolute(2.0, 2.0)
        .w(KNOB)
        .h(KNOB)
        .radius(KNOB / 2.0)
        .fill(if on { theme.accent_ink } else { theme.soft })
        .offset(if on { KNOB } else { 0.0 }, 0.0)
        .offset_motion(Anim::new(Curve::tween(0.25, GLIDE)));
    let switch = el().w(28.0).h(16.0).radius(8.0).role("switch").checked(on).cursor(Cursor::Pointer).child(knob);
    switch.fill(if on { theme.accent } else { theme.hover })
}

/// A field that opens a list to choose from.
pub fn select(
    key: &'static str,
    label: &'static str,
    chosen: &str,
    app: &App,
    choices: impl Fn(&App) -> Choices + 'static,
) -> El {
    let theme = &app.look.theme;
    let open = app.is_choosing(key);
    let chevron = icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint);
    let field = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(12.0)
        .fill(theme.raised)
        .border(1.0, if open { theme.accent_line } else { theme.line })
        .child(text(chosen).font(FIELD).color(theme.text).truncate().grow(1.0).min_w(0.0))
        .child(chevron.rotate(if open { std::f32::consts::PI } else { 0.0 }).rotate_motion(QUICK));
    opens(field, key, label, chosen, app, choices)
}

/// A thumb on a line, to be dragged from the least to the most. `change` hears of every step on the way.
pub fn slider(
    key: impl Into<String>,
    label: &'static str,
    value: f64,
    range: RangeInclusive<f64>,
    step: f64,
    theme: &Theme,
    change: impl Fn(&mut App, f64) + 'static,
) -> El {
    const THUMB: f32 = 14.0;
    const TALL: f32 = 24.0;
    let slider = Slider::new_f64(key, value).range_f64(range).step_f64(step).knob_size(THUMB).label(label);
    let share = slider.spec().frac(value as f32);
    let line = el().pin(Some(0.0), Some((TALL - 3.0) / 2.0), Some(0.0), None).h(3.0).radius(1.5).fill(theme.hover);
    let grow = |share: f32| el().grow(share).flex_basis(0.0).h(1.0);
    let thumb = el().w(THUMB).h(THUMB).radius(THUMB / 2.0).fill(theme.accent).group_motion(QUICK, QUICK);
    let place = row().w_full().h(TALL).items_center().child(grow(share)).child(thumb).child(grow(1.0 - share));
    let looks = el().w_full().h(TALL).cursor(Cursor::Pointer).child(line).child(place);
    // Hundredths, and not what is left of them in a computer's own numbers.
    let whole = move |value: f64| if step < 1.0 { (value * 100.0).round() / 100.0 } else { value.round() };
    slider.content(looks).on_change_f64(move |app: &mut App, value, _| change(app, whole(value))).build()
}

/// One of the settings: what it is called, something short about it, and what changes it.
pub fn setting(name: &'static str, about: impl Into<Cow<'static, str>>, control: El, theme: &Theme) -> El {
    let name = text(name).font(TextStyle { line_height: 13.5 * LEADING, ..FIELD }).color(theme.soft).wrap();
    let small = TextStyle { line_height: 11.5 * LEADING, ..body(11.5, 400.0) };
    let about: Cow<'static, str> = about.into();
    let about = (!about.is_empty()).then(|| text(about).font(small).color(theme.faint).wrap());
    let words = col().grow(1.0).min_w(0.0).gap(1.0).child(name).children(about);
    row().w_full().min_h(36.0).items_center().gap(12.0).py(4.0).child(words).child(control)
}

/// A number on a line of its own: what it is called, a thumb to drag, and what it comes to. `change`
/// also hears whether somebody still holds it.
pub fn range(
    label: &'static str,
    value: f64,
    span: RangeInclusive<f64>,
    step: f64,
    shown: String,
    theme: &Theme,
    change: impl Fn(&mut App, f64, bool) + 'static,
) -> El {
    const THUMB: f32 = 16.0;
    const LINE: f32 = 4.0;
    const TALL: f32 = 22.0;
    let slider = Slider::new_f64(label, value).range_f64(span).step_f64(step).knob_size(THUMB).label(label);
    let share = slider.spec().frac(value as f32);
    let over = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let part = |share: f32| el().grow(share).flex_basis(0.0).h(LINE);
    let line = over().center().child(el().w_full().h(LINE).radius(LINE / 2.0).fill(theme.raised));
    let taken = part(share).radius(LINE / 2.0).fill(theme.accent).mr(-LINE);
    let ring = Shadow { spread: 4.0, color: theme.accent_soft, ..Shadow::default() };
    let thumb = el().w(THUMB).h(THUMB).radius(THUMB / 2.0).fill(theme.text).box_shadow(ring);
    let place = row().w_full().h(TALL).items_center().child(taken).child(thumb).child(part(1.0 - share));
    let looks = el().w_full().h(TALL).cursor(Cursor::Pointer).child(line).child(place);
    let whole = move |value: f64| if step < 1.0 { (value * 100.0).round() / 100.0 } else { value.round() };
    let change = move |app: &mut App, value: f64, phase: SliderChangePhase| {
        change(app, whole(value), phase == SliderChangePhase::Live);
    };
    let slider = slider.content(looks).on_change_phase_f64(change).build();
    let name = text(label).font(FIELD).color(theme.soft).nowrap().w(70.0);
    let shown = text(shown).font(mono(11.0)).color(theme.muted).nowrap().w(54.0).align(Align::End);
    let row = row().items_center().gap(12.0).mx(-8.0).px(8.0).py(6.0).radius(12.0);
    row.child(name).child(el().grow(1.0).min_w(0.0).child(slider)).child(shown)
}

/// A thin pill with a sign, which only has a line around it.
pub fn quiet(sign: &'static Icon, label: impl Into<Cow<'static, str>>, ink: Color, theme: &Theme) -> El {
    let label = label.into();
    row()
        .h(30.0)
        .items_center()
        .gap(6.0)
        .px(12.0)
        .radius(15.0)
        .border(1.0, theme.line)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(label.to_string())
        .child(icon(sign, icons::TINY, ink).group_color(theme.text))
        .child(text(label).font(body(12.5, 400.0)).color(ink).group_color(theme.text).nowrap())
}

/// The one that deletes something, once it was pressed the first time or before that.
pub fn deletes(label: &'static str, armed: bool, theme: &Theme) -> El {
    if armed {
        quiet(&icons::TRASH, "Click again to delete", theme.danger, theme).border(1.0, theme.danger_line)
    } else {
        quiet(&icons::TRASH, label, theme.muted, theme)
    }
}

/// One of a few that can be picked together, or that show something else.
pub fn chip(label: impl Into<String>, on: bool, theme: &Theme) -> El {
    let ink = if on { theme.text } else { theme.muted };
    row()
        .h(24.0)
        .items_center()
        .px(10.0)
        .radius(12.0)
        .fill(if on { theme.accent_soft } else { Color::TRANSPARENT })
        .border(1.0, if on { theme.accent_line } else { theme.line })
        .hover_group()
        .cursor(Cursor::Pointer)
        .checked(on)
        .child(text(label.into()).font(body(12.0, 400.0)).color(ink).group_color(theme.text).nowrap())
}

/// Something short that is so of what stands in front of it.
pub fn tag(words: impl Into<String>, ink: Color, theme: &Theme) -> El {
    let words = text(words.into()).font(mono(9.5)).color(ink).nowrap();
    el().px(5.0).py(1.0).radius(5.0).border(1.0, theme.line).child(words)
}

/// Something that is on or off, with what that means.
pub fn toggle(
    name: &'static str,
    about: &'static str,
    on: bool,
    theme: &Theme,
    turn: impl Fn(&mut App) + 'static,
) -> El {
    let about = (!about.is_empty()).then(|| text(about).font(body(11.5, 400.0)).color(theme.faint).wrap().min_w(0.0));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(text(name).font(body(13.0, 400.0)).color(theme.soft).wrap())
        .children(about);
    let switch = small_switch(on, theme).label_static(name).on_press(move |app: &mut App, _: &mut Tx| turn(app));
    row().w_full().items_center().justify_between().gap(12.0).py(6.0).child(words).child(switch)
}

/// The sign that something can be unfolded.
pub fn chevron(open: bool, ink: Color) -> El {
    let turn = if open { 0.0 } else { -FRAC_PI_2 };
    icon(&icons::CHEVRON_DOWN, icons::TINY, ink).rotate(turn).rotate_motion(QUICK)
}

/// What is folded away under a line that says what it is, and in short what is in it. `mark` stands
/// behind the name.
pub fn fold(
    name: &'static str,
    about: impl Into<String>,
    mark: Option<El>,
    inside: Option<El>,
    theme: &Theme,
    turn: impl Fn(&mut App) + 'static,
) -> El {
    let open = inside.is_some();
    let about = text(about.into()).font(body(11.0, 400.0)).color(theme.faint).truncate().shrink().min_w(0.0);
    let head = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .px(2.0)
        .py(10.0)
        .cursor(Cursor::Pointer)
        .hover_group()
        .label_static(name)
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| turn(app))
        .child(chevron(open, theme.faint))
        .child(text(name).font(body(13.0, 400.0)).color(theme.soft).group_color(theme.text).nowrap())
        .children(mark)
        .child(el().grow(1.0))
        .child(about);
    let inside = inside.map(|inside| {
        let comes = Effect { offset: Vec2::new(16.0, 0.0), ..Effect::opacity(0.0) };
        inside
            .key("inside")
            .w_full()
            .gap(10.0)
            .pt(2.0)
            .pb(14.0)
            .transition(Transition { insertion: comes, ..Transition::none() })
            .transition_motion(Curve::tween(0.3, SETTLE), Anim::INSTANT)
    });
    col().key(name).w_full().border_sides([0.0, 0.0, 1.0, 0.0], theme.line).child(head).children(inside)
}

/// Has a field say something else. Whoever is in it stays there: a new `TextEdit` in its place would
/// take the keyboard away from them.
pub fn refill(field: &mut TextEdit, text: impl Into<String>) {
    let focused = field.focused;
    *field = TextEdit::new(text);
    field.focused = focused;
}

/// Whether these letters can be part of a number.
pub fn in_a_number(typed: &str) -> bool {
    typed.chars().all(|letter| letter.is_ascii_digit() || matches!(letter, '.' | '-' | '+'))
}

/// Has a number's field say this number. It is left alone when it does already, in its own way. While
/// somebody types, it is also left alone when what stands there comes to that number: `0.` is on its
/// way to `0.5`, and nothing jumps away under the caret.
pub fn follow_number(field: &mut TextEdit, number: f64, typing: bool, nearest: impl Fn(f64) -> f64) {
    let typed = js::number(&field.text);
    let stands = if typing { typed.is_none_or(|typed| nearest(typed) == number) } else { typed == Some(number) };
    if !stands {
        refill(field, js::number_to_string(number));
    }
}

/// A small field for a number, its digits on the right.
pub fn digits(edit: &TextEdit, across: f32, theme: &Theme) -> El {
    text_input(edit, TextStyle { line_height: 17.0, ..mono(11.5) })
        .single_line()
        .w(across)
        .h(28.0)
        .px(8.0)
        .py(5.5)
        .radius(8.0)
        .fill(theme.raised)
        .align(Align::End)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
}

fn sign_only() -> El {
    row().h(30.0).min_w(30.0).center().gap(6.0).px(7.0).radius(9.0)
}

/// Something that can be done, as a sign only, or why it can't be now.
pub fn act(sign: &'static Icon, label: &'static str, why_not: Option<&'static str>, theme: &Theme) -> El {
    let button = sign_only().label_static(label).help(why_not.unwrap_or(label));
    let sign = icon(sign, icons::SMALL, theme.faint);
    if why_not.is_some() {
        return button.disabled(true).opacity(0.4).cursor(Cursor::Default).child(sign);
    }
    let button = button.hover_group().hover_fill(theme.hover).hover_motion(QUICK, QUICK).cursor(Cursor::Pointer);
    button.child(sign.group_color(theme.text).group_motion(QUICK, QUICK))
}

/// The same for deleting something, once it was pressed the first time.
pub fn act_again(label: &'static str, theme: &Theme) -> El {
    sign_only()
        .fill(theme.danger_soft)
        .border(1.0, theme.danger_line)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .help("Click again to delete")
        .child(icon(&icons::TRASH, icons::SMALL, theme.danger))
        .child(text("Click again").font(body(12.0, 400.0)).color(theme.danger).nowrap())
}

/// A number in the middle of a sentence.
pub fn counted(edit: &TextEdit, theme: &Theme) -> El {
    text_input(edit, TextStyle { line_height: 22.0, ..body(13.5, 600.0) })
        .single_line()
        .w(64.0)
        .h(24.0)
        .px(7.0)
        .py(1.0)
        .radius(7.0)
        .fill(theme.accent_soft)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
}

/// What something is called, as a field that only looks like one once somebody is on it.
pub fn title_field(edit: &TextEdit, font: TextStyle, tall: f32, beside: f32, theme: &Theme) -> El {
    text_input(edit, font)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .h(tall)
        .ml(-beside)
        .px(beside)
        .py((tall - font.line_height) / 2.0)
        .radius(10.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .hover_fill(theme.raised)
        .no_focus_ring()
        .focus_fill(theme.raised)
}

/// Closes what is open beside a list.
pub fn closes(label: &'static str, theme: &Theme) -> El {
    el().w(34.0)
        .h(34.0)
        .center()
        .radius(17.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(icon(&icons::CLOSE, icons::SMALL, theme.muted).group_color(theme.text))
}

/// A large field for what a model reads as it stands.
pub fn written(edit: &TextEdit, tall: f32, theme: &Theme) -> El {
    text_input(edit, WRITTEN)
        .w_full()
        .min_w(0.0)
        .min_h(tall)
        .px(16.0)
        .py(14.0)
        .wrap_anywhere()
        .radius(14.0)
        .fill(deep(theme))
        .border(1.0, theme.line)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .color(theme.soft)
        .caret(theme.text, theme.selection)
}

/// The letters in it, and what is behind them.
pub const WRITTEN: TextStyle = TextStyle { line_height: 21.875, ..mono(12.5) };

pub fn deep(theme: &Theme) -> Color {
    oklcha(0.1, 0.015 * theme.character.chroma, theme.character.hue, 0.6)
}
