//! The colours somebody goes by: those of their picture, or some that were picked by hand. They
//! light the room, and colour what is said between quotes. A change counts at once.

use std::f32::consts::{FRAC_PI_2, PI, SQRT_2};
use std::sync::Arc;

use rune::{
    Align, Anim, Color, Cursor, El, Icon, Key, KeyEvent, Shadow, Shape, ShapeGradient, Side, Span, TextEdit, TextStyle,
    Tx, col, el, row, text, text_input,
};
use rune_kit::headless::{ColorPicker, Hsv};
use wackchatter_engine::{Arrange, Command, Recast};
use wackchatter_story::color::{BEHIND_TEXT, Rgb, from_hex, gradient_contrast, to_hex};
use wackchatter_story::palette::{Choice, Palette, SpeakerColors, Speech, Treatment};

use crate::app::App;
use crate::chat::along_letters;
use crate::controls::{hint, off};
use crate::icons::{self, icon};
use crate::popup::{comes, shadow};
use crate::theme::{Theme, Tint, body, mono, solid};

/// Whose they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The persona with this id.
    Persona(Arc<str>),
    /// The character on this card.
    Character(Arc<str>),
}

/// What somebody is doing with them.
#[derive(Default)]
pub struct Colors {
    whose: Option<Whose>,
    /// What was chosen last, and the command that says so. It is newer than what the engine has,
    /// until that has heard of it.
    chosen: Option<(u64, Choice)>,
    /// What is in the field of each colour.
    codes: Vec<TextEdit>,
    /// The one somebody is typing in.
    typing: Option<usize>,
    /// The one that is being picked, as the picker has it: grey has no hue, and the picker knows the
    /// one it had before.
    picking: Option<(usize, Hsv)>,
}

/// How many somebody can have.
const MOST: usize = 3;
/// For somebody without any.
const GREY: Rgb = [163.0, 163.0, 163.0];

const SOLIDS: [(&str, Rgb); 8] = [
    ("Orange", rgb(0xe1_8a_24)),
    ("Red", rgb(0xff_6b_6b)),
    ("Pink", rgb(0xff_8f_a3)),
    ("Purple", rgb(0xa7_8b_fa)),
    ("Blue", rgb(0x51_a0_de)),
    ("Teal", rgb(0x2d_d4_bf)),
    ("Green", rgb(0x46_a7_58)),
    ("Yellow", rgb(0xf7_c9_48)),
];

const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16 & 0xff) as f64, (hex >> 8 & 0xff) as f64, (hex & 0xff) as f64]
}

/// The colour of a whole code. Half of one is on its way to another.
fn whole(code: &str) -> Option<Rgb> {
    let digits = code.trim().trim_start_matches('#').len();
    from_hex(code).filter(|_| digits == 6)
}

/// What a choice comes to, before anything is done with it.
fn colors(choice: &Choice, portrait: Option<&Palette>) -> Vec<Rgb> {
    let theirs = choice.colors.clone().or_else(|| portrait.map(|palette| palette.colors.clone()));
    theirs.filter(|colors| !colors.is_empty()).unwrap_or_else(|| vec![GREY])
}

/// The colours of a portrait with each of them in front once.
fn picks(portrait: &Palette) -> Vec<Vec<Rgb>> {
    let with = |first: &Rgb| {
        let others = portrait.colors.iter().filter(|color| *color != first);
        std::iter::once(first).chain(others).take(MOST).copied().collect()
    };
    portrait.colors.iter().map(with).collect()
}

impl App {
    /// Has the control be about somebody's colours, or about nobody's.
    pub fn color_for(&mut self, whose: Option<Whose>) {
        if self.colors.whose != whose {
            self.colors = Colors { whose, ..Colors::default() };
            self.tend_colors();
        }
    }

    /// What is chosen for them, and the colours of their picture.
    fn coloring(&self) -> Option<(Choice, Option<&Palette>)> {
        let state = &self.colors;
        let (choice, who) = match state.whose.as_ref()? {
            Whose::Persona(id) => {
                let one = self.view.desk.personas.iter().find(|one| one.id == *id)?;
                (&one.colors, &one.who)
            }
            Whose::Character(card) => {
                let person = self.person(card)?;
                (&person.colors, &person.who)
            }
        };
        let newer = state.chosen.as_ref().filter(|(number, _)| !self.heard(*number));
        let choice = newer.map_or(choice, |(_, choice)| choice).clone();
        Some((choice, who.portrait.as_deref().and_then(|portrait| portrait.palette.as_ref())))
    }

