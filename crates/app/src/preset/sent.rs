//! How it is sent: the model, the samplers, and what is written around a chat.

use std::f32::consts::FRAC_PI_2;

use rune::{
    Align, Color, Curve, Effect, El, Key, KeyEvent, TextEdit, Transition, Tx, Vec2, col, el, row, text, text_input,
};
use serde_json::Value;
use wackchatter_engine::{Change, Command};
use wackchatter_library::{Connection, Job, Kind as Provider};
use wackchatter_story::draft::{Kind, Part, Setting};
use wackchatter_story::js;

use super::{dot, value};
use crate::app::App;
use crate::choice::Choices;
use crate::controls::{FIELD, QUICK, field, heading, hint, labelled, lines, select, slider, small_switch};
use crate::icons::{self, icon};
use crate::island::level;
use crate::theme::{SETTLE, Theme, body, mono};

/// A number that goes with every request, on a slider.
struct Sampler {
    key: &'static str,
    name: &'static str,
    /// Only OpenRouter takes it.
    routed: bool,
}

const fn sampler(key: &'static str, name: &'static str, routed: bool) -> Sampler {
    Sampler { key, name, routed }
}

const SAMPLERS: [Sampler; 8] = [
    sampler("temperature", "Temperature", false),
    sampler("top_p", "Top P", false),
    sampler("top_k", "Top K", true),
    sampler("top_a", "Top A", true),
    sampler("min_p", "Min P", true),
    sampler("frequency_penalty", "Frequency penalty", false),
    sampler("presence_penalty", "Presence penalty", false),
    sampler("repetition_penalty", "Repetition penalty", true),
];

const EFFORTS: [(&str, &str); 6] =
    [("auto", "Auto"), ("min", "Min"), ("low", "Low"), ("medium", "Medium"), ("high", "High"), ("max", "Max")];

const NAMES: [(i64, &str); 4] =
    [(-1, "None"), (0, "Default"), (1, "Completion name field"), (2, "Prefix message content")];

/// What is folded away: its name, what is in it, and which settings those are.
const FOLDS: [(&str, &str, &[&str]); 4] = [
    ("More samplers", "Seed, completions", &["seed", "n"]),
    (
        "Formatting",
        "Names, lore and markers",
        &[
            "names_behavior",
            "wi_format",
            "personality_format",
            "scenario_format",
            "new_chat_prompt",
            "new_example_chat_prompt",
            "send_if_empty",
        ],
    ),
    ("Continue", "Nudge and prefill", &["continue_nudge_prompt", "continue_prefill", "continue_postfix"]),
    ("Impersonate", "Prompt", &["impersonation_prompt"]),
];

/// What a setting that isn't on a slider is called, and what else there is to say about it.
fn named(key: &str) -> (&'static str, &'static str) {
    match key {
        "seed" => ("Seed", "-1 lets the provider choose."),
        "n" => ("Completions", "Spares arrive as swipes, and every one is billed."),
        "names_behavior" => ("Names in prompt", ""),
        "wi_format" => ("World Info format", "Use {0} for the lore text."),
        "personality_format" => ("Personality format", ""),
        "scenario_format" => ("Scenario format", ""),
        "new_chat_prompt" => ("New chat marker", ""),
        "new_example_chat_prompt" => ("Example dialogue marker", ""),
        "send_if_empty" => ("Send if history ends on assistant", "Leave empty to send nothing."),
        "continue_nudge_prompt" => ("Continue nudge", ""),
        "continue_prefill" => {
            ("Use assistant prefill", "Moves the partial reply to the end instead of adding a nudge.")
        }
        "continue_postfix" => ("Continue postfix", "Between the existing reply and the new text."),
        "impersonation_prompt" => ("Impersonation prompt", "Sent last when the model writes your message."),
        "stream_openai" => (
            "Endpoint can stream",
            "Turn off only for an endpoint that can’t stream. To read replies whole, turn Streaming off in Settings \
             ▸ Look.",
        ),
        "squash_system_messages" => ("Squash system messages", "Merge system messages that sit together."),
        _ => ("", ""),
    }
}

/// Whether these letters can be part of a number.
pub fn in_a_number(typed: &str) -> bool {
    typed.chars().all(|letter| letter.is_ascii_digit() || matches!(letter, '.' | '-' | '+'))
}

/// From the least to the most a setting takes, and how far one step goes.
fn range(setting: &Setting) -> (f64, f64, f64) {
    match setting.kind {
        Kind::Number(least, most) => (least, most, 0.01),
        Kind::Whole(least, most) => (least as f64, most as f64, 1.0),
        _ => (0.0, 1.0, 1.0),
    }
}

