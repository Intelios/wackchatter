//! The preset: what goes to the model with every message, in which order, and how. Whatever is
//! changed counts for the next reply at once, and is only kept when somebody saves it.

mod bar;
mod prompt;
mod prompts;
mod sent;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rune::{Align, Cursor, Cx, Effect, El, Shadow, TextEdit, TextStyle, Transition, Tx, col, el, oklcha, row, text};
use rune_kit::{SortableState, watch_scroll_viewport};
use serde_json::Value;
use wackchatter_engine::{Command, Tune};
use wackchatter_story::draft::{Draft, Part, SETTINGS, Setting};
use wackchatter_story::js;

use self::prompt::Editor;
pub use self::prompt::over;
use crate::app::App;
use crate::choice::{Choices, opens};
use crate::controls::{QUICK, scrolls};
use crate::icons::{self, icon};
use crate::margin::Tool;
use crate::theme::{GLIDE, Theme, body, display, mono};

/// What somebody is doing with it.
///
/// What is written or dragged here is newer than what the engine says, until the engine has heard
/// of all of it. Then everything here follows the engine, so that whatever is put back is back in
/// the fields as well.
#[derive(Default)]
pub struct Preset {
    /// How many times the engine was told to do something.
    sent: u64,
    /// What is in the field of each setting that has one.
    fields: HashMap<&'static str, TextEdit>,
    /// The number somebody is typing, by its field.
    typing: Option<&'static str>,
    /// The setting that was just changed, and to what.
    slid: Option<(&'static str, f64)>,
    /// The prompt that was just moved, and to where.
    moved: Option<(String, usize)>,
    sorting: SortableState,
    /// The prompt that is open. Its editor comes once the engine has it.
    open: Option<String>,
    editor: Option<Editor>,
    /// Another name for the preset, while somebody types it.
    naming: Option<TextEdit>,
    /// The part of the request the pointer is on, here or in the bar.
    hot: Option<String>,
    unfolded: HashSet<&'static str>,
    /// What another press deletes.
    armed: Option<Armed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Armed {
    Preset,
    Prompt,
}

/// The list of prompts, and what it scrolls in.
const PROMPTS: &str = "prompts";
const PAGE: &str = "preset page";

/// Room beside what is in the margin, on the chat's side of it and on the window's.
const BEFORE: f32 = 40.0;
const AFTER: f32 = 18.0;

/// What a setting is, wherever the preset doesn't say so itself.
fn value<'a>(draft: &'a Draft, setting: &Setting) -> &'a Value {
    match draft.get(setting.key) {
        Value::Null => setting.usual(),
        value => value,
    }
}

/// Has a number's field say this number. It is left alone when it does already, in its own way. While
/// somebody types, it is also left alone when what stands there comes to that number: `0.` is on its
/// way to `0.5`, and nothing jumps away under the caret.
fn follow(field: &mut TextEdit, number: f64, typing: bool, nearest: impl Fn(f64) -> f64) {
    let typed = js::number(&field.text);
    let stands = if typing { typed.is_none_or(|typed| nearest(typed) == number) } else { typed == Some(number) };
    if !stands {
        *field = TextEdit::new(js::number_to_string(number));
    }
}

impl App {
    /// Has the engine do something with the preset.
    fn tune(&mut self, tune: Tune) {
        self.preset.sent += 1;
        self.send(Command::Preset(tune));
    }

    fn put(&mut self, place: impl Into<String>, value: impl Into<Value>) {
        self.tune(Tune::Put { place: place.into(), value: value.into() });
    }

    /// Has it weighed for as long as somebody looks.
    pub fn begin_preset(&mut self) {
        self.follow_preset();
        self.tune(Tune::Weigh(true));
    }

    pub fn leave_preset(&mut self) {
        self.preset = Preset { sent: self.preset.sent, ..Preset::default() };
        self.tune(Tune::Weigh(false));
    }

    /// Takes in what became of the preset.
    pub fn tend_preset(&mut self) {
        if self.margin.tool == Some(Tool::Preset) && self.view.bench.heard >= self.preset.sent {
            self.follow_preset();
        }
    }