    fn choose_colors(&mut self, choice: Choice) {
        let number = match &self.colors.whose {
            Some(Whose::Persona(id)) => {
                let what = Recast::Color(choice.clone());
                self.order(Command::Persona { id: id.to_string(), what })
            }
            Some(Whose::Character(card)) => {
                let choice = choice.clone();
                self.order(Command::Characters(Arrange::Color { card: Arc::clone(card), choice }))
            }
            None => return,
        };
        (self.colors.chosen, self.colors.typing) = (Some((number, choice)), None);
        self.tend_colors();
    }

    /// Changes the colours themselves. From then on they are picked, whatever the picture has.
    fn recolor(&mut self, change: impl FnOnce(&mut Vec<Rgb>)) {
        let Some((choice, portrait)) = self.coloring() else { return };
        let mut colors = colors(&choice, portrait);
        change(&mut colors);
        self.choose_colors(Choice { colors: Some(colors), ..choice });
    }

    fn add_color(&mut self) {
        let Some((choice, portrait)) = self.coloring() else { return };
        let now = colors(&choice, portrait);
        let more = portrait.map_or(&[][..], |portrait| &portrait.candidates);
        let next = more.iter().find(|color| !now.contains(color)).or(now.first()).copied();
        self.recolor(|colors| colors.extend(next));
    }

    /// Takes what is typed as soon as it is a colour.
    fn type_color(&mut self, n: usize) {
        if let Some(color) = self.colors.codes.get(n).and_then(|code| whole(&code.text)) {
            self.recolor(|colors| colors[n] = color);
        }
        self.colors.typing = Some(n);
    }

    /// What is in a field is what it stays at, or goes back to what it was.
    fn finish_color(&mut self, n: usize) {
        let short = self.colors.codes.get(n).and_then(|code| from_hex(&code.text));
        self.colors.typing = None;
        if let Some((Choice { colors: Some(colors), .. }, _)) = self.coloring()
            && let Some(color) = short.filter(|color| colors.get(n) != Some(color))
        {
            self.recolor(|colors| colors[n] = color);
        }
        self.tend_colors();
    }

    pub fn open_picker(&mut self, n: usize) {
        let color = self.coloring().and_then(|(choice, _)| choice.colors?.get(n).copied());
        self.colors.picking = color.map(|color| (n, Hsv::from_srgb8(color.map(|n| n as u8))));
    }

    fn pick_color(&mut self, picked: Hsv) {
        let Some((n, _)) = self.colors.picking else { return };
        self.recolor(|colors| colors[n] = picked.to_srgb8().map(f64::from));
        self.colors.picking = Some((n, picked));
    }

    /// Has the fields and the picker say what the colours are by now.
    pub fn tend_colors(&mut self) {
        let colors = self.coloring().and_then(|(choice, _)| choice.colors).unwrap_or_default();
        let state = &mut self.colors;
        state.codes.resize_with(colors.len(), TextEdit::default);
        for (n, (code, color)) in state.codes.iter_mut().zip(&colors).enumerate() {
            if state.typing != Some(n) && whole(&code.text) != Some(*color) {
                *code = TextEdit::new(to_hex(*color));
            }
        }
        state.picking = state.picking.take().and_then(|(n, picked)| {
            let color = colors.get(n)?.map(|n| n as u8);
            let same = picked.to_srgb8() == color;
            Some((n, if same { picked } else { Hsv::from_srgb8(color).keep_hue(picked) }))
        });
    }
}

