//! How a summary is written, when that happens by itself, and where it goes.

use rune::{
    Anim, Cursor, Curve, Effect, El, Key, KeyEvent, TextEdit, TextStyle, Transition, Tx, Vec2, col, el, row, text,
    text_input,
};
use serde_json::Value;
use wackchatter_engine::Command;
use wackchatter_engine::memory::Kind;
use wackchatter_library::Job;
use wackchatter_story::js;
use wackchatter_story::memory::PROMPT;
use wackchatter_story::prompt::{Place, Role};

use super::KINDS;
use crate::app::App;
use crate::controls::{FIELD, QUICK, digits, few, in_a_number, range, refill, scrolls, small_switch, solid};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::margin::{AFTER, BEFORE};
use crate::theme::{GLIDE, LEADING, SETTLE, Theme, body, display, mono};

/// The numbers somebody can type, by their place in the settings, with the least and the most they
/// can be.
const NUMBERS: [(&str, f64, f64); 4] =
    [("autoAfter", 1.0, 1e4), ("keepMessages", 0.0, 1e5), ("targetWords", 25.0, 1e6), ("depth", 0.0, 1e4)];
/// What the length of a summary goes up and down by.
const STEP: f64 = 25.0;

const PLACES: [(&str, &str); 4] =
    [("beforeMain", "Before main"), ("afterMain", "After main"), ("atDepth", "In chat"), ("none", "Nowhere")];
const ROLES: [(Role, &str, &str); 3] =
    [(Role::System, "system", "System"), (Role::User, "user", "User"), (Role::Assistant, "assistant", "Assistant")];
const EDITOR: &str = "summary prompt";
const TEMPLATE: &str = "memory template";

/// This number, or as near to it as its field goes.
fn nearest(field: &str, typed: f64) -> f64 {
    let (least, most) = NUMBERS.iter().find(|one| one.0 == field).map_or((0.0, f64::MAX), |one| (one.1, one.2));
    let whole = if field == "targetWords" { (typed / STEP).round() * STEP } else { typed.round() };
    whole.clamp(least, most)
}

impl App {
    /// Changes how summaries are made.
    fn change_habit(&mut self, field: &str, value: impl Into<Value>) {
        let place = if field == "memoryMode" { field.to_owned() } else { format!("summary/{field}") };
        self.memory.sent = self.order(Command::Set { place, value: value.into() });
    }

    fn habit(&self, field: &str) -> f64 {
        let habits = &self.view.desk.habits;
        match field {
            "autoAfter" => habits.style.after as f64,
            "keepMessages" => habits.style.keeps as f64,
            "targetWords" => f64::from(habits.style.words),
            _ => habits.place.depth as f64,
        }
    }

    /// Has the fields say what the settings do.
    pub(super) fn tend_habits(&mut self) {
        if !self.heard(self.memory.sent) {
            return;
        }
        for (field, ..) in NUMBERS {
            // Half a number is one too. It only counts once somebody is done with it.
            if self.memory.typing != Some(field) {
                let now = js::number_to_string(self.habit(field));
                let edit = self.memory.numbers.entry(field).or_default();
                if edit.text != now {
                    refill(edit, now);
                }
            }
        }
        let habits = &self.view.desk.habits;
        if self.memory.typing != Some(TEMPLATE) && self.memory.template.text != habits.place.template {
            refill(&mut self.memory.template, &*habits.place.template);
        }
        if let Some(prompt) = &mut self.memory.prompt
            && prompt.text != habits.style.prompt
        {
            refill(prompt, &*habits.style.prompt);
        }
    }

    /// Takes in the number that was typed, or one that is this much more.
    pub(super) fn take_habit(&mut self, field: &'static str, step: Option<f64>) {
        let Some(edit) = self.memory.numbers.get_mut(field) else { return };
        let typed = js::number(&edit.text).filter(|_| !edit.text.trim().is_empty());
        let Some(typed) = typed else { return };
        let number = nearest(field, typed + step.unwrap_or(0.0));
        let shown = js::number_to_string(number);
        if edit.text != shown {
            refill(edit, shown);
        }
        if number != self.habit(field) {
            self.change_habit(field, js::json_number(number));
        }
    }

    /// Opens what a model is told to do.
    pub fn open_summary_prompt(&mut self, tx: &mut Tx) {
        self.memory.prompt = Some(TextEdit::new(&*self.view.desk.habits.style.prompt));
        self.widen(true);
        tx.focus_when_shown(EDITOR, false);
    }

    fn close_summary_prompt(&mut self) {
        self.memory.prompt = None;
        self.widen(false);
    }