/// This number, or as near to it as the setting goes.
pub fn nearest(setting: &Setting, number: f64) -> f64 {
    let (least, most, step) = range(setting);
    let number = number.clamp(least, most);
    if step < 1.0 { number } else { number.round() }
}

impl App {
    pub fn turn_fold(&mut self, fold: &'static str) {
        if !self.preset.unfolded.remove(fold) {
            self.preset.unfolded.insert(fold);
        }
    }

    /// Has a setting be this number, or as near to it as it goes.
    fn set_number(&mut self, setting: &'static Setting, number: f64) -> f64 {
        let number = nearest(setting, number);
        self.preset.slid = Some((setting.key, number));
        self.put(setting.key, js::json_number(number));
        number
    }

    /// The same, for somebody who isn't typing it.
    fn slide(&mut self, setting: &'static Setting, number: f64) {
        let number = self.set_number(setting, number);
        self.preset.fields.insert(setting.key, TextEdit::new(js::number_to_string(number)));
    }

    fn typed(&mut self, setting: &'static Setting) {
        if let Some(number) = self.preset.fields.get(setting.key).and_then(|field| js::number(&field.text)) {
            self.set_number(setting, number);
        }
    }

    /// What a setting is now: what it was just set to, or what the preset has.
    fn number(&self, setting: &Setting) -> f64 {
        let slid = self.preset.slid.filter(|(key, _)| *key == setting.key).map(|(_, number)| number);
        slid.or_else(|| value(&self.view.bench.draft, setting).as_f64()).unwrap_or_default()
    }
}

/// The sign that something can be unfolded.
pub fn chevron(open: bool, ink: Color) -> El {
    let turn = if open { 0.0 } else { -FRAC_PI_2 };
    icon(&icons::CHEVRON_DOWN, icons::TINY, ink).rotate(turn).rotate_motion(QUICK)
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let connection = app.view.market.pick(Job::Chat).and_then(|pick| app.view.market.source(&pick.connection));
    let connection = connection.map(|source| &source.connection);
    let routes = connection.is_some_and(|connection| connection.kind == Provider::OpenRouter);
    let samplers = SAMPLERS.iter().map(|one| {
        let row = sampled(app, one);
        // It stays in the preset, for whoever uses it elsewhere.
        let off = one.routed && !routes;
        if off { row.opacity(0.45).help("Not sent by this provider (OpenRouter only)") } else { row }
    });
    let samplers = col().w_full().gap(4.0).children(samplers.map(|row| col().w_full().child(row)));
    let neutral = "At its neutral value (0, or 1 for repetition penalty) a sampler is left out of the request.";
    let request = ["stream_openai", "squash_system_messages"].map(|key| turned(app, key));
    let folds = FOLDS.iter().map(|(name, about, keys)| fold(app, name, about, keys));
    col()
        .key("how it is sent")
        .w_full()
        .gap(8.0)
        .child(heading("How it’s sent", None, theme))
        .child(model(app))
        .child(samplers)
        .child(hint(neutral, theme))
        .child(effort(app))
        .child(el().h(2.0))
        .child(heading("The request", None, theme))
        .child(col().w_full().gap(4.0).children(request))
        .children(connection.map(|connection| of_connection(connection, theme)))
        .child(col().w_full().children(folds))
}

/// With a dot beside it once it was changed.
fn changing(app: &App, key: &'static str, name: &str, row: El) -> El {
    let changed = app.view.bench.changes.settings.contains(&key);
    row.children(changed.then(|| dot(name, Part::Setting(key.into()), &app.look.theme)))
}

/// The model chats are answered by. It is picked in the island.
fn model(app: &App) -> El {
    let theme = &app.look.theme;
    let model = app.view.desk.model.as_ref();
    let name = model.map_or("Choose a model", |model| &model.name);
    let ink = if model.is_some() { theme.text } else { theme.faint };
    let from = model.and_then(|model| model.connection.clone());
    let from = from.map(|from| text(from).font(body(12.0, 400.0)).color(theme.faint).truncate().max_w(130.0));
    let button = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(12.0)
        .fill(theme.raised)
        .border(1.0, theme.line)
        .cursor(rune::Cursor::Pointer)
        .label(format!("Chat model: {name}"))
        .on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::Chat, tx))
        .child(icon(&icons::CHIP, icons::SMALL, theme.faint))
        .child(text(name).font(FIELD).color(ink).truncate().grow(1.0).min_w(0.0))
        .children(from)
        .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint));
    let about = "Connections are set up in Settings. Replies, recaps and impersonation use this model.";
    let about = text(about).font(body(11.5, 400.0)).color(theme.faint).wrap();
    col().w_full().gap(6.0).child(button).child(about)
}