/// Everything that can be done with them, one thing under another.
pub fn view(app: &App) -> Option<El> {
    let (choice, portrait) = app.coloring()?;
    let theme = &app.look.theme;
    let colors = colors(&choice, portrait);
    let picked = choice.colors.is_some();

    let theirs = word("From portrait", !picked, theme).on_press(|app: &mut App, _: &mut Tx| {
        if let Some((choice, _)) = app.coloring() {
            app.choose_colors(Choice { colors: None, ..choice });
        }
    });
    let own = word("Custom", picked, theme).on_press(|app: &mut App, _: &mut Tx| app.recolor(|_| ()));
    let sources = group("Palette source").key("palette source").child(theirs).child(own);

    let suggested = portrait.map(picks).filter(|picks| !picks.is_empty()).map(|picks| {
        let picks = picks.into_iter().enumerate().map(|(n, pick)| {
            let on = choice.colors.as_ref() == Some(&pick);
            let codes: Vec<String> = pick.iter().copied().map(to_hex).collect();
            let swatch = el().w(42.0).h(14.0).radius(4.0).linear_gradient(FRAC_PI_2, stops(&pick));
            let number = text((n + 1).to_string()).font(body(13.0, 400.0));
            button(on, theme)
                .gap(8.0)
                .label(format!("Keep portrait palette {}", n + 1))
                .a11y_value(codes.join(", "))
                .help(format!("Keep {}", codes.join(" → ")))
                .on_press(move |app: &mut App, _: &mut Tx| {
                    let pick = pick.clone();
                    app.recolor(move |colors| *colors = pick);
                })
                .child(swatch)
                .child(number.color(if on { theme.text } else { theme.muted }).group_color(theme.text))
        });
        let more = " — choosing one keeps its colours";
        titled("Portrait picks", Some(more), group("Portrait picks").children(picks), theme).key("portrait picks")
    });

    let solids = SOLIDS.map(|(name, color)| {
        let on = choice.colors.as_deref() == Some(&[color][..]);
        el().w(30.0)
            .h(30.0)
            .radius(4.0)
            .fill(solid(color))
            .border(1.0, if on { theme.accent } else { theme.line })
            .hover_border(theme.accent)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .box_shadow(ring(on, theme))
            .cursor(Cursor::Pointer)
            .checked(on)
            .label(format!("Use {name} colour"))
            .help(name)
            .on_press(move |app: &mut App, _: &mut Tx| app.recolor(|colors| *colors = vec![color]))
    });
    let solids = titled("Solid colours", None, group("Solid colours").children(solids), theme).key("solid colours");

    let each = picked.then(|| {
        let each = colors.iter().zip(&app.colors.codes).enumerate();
        let each = each.map(|(n, (color, code))| stop(n, *color, code, colors.len(), theme));
        let more = (colors.len() < MOST)
            .then(|| row().child(word("+ Add colour", false, theme)).key("add a colour"))
            .map(|add| add.on_press(|app: &mut App, _: &mut Tx| app.add_color()));
        col().key("each colour").w_full().gap(8.0).children(each).children(more)
    });

    let takes = |label: &'static str, now: Treatment, all: &[(&'static str, Treatment)], light: bool| {
        let all = all.iter().map(|(name, treatment)| {
            let treatment = *treatment;
            word(name, now == treatment, theme).label(format!("{label}: {name}")).on_press(
                move |app: &mut App, _: &mut Tx| {
                    if let Some((choice, _)) = app.coloring() {
                        app.choose_colors(match light {
                            true => Choice { aura: treatment, ..choice },
                            false => Choice { speech: treatment, ..choice },
                        });
                    }
                },
            )
        });
        titled(label, None, group(label).children(all), theme)
    };
    let (one, many, none) = (Treatment::Solid, Treatment::Gradient, Treatment::Off);
    let treatments = row()
        .key("treatments")
        .w_full()
        .flex_wrap()
        .justify_between()
        .gap(8.0)
        .child(takes("Aura", choice.aura, &[("Single", one), ("Gradient", many)], true))
        .child(takes("Dialogue", choice.speech, &[("Solid", one), ("Gradient", many), ("Off", none)], false));

    let blends = choice.aura == many || choice.speech == many;
    let alike = colors.iter().all(|color| *color == colors[0]);
    let lacking = (blends && alike)
        .then(|| hint("A gradient needs two different colours. Until then, it uses a single colour.", theme))
        .map(|lacking| lacking.key("lacking"));
    let read = if choice.speech == many { &colors[..] } else { &colors[..1] };
    let dim = picked && choice.speech != none && gradient_contrast(read, BEHIND_TEXT) < 4.5;
    let dim = dim.then(|| {
        let words = "This colour or part of the blend may be difficult to read on message bubbles. Your colours are \
                     kept exactly as entered.";
        hint(words, theme).color(Color::srgb(0xf0_a0_20)).key("hard to read")
    });
    // Whoever shows it for a character says so themselves.
    let is_persona = matches!(app.colors.whose, Some(Whose::Persona(_)));
    let plain = (is_persona && !app.view.desk.coloured)
        .then(|| hint("Dialogue colours are switched off in Settings. Aura still follows this palette.", theme))
        .map(|plain| plain.key("switched off"));
    let whole = col().w_full().min_w(0.0).gap(12.0).child(sources).children(suggested).child(solids).children(each);
    let whole = whole.child(treatments).child(preview(&choice, portrait, theme).key("preview"));
    Some(whole.children(lacking).children(dim).children(plain))
}