    fn write_summary_prompt(&mut self) {
        if let Some(prompt) = &self.memory.prompt {
            self.change_habit("prompt", prompt.text.to_string());
        }
    }
}

/// Everything about how it is kept, folded away.
pub fn view(app: &App, kind: Kind) -> El {
    let habits = &app.view.desk.habits;
    let (style, place) = (&habits.style, &habits.place);
    let named = |kind: Kind| KINDS.iter().find(|one| one.0 == kind).map_or("", |one| one.1);
    let summary = (kind == Kind::Summary).then(|| {
        let when = if style.auto { format!("every {}", grouped(style.after as u64)) } else { "by hand".into() };
        let hides = if style.hides { format!("keeps {}", grouped(style.keeps as u64)) } else { "hides nothing".into() };
        let words = grouped(u64::from(style.words));
        let how = format!("{words} words · temp {}", js::number_to_string(style.temperature));
        let role = ROLES.iter().find(|one| one.0 == place.role).map_or("", |one| one.1);
        let goes = match place.place {
            Place::Nowhere => "not sent".into(),
            Place::Before => format!("before main · {role}"),
            Place::After => format!("after main · {role}"),
            Place::Depth(depth) => format!("in chat · depth {depth} · {role}"),
        };
        [
            fold(app, "Rhythm", format!("{when} · {hides}"), rhythm),
            fold(app, "How it writes", how, writes),
            fold(app, "Where it goes", goes, goes_where),
        ]
    });
    let new = fold(app, "New chats", named(habits.starts).into(), |app| {
        let theme = &app.look.theme;
        let starts = app.view.desk.habits.starts;
        let kinds = KINDS.map(|(kind, name)| (name, kind == starts));
        let kinds = few("Memory for new chats", kinds, theme, |app: &mut App, n, _| {
            app.change_habit("memoryMode", KINDS[n].0.word());
        });
        vec![line("New chats start with", "", kinds, theme)]
    });
    col().key("habits").w_full().children(summary.into_iter().flatten()).child(new)
}

fn fold(app: &App, name: &'static str, about: String, inside: fn(&App) -> Vec<El>) -> El {
    let theme = &app.look.theme;
    let open = app.memory.unfolded.contains(name);
    let label = text(name.to_uppercase()).font(TextStyle { tracking: 0.8, ..mono(10.0) }).color(theme.faint);
    let about = text(about).font(body(11.5, 400.0)).color(theme.faint).truncate().shrink().min_w(0.0);
    let turn = if open { std::f32::consts::PI } else { 0.0 };
    let sign = icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint).group_color(theme.text);
    let sign = sign.rotate(turn).rotate_motion(Curve::tween(0.25, GLIDE));
    let head = row()
        .w_full()
        .h(43.0)
        .pt(1.0)
        .items_center()
        .gap(10.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static(name)
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| app.turn_memory_fold(name))
        .child(label.group_color(theme.text).nowrap())
        .child(el().grow(1.0))
        .child(about)
        .child(sign);
    let inside = open.then(|| {
        let comes = Effect { offset: Vec2::new(10.0, 0.0), ..Effect::opacity(0.0) };
        col()
            .key("inside")
            .w_full()
            .gap(4.0)
            .pb(14.0)
            .transition(Transition { insertion: comes, ..Transition::none() })
            .transition_motion(Curve::tween(0.25, SETTLE), Anim::INSTANT)
            .children(inside(app))
    });
    col().key(name).w_full().border_sides([1.0, 0.0, 0.0, 0.0], theme.line).child(head).children(inside)
}

/// One of them, with what it is about.
fn line(name: &'static str, about: &'static str, control: El, theme: &Theme) -> El {
    let name = text(name).font(TextStyle { line_height: 13.5 * LEADING, ..FIELD }).color(theme.soft).wrap();
    let small = TextStyle { line_height: 11.5 * LEADING, ..body(11.5, 400.0) };
    let about = (!about.is_empty()).then(|| text(about).font(small).color(theme.faint).wrap());
    let words = col().grow(1.0).min_w(0.0).gap(1.0).child(name).children(about);
    row().w_full().min_h(36.0).items_center().gap(12.0).py(4.0).child(words).child(control)
}

/// What stands beside a control.
fn beside(words: &'static str, theme: &Theme) -> El {
    text(words).font(body(12.5, 400.0)).color(theme.muted).nowrap()
}