/// A slider, with the number beside it.
fn sampled(app: &App, one: &Sampler) -> El {
    let theme = &app.look.theme;
    let Some(setting) = Setting::named(one.key) else { return el() };
    let (least, most, step) = range(setting);
    let slider = slider(format!("slide {}", one.key), one.name, app.number(setting), least..=most, step, theme, {
        move |app, number| app.slide(setting, number)
    });
    let number = app.preset.fields.get(one.key).map(|edit| {
        text_input(edit, rune::TextStyle { line_height: 17.0, ..mono(11.5) })
            .single_line()
            .w(64.0)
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
            .label(format!("{} value", one.name))
    });
    let number = number.map(|field| numeric(field.key(one.key), setting));
    let name = text(one.name).font(body(13.0, 400.0)).color(theme.soft).truncate().grow(1.0).min_w(0.0);
    let row = row().w_full().items_center().gap(10.0).py(3.0).child(name);
    changing(app, one.key, one.name, row.child(slider.w(120.0)).children(number))
}

/// Has a field take a number for this setting, and nothing else.
fn numeric(field: El, setting: &'static Setting) -> El {
    let (.., step) = range(setting);
    field
        .on_edit_opt(move |app: &mut App| app.preset.fields.get_mut(setting.key))
        .on_input_key(move |app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let up = match &event.key {
                Key::Up => 1.0,
                Key::Down => -1.0,
                Key::Text(typed) if !event.mods.cmd && !event.mods.ctrl => return !in_a_number(typed),
                _ => return false,
            };
            let number = app.number(setting) + up * step;
            // Hundredths, and not what is left of them in a computer's own numbers.
            app.slide(setting, (number * 100.0).round() / 100.0);
            true
        })
        .on_input_change(move |app: &mut App, _: &mut Tx| app.typed(setting))
        .on_focus_change(move |app: &mut App, on, _: &mut Tx| {
            if on {
                app.preset.typing = Some(setting.key);
            } else if app.preset.typing == Some(setting.key) {
                app.preset.typing = None;
                // Whatever isn't a number was on its way to one, and never got there.
                let number = js::number_to_string(app.number(setting));
                if app.preset.fields.get(setting.key).is_some_and(|field| *field.text != *number) {
                    app.preset.fields.insert(setting.key, TextEdit::new(number));
                }
            }
        })
}

/// How hard models think, unless somebody said so for the one that is picked.
fn effort(app: &App) -> El {
    let theme = &app.look.theme;
    const KEY: &str = "reasoning_effort";
    let chosen = app.view.bench.draft.text(KEY).to_owned();
    let name = EFFORTS.iter().find(|(word, _)| *word == chosen).map_or("Auto", |(_, name)| name);
    let list = select("preset effort", "Reasoning effort", name, app, move |_| {
        let chosen = EFFORTS.iter().position(|(word, _)| *word == chosen).or(Some(0));
        Choices::new(EFFORTS.map(|(_, name)| name), chosen, |app, n, _| app.put(KEY, EFFORTS[n].0))
    });
    let about = "Preset default. Only reasoning models use this. Auto sends nothing.";
    let list = labelled("Reasoning effort", list, Some(about), theme);
    let own = app.view.desk.model.as_ref().and_then(|model| model.own).map(|own| {
        let own = level(own);
        hint(
            format!(
                "Chat uses {own}, remembered for the selected model. Choose Use preset in the island’s model picker \
                 to follow this default."
            ),
            theme,
        )
    });
    let row = changing(app, KEY, "Reasoning effort", col().w_full().child(list));
    col().w_full().gap(8.0).child(row).children(own)
}