/// Buttons that belong together.
fn group(label: &'static str) -> El {
    row().flex_wrap().gap(8.0).role("group").label_static(label)
}

/// With what they are for above them.
fn titled(label: &'static str, more: Option<&'static str>, group: El, theme: &Theme) -> El {
    let more = more.map(|more| text(more).font(body(11.0, 400.0)).color(theme.faint).nowrap());
    let label = text(label).font(body(13.0, 400.0)).color(theme.muted).nowrap();
    col().gap(8.0).child(row().items_baseline().px(2.0).child(label).children(more)).child(group)
}

/// Around the one that is chosen.
fn ring(on: bool, theme: &Theme) -> Shadow {
    Shadow { spread: 1.0, color: if on { theme.accent_soft } else { Color::TRANSPARENT }, ..Shadow::default() }
}

/// What a colour is written on, before the room shines through.
fn surface(theme: &Theme) -> Color {
    theme.character.at(0.18, 0.025, 0.7)
}

fn button(on: bool, theme: &Theme) -> El {
    row()
        .min_h(30.0)
        .items_center()
        .justify_center()
        .px(9.0)
        .py(5.0)
        .radius(4.0)
        .fill(surface(theme))
        .border(1.0, if on { theme.accent } else { theme.line })
        .box_shadow(ring(on, theme))
        .hover_group()
        .hover_border(theme.accent)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .checked(on)
}

/// One that is a word.
fn word(label: &'static str, on: bool, theme: &Theme) -> El {
    let ink = if on { theme.text } else { theme.muted };
    let words = text(label).font(body(13.0, 400.0)).color(ink).group_color(theme.text).nowrap();
    button(on, theme).key(label).label_static(label).child(words)
}

/// Colours evenly along the way.
fn stops(colors: &[Rgb]) -> Vec<(f32, Color)> {
    let last = (colors.len() - 1).max(1) as f32;
    let mut stops: Vec<_> = colors.iter().enumerate().map(|(n, color)| (n as f32 / last, solid(*color))).collect();
    // One alone goes all the way.
    if let [(_, only)] = stops[..] {
        stops.push((1.0, only));
    }
    stops
}

fn code(n: usize) -> String {
    format!("colour code {n}")
}

fn swatch(n: usize) -> String {
    format!("colour {n}")
}