/// A number that counts once somebody is done with it.
fn number(app: &App, field: &'static str, label: &'static str, across: f32) -> El {
    let empty = TextEdit::default();
    let edit = app.memory.numbers.get(field).unwrap_or(&empty);
    digits(edit, across, &app.look.theme)
        .font(TextStyle { line_height: 17.0, ..mono(12.0) })
        .key(field)
        .label_static(label)
        .on_edit_opt(move |app: &mut App| app.memory.numbers.get_mut(field))
        .on_submit(move |app: &mut App, _: &mut Tx| app.take_habit(field, None))
        .on_input_key(move |app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let step = if field == "targetWords" { STEP } else { 1.0 };
            let step = match &event.key {
                Key::Up => step,
                Key::Down => -step,
                Key::Text(typed) if !event.mods.cmd && !event.mods.ctrl => return !in_a_number(typed),
                _ => return false,
            };
            app.take_habit(field, Some(step));
            true
        })
        .on_focus_change(move |app: &mut App, on, _: &mut Tx| {
            app.memory.typing = on.then_some(field);
            if !on {
                app.take_habit(field, None);
                app.tend_habits();
            }
        })
}

fn switch(on: bool, label: &'static str, field: &'static str, theme: &Theme) -> El {
    let switch = small_switch(on, theme).label_static(label);
    switch.on_press(move |app: &mut App, _: &mut Tx| app.change_habit(field, !on))
}

fn rhythm(app: &App) -> Vec<El> {
    let theme = &app.look.theme;
    let style = &app.view.desk.habits.style;
    let every = row()
        .items_center()
        .gap(8.0)
        .opacity(if style.auto { 1.0 } else { 0.45 })
        .child(beside("every", theme))
        .child(number(app, "autoAfter", "New messages before it updates", 52.0));
    let auto = switch(style.auto, "Update by itself", "auto", theme);
    let auto = row().items_center().gap(8.0).child(every).child(auto);
    let hides = switch(style.hides, "Hide what’s in memory", "hideCovered", theme);
    let mut all = vec![
        line("Update by itself", "After a reply, once this many are new", auto, theme).key("auto"),
        line("Hide what’s in memory", "Hidden messages leave the prompt", hides, theme).key("hides"),
    ];
    if style.hides {
        let keeps = number(app, "keepMessages", "Messages kept in the prompt", 72.0);
        let keeps = row().items_center().gap(8.0).child(keeps).child(beside("messages", theme));
        all.push(line("Keep the newest", "", keeps, theme).key("keeps"));
    }
    all
}

fn writes(app: &App) -> Vec<El> {
    let theme = &app.look.theme;
    let style = &app.view.desk.habits.style;
    let model = app.view.desk.summarizer.as_deref().unwrap_or("Same as chat");
    let model = row()
        .key("summary model")
        .max_w(240.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(12.0)
        .fill(theme.raised)
        .border(1.0, theme.line)
        .hover_border(theme.line_strong)
        .cursor(Cursor::Pointer)
        .label(format!("Summary model: {model}. Change it"))
        .on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::Summary, tx))
        .child(text(model.to_owned()).font(FIELD).color(theme.text).truncate().shrink().min_w(0.0))
        .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint));
    let words = number(app, "targetWords", "Target length in words", 72.0);
    let words = row().items_center().gap(8.0).child(words).child(beside("words", theme));
    let temperature =
        range("Temp", style.temperature, 0.0..=2.0, 0.05, format!("{:.2}", style.temperature), theme, |app, value| {
            app.change_habit("temperature", value)
        });
    let top_p = range("Top-p", style.top_p, 0.0..=1.0, 0.01, format!("{:.2}", style.top_p), theme, |app, value| {
        app.change_habit("topP", value);
    });
    let first = style.prompt.lines().find(|line| !line.trim().is_empty()).unwrap_or("No prompt").to_owned();
    let first = text(first).font(body(12.5, 400.0)).color(theme.faint).truncate().grow(1.0).min_w(0.0);
    let edit = crate::controls::quiet(&icons::PENCIL, "Edit prompt", theme.muted, theme)
        .on_press(|app: &mut App, tx: &mut Tx| app.open_summary_prompt(tx));
    vec![
        line("Model", "", model, theme),
        line("Length", "A target; models run a little over", words, theme),
        temperature,
        top_p,
        row().w_full().items_center().gap(12.0).py(6.0).child(first).child(edit),
    ]
}