    fn follow_preset(&mut self) {
        let draft = Arc::clone(&self.view.bench.draft);
        let state = &mut self.preset;
        (state.slid, state.moved) = (None, None);
        for setting in &SETTINGS {
            let field = state.fields.entry(setting.key).or_default();
            match value(&draft, setting) {
                Value::Number(number) => {
                    let typing = state.typing == Some(setting.key);
                    let nearest = |typed| sent::nearest(setting, typed);
                    follow(field, number.as_f64().unwrap_or_default(), typing, nearest);
                }
                Value::String(words) if *field.text != **words => *field = TextEdit::new(&**words),
                _ => {}
            }
        }
        let Some(open) = &state.open else { return };
        match (draft.prompt(open), &mut state.editor) {
            (Some(prompt), Some(editor)) if editor.id == *open => editor.follow(&prompt),
            (Some(prompt), _) => state.editor = Some(Editor::new(&prompt)),
            (None, _) => self.close_prompt(),
        }
    }

    /// Opens a prompt beside the list, or closes the one that is open.
    pub fn turn_prompt(&mut self, id: &str) {
        if self.preset.open.as_deref() == Some(id) {
            return self.close_prompt();
        }
        self.preset.editor = self.view.bench.draft.prompt(id).map(|prompt| Editor::new(&prompt));
        (self.preset.open, self.preset.armed, self.preset.hot) = (Some(id.to_owned()), None, None);
        self.widen(true);
    }

    fn close_prompt(&mut self) {
        (self.preset.open, self.preset.editor, self.preset.armed) = (None, None, None);
        self.widen(false);
    }

    /// Whether another press means it. The first one only asks.
    fn sure_of(&mut self, what: Armed) -> bool {
        let sure = self.preset.armed == Some(what);
        self.preset.armed = (!sure).then_some(what);
        sure
    }
}

/// Whoever goes elsewhere has thought better of it.
fn disarms(button: El) -> El {
    button.on_focus_change(|app: &mut App, on, _: &mut Tx| {
        if !on {
            app.preset.armed = None;
        }
    })
}

/// The name of the preset, which is also where another one is picked.
pub fn title(app: &App) -> El {
    let theme = &app.look.theme;
    let bench = &app.view.bench;
    let name = bench.name.as_deref().unwrap_or("No preset");
    let font = TextStyle { tracking: -0.42, line_height: 30.8, ..display(28.0, 750.0) };
    let switch = row()
        .min_w(0.0)
        .shrink()
        .items_center()
        .gap(8.0)
        .ml(-6.0)
        .px(6.0)
        .radius(10.0)
        .child(text(name).font(font).color(theme.text).truncate().shrink().min_w(0.0))
        .child(icon(&icons::CHEVRON_DOWN, 16.0, theme.faint));
    if bench.changes.count() > 0 {
        let why = format!("{name}: save or revert your changes before switching presets.");
        return row().child(switch.label_static("Preset").a11y_value(name).role("combobox").disabled(true).help(why));
    }
    let switch = switch.hover_fill(theme.hover).hover_motion(QUICK, QUICK);
    row().child(opens(switch, "preset switcher", "Preset", name, app, |app| {
        let bench = &app.view.bench;
        let names = Arc::clone(&bench.names);
        let chosen = bench.names.iter().position(|name| Some(name.as_str()) == bench.name.as_deref());
        Choices::new(bench.names.iter().cloned(), chosen, move |app, n, _| {
            if Some(n) != chosen {
                app.tune(Tune::Pick(names[n].clone()));
            }
        })
        .at_least(280.0)
    }))
}