/// One of the colours, to be picked, typed, moved and taken out.
fn stop(n: usize, color: Rgb, edit: &TextEdit, count: usize, theme: &Theme) -> El {
    let name = if n == 0 { "Main".to_owned() } else { format!("Colour {}", n + 1) };
    let name = text(name).font(body(11.0, 400.0)).color(theme.muted).nowrap();
    let pick = el()
        .key(swatch(n))
        .w(30.0)
        .h(30.0)
        .center()
        .radius(4.0)
        .fill(surface(theme))
        .border(1.0, theme.line_strong)
        .cursor(Cursor::Pointer)
        .label(format!("Pick colour {}", n + 1))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.open_picker(n);
            tx.focus_when_shown(SHADES, false);
        })
        .child(el().w(24.0).h(24.0).radius(2.0).fill(solid(color)));
    let field = text_input(edit, TextStyle { line_height: 16.0, ..mono(13.0) })
        .key(code(n))
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .h(26.0)
        .px(5.0)
        .py(5.0)
        .radius(4.0)
        .fill(theme.background)
        .border(1.0, theme.line)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .label(format!("Colour {} hex", n + 1))
        .on_edit_opt(move |app: &mut App| app.colors.codes.get_mut(n))
        .on_input_change(move |app: &mut App, _: &mut Tx| app.type_color(n))
        .on_submit(move |app: &mut App, _: &mut Tx| app.finish_color(n))
        .on_input_key(move |app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let stops = event.key == Key::Escape && app.colors.typing.is_some();
            if stops {
                app.colors.typing = None;
                app.tend_colors();
            }
            stops
        })
        .on_focus_change(move |app: &mut App, on, _: &mut Tx| {
            if !on {
                app.colors.typing = None;
                app.tend_colors();
            }
        });
    let small = |sign: &'static Icon, turn: f32, label: &str, why: &'static str, can: bool| {
        let sign = icon(sign, 13.0, theme.muted).group_color(theme.text).rotate(turn);
        let small = button(false, theme).w(28.0).h(30.0).px(0.0).py(0.0).child(sign);
        let small = small.label(format!("{label} {}", n + 1)).help(why);
        if can { small } else { off(small).opacity(0.4) }
    };
    let (first, last) = (n == 0, n + 1 == count);
    let up =
        small(&icons::SEND, 0.0, "Move earlier: colour", if first { "Already first" } else { "Move earlier" }, !first)
            .on_press(move |app: &mut App, _: &mut Tx| app.recolor(|colors| colors.swap(n - 1, n)));
    let down = small(&icons::SEND, PI, "Move later: colour", if last { "Already last" } else { "Move later" }, !last)
        .on_press(move |app: &mut App, _: &mut Tx| app.recolor(|colors| colors.swap(n, n + 1)));
    let why = if count > 1 { "Remove colour" } else { "Keep at least one colour" };
    let away = small(&icons::CLOSE, 0.0, "Remove colour", why, count > 1).on_press(move |app: &mut App, _: &mut Tx| {
        app.recolor(|colors| {
            colors.remove(n);
        });
    });
    row()
        .key(format!("stop {n}"))
        .w_full()
        .items_center()
        .gap(4.0)
        .child(el().w(48.0).child(name))
        .child(pick)
        .child(field)
        .children([up, down, away])
}

/// A light in a box this large, as CSS spreads one: from here to the farthest corner.
pub fn light([w, h]: [f32; 2], [x, y]: [f32; 2], color: Color, ends: f32) -> ShapeGradient {
    let reach = |at: f32, long: f32| SQRT_2 * at.max(1.0 - at) * long;
    ShapeGradient::radial([x * w, y * h], [reach(x, w), reach(y, h)], [(0.0, color), (ends, color.alpha(0.0))])
}

/// What it looks like when they say something.
fn preview(choice: &Choice, portrait: Option<&Palette>, theme: &Theme) -> El {
    const LINE: TextStyle = TextStyle { line_height: 24.0, ..body(15.0, 400.0) };
    const SAID: &str = "“Shall we see where this leads?”";
    let made = SpeakerColors::new(true, choice, portrait);
    let [first, second, third] = Tint::lights(&made.aura);
    let lights = [
        ([0.0, 0.0], first.at(0.62, 0.19, 0.3)),
        ([1.0, 0.2], second.at(0.56, 0.17, 0.22)),
        ([0.5, 1.0], third.at(0.52, 0.16, 0.22)),
    ];
    let words = format!("{SAID} they ask.");
    let mut spans = Vec::new();
    match &made.speech {
        Speech::Colors(colors) if colors.len() > 1 => {
            along_letters(SAID, colors, |at, color| spans.push(Span::new(at.start, at.end).color(color)));
        }
        Speech::Colors(colors) if !colors.is_empty() => {
            spans.push(Span::new(0, SAID.len()).color(solid(colors[0])));
        }
        _ => spans.push(Span::new(0, SAID.len()).color(theme.text)),
    }
    col()
        .w_full()
        .min_h(108.0)
        .justify_center()
        .padding(17.0)
        .gap(8.0)
        .radius(8.0)
        .fill(Color::srgb(0x1b_1b_1f))
        .border(1.0, theme.line)
        .shape_with(move |[w, h], _| {
            lights.iter().rev().fold(Shape::new(), |shape, (at, color)| {
                shape.rounded_rect_gradient([0.0, 0.0, w, h], 8.0, light([w, h], *at, *color, 0.75))
            })
        })
        .child(text("Preview").font(body(11.0, 400.0)).color(theme.muted))
        .child(text(words).font(LINE).color(theme.muted).spans(spans).wrap())
}

const SHADES: &str = "shades of the colour";