/// Something that is on or off, with what that means.
fn toggle(name: &'static str, about: &'static str, on: bool, theme: &Theme, turn: impl Fn(&mut App) + 'static) -> El {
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

/// One of the preset's own switches.
fn turned(app: &App, key: &'static str) -> El {
    let Some(setting) = Setting::named(key) else { return el() };
    let on = js::truthy(value(&app.view.bench.draft, setting));
    let (name, about) = named(key);
    changing(app, key, name, toggle(name, about, on, &app.look.theme, move |app| app.put(key, !on)))
}

/// What the connection has to say about it, which isn't part of the preset.
fn of_connection(connection: &Connection, theme: &Theme) -> El {
    let keep = |change: fn(&mut Connection)| {
        let mut new = connection.clone();
        change(&mut new);
        move |app: &mut App| {
            app.send(Command::Connection { id: new.id.clone(), change: Change::Put(new.clone()) });
        }
    };
    let counts = connection.counts.unwrap_or(true);
    let shows = toggle(
        "Show reasoning",
        "",
        connection.shows_thinking,
        theme,
        keep(|connection| connection.shows_thinking = !connection.shows_thinking),
    );
    let reports = toggle(
        "Report real token usage",
        "Some OpenAI-compatible proxies reject it.",
        counts,
        theme,
        keep(|connection| connection.counts = Some(!connection.counts.unwrap_or(true))),
    );
    let aside = "saved at once, not with the preset".to_owned();
    col()
        .key("connection")
        .w_full()
        .gap(8.0)
        .mt(10.0)
        .child(heading(&connection.name, Some(aside), theme))
        .child(col().w_full().gap(4.0).child(shows).child(reports))
}

fn fold(app: &App, name: &'static str, about: &'static str, keys: &'static [&'static str]) -> El {
    let theme = &app.look.theme;
    let open = app.preset.unfolded.contains(name);
    let changed = keys.iter().filter(|key| app.view.bench.changes.settings.contains(key)).count();
    let changed =
        (changed > 0).then(|| el().w(6.0).h(6.0).radius(3.0).fill(theme.accent).help(format!("{changed} changed")));
    let head = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .px(2.0)
        .py(10.0)
        .cursor(rune::Cursor::Pointer)
        .hover_group()
        .label_static(name)
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| app.turn_fold(name))
        .child(chevron(open, theme.faint))
        .child(text(name).font(body(13.0, 400.0)).color(theme.soft).group_color(theme.text).nowrap())
        .children(changed)
        .child(el().grow(1.0))
        .child(text(about).font(body(11.0, 400.0)).color(theme.faint).nowrap());
    let inside = open.then(|| {
        let comes = Effect { offset: Vec2::new(16.0, 0.0), ..Effect::opacity(0.0) };
        col()
            .key("inside")
            .w_full()
            .gap(10.0)
            .pt(2.0)
            .pb(14.0)
            .children(keys.iter().map(|key| written(app, key)))
            .transition(Transition { insertion: comes, ..Transition::none() })
            .transition_motion(Curve::tween(0.3, SETTLE), rune::Anim::INSTANT)
    });
    let line = [0.0, 0.0, 1.0, 0.0];
    col().key(name).w_full().border_sides(line, theme.line).child(head).children(inside)
}

/// A setting that is folded away, whatever kind it is.
fn written(app: &App, key: &'static str) -> El {
    let theme = &app.look.theme;
    let (Some(setting), (name, about)) = (Setting::named(key), named(key)) else { return el() };
    if setting.kind == Kind::Switch {
        return turned(app, key);
    }
    let control = if key == "names_behavior" {
        let now = value(&app.view.bench.draft, setting).as_i64();
        let chosen = NAMES.iter().position(|(number, _)| Some(*number) == now);
        select("names in the prompt", name, chosen.map_or("Default", |n| NAMES[n].1), app, move |_| {
            Choices::new(NAMES.map(|(_, name)| name), chosen, move |app, n, _| app.put(key, NAMES[n].0))
        })
    } else {
        let Some(edit) = app.preset.fields.get(key) else { return el() };
        let field = field(edit, key, FIELD, "", theme).label_static(name);
        match setting.kind {
            Kind::Text => {
                let long = matches!(key, "new_chat_prompt" | "continue_nudge_prompt" | "impersonation_prompt");
                let field = if long { lines(field, FIELD, 3.0) } else { field.single_line() };
                field.on_edit_opt(move |app: &mut App| app.preset.fields.get_mut(key)).on_input_change(
                    move |app: &mut App, _: &mut Tx| {
                        if let Some(text) = app.preset.fields.get(key).map(|field| field.text.clone()) {
                            app.put(key, Value::from(&*text));
                        }
                    },
                )
            }
            _ => numeric(field.single_line(), setting),
        }
    };
    let about = (!about.is_empty()).then_some(about);
    let row = col().key(format!("setting {key}")).w_full().child(labelled(name, control, about, theme));
    changing(app, key, name, row)
}