fn goes_where(app: &App) -> Vec<El> {
    let theme = &app.look.theme;
    let place = &app.view.desk.habits.place;
    let small = |words: &str| text(words).font(mono(10.0)).color(theme.faint).nowrap();
    let head = row()
        .w_full()
        .justify_between()
        .child(small("TEMPLATE").font(TextStyle { tracking: 0.8, ..mono(10.0) }))
        .child(small("{{summary}}"));
    let template = text_input(&app.memory.template, TextStyle { line_height: 17.0, ..mono(11.5) })
        .key(TEMPLATE)
        .single_line()
        .w_full()
        .h(32.0)
        .px(10.0)
        .py(7.5)
        .radius(8.0)
        .fill(theme.raised)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .label_static("Template")
        .on_edit(|app: &mut App| &mut app.memory.template)
        .on_input_change(|app: &mut App, _: &mut Tx| {
            let template = app.memory.template.text.to_string();
            app.change_habit("template", template);
        })
        .on_focus_change(|app: &mut App, on, _: &mut Tx| {
            app.memory.typing = on.then_some(TEMPLATE);
            if !on {
                app.tend_habits();
            }
        });
    let here = match place.place {
        Place::Before => 0,
        Place::After => 1,
        Place::Depth(_) => 2,
        Place::Nowhere => 3,
    };
    let places = PLACES.iter().enumerate().map(|(n, one)| (one.1, n == here));
    let places = few("Position", places, theme, |app, n, _| app.change_habit("position", PLACES[n].0));
    let roles = ROLES.map(|(role, _, name)| (name, role == place.role));
    let roles = few("Role", roles, theme, |app, n, _| app.change_habit("role", ROLES[n].1));
    let depth = (here == 2).then(|| {
        let depth = number(app, "depth", "Depth", 52.0);
        line("Depth", "Messages back from the end", depth, theme).key("how deep")
    });
    let template = col().key("template").w_full().gap(8.0).child(head).child(template);
    let mut all = vec![template, line("Position", "", places, theme).key("position")];
    all.extend(depth);
    all.push(line("Role", "", roles, theme).key("role"));
    all
}

/// What a model is told to do, with room to write.
pub fn prompt(app: &App, prompt: &TextEdit, tall: f32) -> El {
    /// Everything over and under the field.
    const REST: f32 = 268.0;
    let theme = &app.look.theme;
    let title = TextStyle { line_height: 23.4, ..display(18.0, 700.0) };
    let title = text("Summary prompt").font(title).color(theme.text).grow(1.0).min_w(0.0);
    let default = crate::controls::quiet(&icons::RESTORE, "Default", theme.muted, theme);
    let default = if prompt.text == *PROMPT {
        default.disabled(true).opacity(0.4).cursor(Cursor::Default)
    } else {
        default.on_press(|app: &mut App, _: &mut Tx| {
            if let Some(prompt) = &mut app.memory.prompt {
                refill(prompt, PROMPT);
            }
            app.write_summary_prompt();
        })
    };
    let done =
        solid("Done", theme.accent, theme.accent_ink).on_press(|app: &mut App, _: &mut Tx| app.close_summary_prompt());
    let head = row().w_full().items_center().gap(8.0).child(title).child(default).child(done);
    let field = text_input(prompt, TextStyle { line_height: 20.0, ..mono(12.5) })
        .key(EDITOR)
        .w_full()
        .min_w(0.0)
        .min_h((tall - REST).max(360.0))
        .px(16.0)
        .py(14.0)
        .wrap_anywhere()
        .no_focus_ring()
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .return_inserts_newline(true)
        .label_static("Summary prompt")
        .on_edit_opt(|app: &mut App| app.memory.prompt.as_mut())
        .on_input_change(|app: &mut App, _: &mut Tx| app.write_summary_prompt())
        .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let leave = event.key == Key::Escape;
            if leave {
                app.close_summary_prompt();
            }
            leave
        });
    let place = scrolls(col().w_full().child(field), theme).grow(1.0).min_h(0.0);
    let place = place.radius(14.0).fill(theme.raised).border(1.0, theme.line_strong);
    let small = |words: String| text(words).font(mono(10.5)).color(theme.faint).nowrap();
    let words = js::words(&prompt.text);
    let foot = row()
        .w_full()
        .justify_between()
        .gap(12.0)
        .child(small("{{words}} · {{char}} · {{user}}".into()))
        .child(small(format!("{} words", grouped(words as u64))));
    col()
        .key("summary prompt page")
        .pt(8.0)
        .pr(AFTER)
        .pb(50.0)
        .pl(BEFORE)
        .gap(10.0)
        .hover_motion(QUICK, QUICK)
        .on_escape(|app: &mut App, _: &mut Tx| app.close_summary_prompt())
        .child(head)
        .child(place)
        .child(foot)
}