/// What is said under its name.
pub fn about(app: &App) -> String {
    let blocked = app.view.chat.as_ref().and_then(|chat| chat.blocked.as_deref());
    match (blocked, &app.view.desk.model) {
        (Some(why), _) => why.to_owned(),
        (None, Some(model)) => format!("Preset · {}", model.name),
        (None, None) => "Preset".into(),
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let whole = col();
    let head = col().key("bar").w_full().pt(2.0).pr(AFTER).pl(BEFORE).gap(16.0);
    let head = head.child(bar::view(app)).children(bar::warnings(app));
    if app.view.bench.name.is_none() {
        let none = "This preset can’t be read. Pick another one by its name above, or import one.";
        return whole.child(head.child(hint(none, theme)));
    }
    let whole = whole.child(head);
    if let Some(open) = &app.preset.open {
        let rail = col().key("rail").w(BEFORE + 210.0 + 11.0).pt(16.0).pr(11.0).pb(40.0).pl(BEFORE);
        let editor = app.preset.editor.as_ref().filter(|editor| editor.id == *open);
        let comes = Effect { offset: rune::Vec2::new(16.0, 0.0), ..Effect::opacity(0.0) };
        let editor = editor.map(|editor| {
            let place = col().key(format!("editor of {open}")).grow(1.0).min_w(0.0);
            let place = place.pt(16.0).pr(AFTER).pb(68.0).pl(11.0).gap(14.0);
            scrolls(prompt::view(app, editor, place, cx), theme)
                .transition(Transition { insertion: comes, ..Transition::none() })
                .transition_motion(rune::Curve::tween(0.4, crate::theme::SETTLE), rune::Anim::INSTANT)
        });
        let split = row().key("split").w_full().grow(1.0).min_h(0.0).items_stretch();
        return whole.child(split.child(scrolls(prompts::rail(app, rail), theme)).children(editor));
    }
    let width = app.margin.width(cx.window_width()) - BEFORE - AFTER;
    let page = col().key(PAGE).w_full().grow(1.0).min_h(0.0).pt(16.0).pr(AFTER).pb(68.0).pl(BEFORE).gap(16.0);
    let page = page.child(prompts::context(app, width)).child(prompts::view(app)).child(sent::view(app));
    whole.child(watch_scroll_viewport(scrolls(page, theme), PROMPTS))
}

/// Names what is under it, and runs on as a line to whatever else there is to say.
fn label(words: &str, aside: Option<String>, theme: &Theme) -> El {
    let words = text(words.to_uppercase()).font(TextStyle { tracking: 0.8, ..mono(10.0) }).color(theme.faint);
    let aside = aside.map(|aside| text(aside).font(mono(10.0)).color(theme.faint).nowrap());
    let line = el().grow(1.0).min_w(8.0).h(1.0).fill(theme.line);
    row().w_full().items_center().gap(8.0).child(words.nowrap()).child(line).children(aside)
}

/// Small print.
fn hint(words: impl Into<String>, theme: &Theme) -> El {
    text(words.into()).font(body(12.5, 400.0)).color(theme.faint).wrap().shrink().min_w(0.0)
}

/// A pill with only a line around it.
fn ghost(sign: &'static rune::Icon, label: &'static str, ink: rune::Color, theme: &Theme) -> El {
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
        .label_static(label)
        .child(icon(sign, icons::TINY, ink).group_color(theme.text))
        .child(text(label).font(body(12.5, 400.0)).color(ink).group_color(theme.text).nowrap())
}

/// In the gutter beside something that was changed since the last save: a dot that puts it back.
fn dot(name: &str, part: Part, theme: &Theme) -> El {
    /// The dot, and how much further it can be pressed.
    const DOT: f32 = 7.0;
    const REACH: f32 = 6.0;
    const WHOLE: f32 = DOT + 2.0 * REACH;
    let ring = Shadow { spread: 3.0, color: oklcha(0.12, 0.02, theme.character.hue, 1.0), ..Shadow::default() };
    let dot = el().w(DOT).h(DOT).radius(DOT / 2.0).fill(theme.accent).box_shadow(ring);
    let button = el()
        .w(WHOLE)
        .h(WHOLE)
        .center()
        .radius(WHOLE / 2.0)
        .cursor(Cursor::Pointer)
        .hover_scale(1.35)
        .label(format!("Put {name} back"))
        .help(format!("Changed since the last save. Click to put {name} back."))
        .on_press(move |app: &mut App, _: &mut Tx| app.tune(Tune::Back(part.clone())))
        .child(dot);
    let comes = Effect { scale: 0.5, small_scale: true, ..Effect::opacity(0.0) };
    row()
        .key("changed")
        .pin(Some(-15.0 - REACH), Some(0.0), None, Some(0.0))
        .items_center()
        .child(button)
        .transition(Transition { insertion: comes, ..Transition::none() })
        .transition_motion(rune::Curve::tween(0.3, GLIDE), rune::Anim::INSTANT)
}

/// Letters on the right of their place.
fn end(words: El) -> El {
    words.align(Align::End)
}