/// Where a colour is picked, over everything.
pub fn over(app: &App) -> Vec<El> {
    const WIDE: f32 = 220.0;
    const TALL: f32 = 140.0;
    const STRIP: f32 = 12.0;
    const KNOB: f32 = 14.0;
    let Some((n, hsv)) = app.colors.picking else { return Vec::new() };
    let theme = &app.look.theme;
    let close = |app: &mut App, _: &mut Tx| app.colors.picking = None;
    let picker = ColorPicker::new(hsv).on_change(|app: &mut App, hsv, _| app.pick_color(hsv));
    let knob = |x: f32, y: f32, color: Color| {
        el().size(KNOB, KNOB)
            .absolute(x - KNOB / 2.0, y - KNOB / 2.0)
            .radius(KNOB / 2.0)
            .fill(color)
            .border(2.0, Color::WHITE)
            .box_shadow(Shadow { blur: 2.0, color: Color::BLACK.alpha(0.45), ..Shadow::default() })
            .a11y_hidden()
    };
    let pure = Hsv { s: 1.0, v: 1.0, ..hsv }.to_color();
    let over = || el().size(WIDE, TALL).absolute(0.0, 0.0).radius(8.0).a11y_hidden();
    let shades = el()
        .size(WIDE, TALL)
        .radius(8.0)
        .fill(pure)
        .child(over().linear_gradient(FRAC_PI_2, [(0.0, Color::WHITE), (1.0, Color::WHITE.alpha(0.0))]))
        .child(over().gradient(Color::BLACK.alpha(0.0), Color::BLACK))
        .child(knob(hsv.s * WIDE, (1.0 - hsv.v) * TALL, hsv.to_color()));
    let hues: Vec<_> =
        (0..=6).map(|n| (n as f32 / 6.0, Hsv { h: n as f32 * 60.0, s: 1.0, v: 1.0 }.to_color())).collect();
    let hue = el().size(WIDE, STRIP).radius(STRIP / 2.0).linear_gradient(FRAC_PI_2, hues).child(knob(
        hsv.h / 360.0 * WIDE,
        STRIP / 2.0,
        pure,
    ));
    let whole = col()
        .key("colour picker")
        .padding(13.0)
        .gap(14.0)
        .radius(16.0)
        .fill(theme.solid)
        .border(1.0, theme.line_strong)
        .box_shadow(shadow())
        // It moves with the pointer, and not after it.
        .instant_changes()
        .child(picker.wire_plane(shades).key(SHADES))
        .child(picker.wire_hue(hue).key("hue of the colour"));
    let whole = picker.wire_group(whole, Some("Pick a colour"));
    let whole = whole.anchored_fit(swatch(n), Side::Bottom, Align::Start, 6.0).focus_return(swatch(n)).on_escape(close);
    let beneath = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().cursor(Cursor::Default);
    vec![beneath.key("under the colour picker").on_press(close), comes(whole, Side::Bottom)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = [220.0, 60.0, 60.0];
    const NAVY: Rgb = [20.0, 20.0, 90.0];

    #[test]
    fn a_portrait_can_begin_with_any_of_its_colours() {
        let palette = |colors: &[Rgb]| Palette { colors: colors.to_vec(), candidates: Vec::new() };
        assert_eq!(picks(&palette(&[RED, NAVY])), [vec![RED, NAVY], vec![NAVY, RED]]);
        assert_eq!(picks(&palette(&[RED])), [vec![RED]]);
        assert!(picks(&palette(&[])).is_empty());
    }

    #[test]
    fn a_code_is_a_colour_once_it_is_whole() {
        assert_eq!(whole("#dc3c3c"), Some(RED));
        assert_eq!(whole(" DC3C3C "), Some(RED));
        assert_eq!((whole("#dc3"), whole("#dc3c3"), whole("#dc3c3cc"), whole("red")), (None, None, None, None));
    }

    #[test]
    fn somebody_without_any_begins_with_grey() {
        let theirs = Palette { colors: vec![NAVY], candidates: vec![NAVY, RED] };
        assert_eq!(colors(&Choice::default(), Some(&theirs)), [NAVY]);
        assert_eq!(colors(&Choice { colors: Some(vec![RED]), ..Choice::default() }, Some(&theirs)), [RED]);
        assert_eq!(colors(&Choice::default(), None), [GREY]);
    }
}
