//! One prompt, opened up: what it says, whose words it goes in as, and where.

use rune::{
    Anim, Color, Cursor, Cx, El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, oklcha, row, text, text_input,
};
use serde_json::Value;
use wackchatter_engine::Tune;
use wackchatter_story::draft::{DEPTH, Part, Prompt};
use wackchatter_story::js;

use super::{Armed, disarms, follow, ghost};
use crate::app::App;
use crate::choice::{Choices, opens};
use crate::controls::{QUICK, small_switch};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::line::Offers;
use crate::theme::{Theme, body, display, mono};

pub const NAME: &str = "prompt name";
const TEXT: &str = "prompt text";
const ORDER: &str = "prompt order";

/// How much of the window its text takes, however short it is.
const TALL: f32 = 0.46;
const WRITTEN: TextStyle = TextStyle { line_height: 21.875, ..mono(12.5) };

const ROLES: [&str; 4] = ["system", "user", "assistant", "documentation"];
const PLACES: [&str; 2] = ["in its place in the list", "into the chat"];

/// The kinds of replies a prompt can be only for, as the format has them.
const KINDS: [(&str, &str); 6] = [
    ("normal", "Normal"),
    ("continue", "Continue"),
    ("swipe", "Swipe"),
    ("regenerate", "Regenerate"),
    ("impersonate", "Impersonate"),
    ("quiet", "Quiet"),
];

/// What is in its fields.
pub struct Editor {
    pub id: String,
    name: TextEdit,
    text: TextEdit,
    order: TextEdit,
    offers: Offers,
    /// Whether somebody writes in its text, and in its order.
    writing: bool,
    ordering: bool,
}

impl Editor {
    pub fn new(prompt: &Prompt<'_>) -> Self {
        let mut name = TextEdit::new(prompt.name);
        // A new one is called something else in a moment.
        name.set_selection(0, prompt.name.len());
        Self {
            id: prompt.id.to_owned(),
            name,
            text: TextEdit::new(prompt.content),
            order: TextEdit::new(js::number_to_string(prompt.order)),
            offers: Offers::default(),
            writing: false,
            ordering: false,
        }
    }

    /// Has the fields say what the prompt does.
    pub fn follow(&mut self, prompt: &Prompt<'_>) {
        // One without a name is called by its id, which nobody typed.
        if *self.name.text != *prompt.name && !(self.name.text.is_empty() && prompt.name == prompt.id) {
            self.name = TextEdit::new(prompt.name);
        }
        if *self.text.text != *prompt.content {
            self.text = TextEdit::new(prompt.content);
        }
        follow(&mut self.order, prompt.order, self.ordering, |typed| typed);
    }
}

/// How far from the end of the chat that is.
fn words(depth: u64) -> String {
    match depth {
        0 => "after the last message".into(),
        1 => "1 message from the end".into(),
        _ => format!("{depth} messages from the end"),
    }
}

/// Where what the app fills in comes from.
fn source(id: &str) -> &'static str {
    match id {
        "chatHistory" => "the chat’s messages, newest kept first",
        "worldInfoBefore" => "lore that fires before the card",
        "worldInfoAfter" => "lore that fires after the card",
        "charDescription" => "the character card’s description",
        "charPersonality" => "the character card’s personality",
        "scenario" => "the character card’s scenario",
        "personaDescription" => "your persona’s description",
        "dialogueExamples" => "the character card’s example dialogue",
        _ => "the chat",
    }
}

impl App {
    /// Changes something about the prompt that is open.
    fn change_prompt(&mut self, part: &str, value: impl Into<Value>) {
        if let Some(open) = &self.preset.open {
            self.put(format!("prompt/{open}/{part}"), value);
        }
    }

    fn write_prompt(&mut self, change: impl FnOnce(&mut Editor)) {
        let Some(editor) = &mut self.preset.editor else { return };
        let before = editor.text.text.clone();
        change(editor);
        let text = editor.text.text.clone();
        if text != before {
            self.change_prompt("content", &*text);
        }
    }

    fn turn_kind(&mut self, kind: &'static str) {
        let Some(open) = &self.preset.open else { return };
        let mut only: Vec<String> = self.view.bench.draft.only(open).into_iter().map(str::to_owned).collect();
        match only.iter().position(|one| one == kind) {
            Some(at) => _ = only.remove(at),
            None => only.push(kind.to_owned()),
        }
        self.change_prompt("only", only);
    }

    fn rank_prompt(&mut self, step: Option<f64>) {
        let Some(editor) = &mut self.preset.editor else { return };
        let Some(order) = js::number(&editor.order.text) else { return };
        let order = order + step.unwrap_or(0.0);
        if step.is_some() {
            editor.order = TextEdit::new(js::number_to_string(order));
        }
        self.change_prompt("order", js::json_number(order));
    }
}

/// Something in the sentence that can be chosen, and the list to choose from.
fn word(
    key: &'static str,
    label: &'static str,
    chosen: String,
    app: &App,
    choices: impl Fn(&App) -> Choices + 'static,
) -> El {
    let theme = &app.look.theme;
    let lit = theme.character.at(0.77, 0.15, 0.26);
    let chevron = icon(&icons::CHEVRON_DOWN, 11.0, theme.text).opacity(0.7);
    let word = row()
        .items_center()
        .gap(3.0)
        .h(23.6)
        .pr(7.0)
        .pl(8.0)
        .radius(8.0)
        .fill(if app.is_choosing(key) { lit } else { theme.accent_soft })
        .hover_fill(lit)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .child(text(chosen.as_str()).font(body(13.5, 600.0)).color(theme.text).nowrap())
        .child(chevron);
    opens(word, key, label, &chosen, app, move |app| choices(app).in_order().at_least(230.0))
}

/// How it is sent, in a sentence whose words can be changed.
fn how(app: &App, editor: &Editor, prompt: &Prompt<'_>) -> El {
    let theme = &app.look.theme;
    const LINE: f32 = 27.0;
    let say = |words: &'static str| {
        let font = TextStyle { line_height: LINE, ..body(13.5, 400.0) };
        text(words).font(font).color(theme.soft)
    };
    // What stands behind a word stays with it.
    let ends = |key: &'static str, word: El, end: &'static str| {
        row().key(key).items_center().mr(4.0).child(word).child(say(end).nowrap())
    };
    let line = row().w_full().flex_wrap().items_center();
    let role = {
        let role = prompt.role.to_owned();
        let filled = prompt.is_filled();
        word("prompt role", "Role", role.clone(), app, move |_| {
            // What the app fills in is always sent.
            let roles = &ROLES[..if filled { 3 } else { 4 }];
            let chosen = roles.iter().position(|one| *one == role);
            Choices::new(roles.iter().copied(), chosen, |app, n, _| app.change_prompt("role", ROLES[n]))
        })
    };
    if prompt.is_notes() {
        let rest = say(": notes for you and the Preset Co-Creator, never sent.").wrap().shrink().min_w(0.0);
        return line.child(say("Kept as").nowrap().mr(4.0)).child(role).child(rest);
    }
    let depth = prompt.depth;
    let place = word("prompt place", "Position", PLACES[usize::from(depth.is_some())].into(), app, move |_| {
        Choices::new(PLACES, Some(usize::from(depth.is_some())), move |app, n, _| {
            if n == usize::from(depth.is_some()) {
                return;
            }
            app.change_prompt("depth", if n == 0 { Value::Null } else { DEPTH.into() });
        })
    });
    let line = line.child(say("Sent as a").nowrap().mr(4.0)).child(role).child(say("message,").nowrap().mx(4.0));
    let Some(depth) = depth else { return line.child(ends("where", place, ".")) };
    let deep = word("prompt depth", "Depth", words(depth), app, move |_| {
        // Somebody may have gone deeper than anybody is offered to.
        let depths = 0..=depth.max(20);
        Choices::new(depths.map(words), usize::try_from(depth).ok(), |app, n, _| app.change_prompt("depth", n))
    });
    let order = text_input(&editor.order, TextStyle { line_height: 22.0, ..body(13.5, 600.0) })
        .key(ORDER)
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
        .label_static("Order at the same depth")
        .help("At the same depth, the highest goes last")
        .on_edit_opt(|app: &mut App| app.preset.editor.as_mut().map(|editor| &mut editor.order))
        .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let step = match &event.key {
                Key::Up => 1.0,
                Key::Down => -1.0,
                Key::Text(typed) if !event.mods.cmd && !event.mods.ctrl => return !super::sent::in_a_number(typed),
                _ => return false,
            };
            app.rank_prompt(Some(step));
            true
        })
        .on_input_change(|app: &mut App, _: &mut Tx| app.rank_prompt(None))
        .on_focus_change(|app: &mut App, on, _: &mut Tx| {
            let Some(editor) = &mut app.preset.editor else { return };
            editor.ordering = on;
            if !on {
                app.tend_preset();
            }
        });
    let order = row().items_center().gap(4.0).child(say("order").nowrap()).child(order);
    line.child(ends("where", place, ",")).child(ends("how deep", deep, ",")).child(ends("in order", order, "."))
}

/// Everything about it, in this place.
pub fn view(app: &App, editor: &Editor, place: El, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let bench = &app.view.bench;
    let Some(prompt) = bench.draft.prompt(&editor.id) else { return place };
    let notes = prompt.is_notes();

    let title = TextStyle { line_height: 38.0, ..display(22.0, 700.0) };
    let name = if prompt.is_built_in() {
        text(prompt.name).font(title).color(theme.text).truncate().grow(1.0).min_w(0.0)
    } else {
        text_input(&editor.name, title)
            .key(NAME)
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .h(40.0)
            .ml(-10.0)
            .px(10.0)
            .py(1.0)
            .radius(10.0)
            .color(theme.text)
            .caret(theme.text, theme.selection)
            .hover_fill(theme.raised)
            .no_focus_ring()
            .focus_fill(theme.raised)
            .label_static("Prompt name")
            .on_edit_opt(|app: &mut App| app.preset.editor.as_mut().map(|editor| &mut editor.name))
            .on_input_change(|app: &mut App, _: &mut Tx| {
                if let Some(name) = app.preset.editor.as_ref().map(|editor| editor.name.text.clone()) {
                    app.change_prompt("name", &*name);
                }
            })
            .on_submit(|_: &mut App, tx: &mut Tx| tx.focus(TEXT, false))
    };
    let close = el()
        .w(34.0)
        .h(34.0)
        .center()
        .radius(17.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Close the prompt")
        .on_press(|app: &mut App, _: &mut Tx| app.close_prompt())
        .child(icon(&icons::CLOSE, icons::SMALL, theme.muted).group_color(theme.text));
    let top = row().w_full().items_center().gap(10.0).child(name).child(close);

    let content = if prompt.is_filled() {
        let from = source(prompt.id);
        let words = format!(
            "A marker: filled in when the request is made, from {from}. Its role and place are yours to change; the \
             text is not."
        );
        let font = TextStyle { line_height: 20.925, ..body(13.5, 400.0) };
        let words = text(words).font(font).color(theme.muted).wrap().shrink().min_w(0.0);
        row().w_full().px(14.0).py(12.0).radius(14.0).fill(theme.raised).child(words)
    } else {
        written(editor, notes, cx.window_height(), theme)
    };
    let whole = place
        .on_escape(|app: &mut App, _: &mut Tx| app.close_prompt())
        .child(top)
        .child(how(app, editor, &prompt))
        .child(content);
    let whole = if notes { whole } else { whole.child(only(app, &prompt, theme)) };
    let own = match prompt.id {
        _ if notes => None,
        "main" => Some("Keep this over the card’s own system prompt"),
        "jailbreak" => Some("Keep this over the card’s own post-history instructions"),
        _ => None,
    };
    let kept = prompt.last_word;
    let own = own.map(|words| {
        let switch = small_switch(kept, theme)
            .label_static(words)
            .on_press(move |app: &mut App, _: &mut Tx| app.change_prompt("final", !kept));
        let words = text(words).font(body(13.0, 400.0)).color(theme.soft).wrap().shrink().min_w(0.0);
        row().w_full().items_center().gap(10.0).child(switch).child(words)
    });
    whole.children(own).child(foot(app, &prompt, theme))
}

/// What it says.
fn written(editor: &Editor, notes: bool, window: f32, theme: &Theme) -> El {
    let field = text_input(&editor.text, WRITTEN)
        .key(TEXT)
        .w_full()
        .min_w(0.0)
        .min_h(TALL * window)
        .px(16.0)
        .py(14.0)
        .wrap_anywhere()
        .radius(14.0)
        .fill(oklcha(0.1, 0.015 * theme.character.chroma, theme.character.hue, 0.6))
        .border(1.0, theme.line)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .color(theme.soft)
        .caret(theme.text, theme.selection)
        .spellcheck(true)
        .label_static(if notes { "Notes" } else { "Text" })
        .on_edit_opt(|app: &mut App| app.preset.editor.as_mut().map(|editor| &mut editor.text))
        .on_input_key(move |app: &mut App, event: &KeyEvent, tx: &mut Tx| {
            let mut done = false;
            if !notes {
                app.write_prompt(|editor| done = editor.offers.key(&mut editor.text, false, event, tx));
            }
            done
        })
        .on_input_change(|app: &mut App, _: &mut Tx| {
            let Some(editor) = &mut app.preset.editor else { return };
            editor.offers.typed();
            let text = editor.text.text.clone();
            app.change_prompt("content", &*text);
        })
        .on_input_selection(|app: &mut App, _: &mut Tx| {
            if let Some(editor) = &mut app.preset.editor {
                editor.offers.moved();
            }
        })
        .on_focus_change(|app: &mut App, on, _: &mut Tx| {
            if let Some(editor) = &mut app.preset.editor {
                editor.writing = on;
            }
        });
    let about =
        if notes { "Plain text or Markdown for people reading the preset." } else { "Type {{ for the macro list." };
    let about = text(about).font(body(11.0, 400.0)).color(theme.faint).wrap();
    col().w_full().gap(4.0).child(field).child(about)
}

/// The macros on offer where somebody writes, over everything.
pub fn over(app: &App, cx: &Cx<App>) -> Option<El> {
    let editor = app.preset.editor.as_ref().filter(|editor| editor.writing)?;
    let notes = app.view.bench.draft.prompt(&editor.id).is_none_or(|prompt| prompt.is_notes());
    let offer = editor.offers.open(&editor.text, false).filter(|_| !notes)?;
    let width = cx.layout_size(TEXT)?[0];
    Some(editor.offers.view(&offer, TEXT, [width, cx.window_height()], &app.look.theme, |app, n, _| {
        app.write_prompt(|editor| editor.offers.press(&mut editor.text, false, n));
    }))
}

/// The kinds of replies it is for.
fn only(app: &App, prompt: &Prompt<'_>, theme: &Theme) -> El {
    let picked = app.view.bench.draft.only(prompt.id);
    let chips = KINDS.map(|(kind, name)| {
        let on = picked.contains(&kind);
        let ink = if on { theme.text } else { theme.muted };
        let chip = row()
            .h(24.0)
            .items_center()
            .px(10.0)
            .radius(12.0)
            .fill(if on { theme.accent_soft } else { Color::TRANSPARENT })
            .border(1.0, if on { theme.accent_line } else { theme.line })
            .hover_group()
            .cursor(Cursor::Pointer)
            .label(format!("Only on {name}"))
            .checked(on)
            .on_press(move |app: &mut App, _: &mut Tx| app.turn_kind(kind))
            .child(text(name).font(body(12.0, 400.0)).color(ink).group_color(theme.text).nowrap());
        if kind == "quiet" {
            chip.help("Kept for SillyTavern; this kind of reply is not in the app yet.")
        } else {
            chip
        }
    });
    let every = "Nothing picked: sent on every reply.";
    let every = picked.is_empty().then(|| text(every).font(body(11.5, 400.0)).color(theme.faint).nowrap());
    row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(6.0)
        .child(text("Only on").font(body(12.5, 400.0)).color(theme.faint).nowrap())
        .children(chips)
        .children(every)
}

/// How long it is, whether it was changed, and the way to be rid of it.
fn foot(app: &App, prompt: &Prompt<'_>, theme: &Theme) -> El {
    let bench = &app.view.bench;
    let tokens = bench.weight.as_ref().and_then(|weight| weight.prompts.get(prompt.id)).copied();
    let tokens = tokens.filter(|_| !prompt.is_notes()).unwrap_or(0);
    let tokens = row()
        .items_baseline()
        .gap(6.0)
        .child(text(grouped(tokens as u64)).font(mono(10.5)).color(theme.soft))
        .child(text("tokens").font(mono(10.5)).color(theme.faint));
    let id = prompt.id.to_owned();
    let changed = bench.changes.has(prompt.id).then(|| {
        row()
            .key("put back")
            .items_center()
            .gap(6.0)
            .px(8.0)
            .py(2.0)
            .radius(10.0)
            .hover_fill(theme.accent_soft)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .cursor(Cursor::Pointer)
            .label_static("Changed · put back")
            .on_press(move |app: &mut App, _: &mut Tx| app.tune(Tune::Back(Part::Prompt(id.clone()))))
            .child(el().w(6.0).h(6.0).radius(3.0).fill(theme.accent))
            .child(text("Changed · put back").font(mono(10.5)).color(theme.accent).nowrap())
    });
    let id = prompt.id.to_owned();
    let delete = (!prompt.is_built_in()).then(|| {
        let sure = app.preset.armed == Some(Armed::Prompt);
        let delete = if sure {
            let ink = theme.danger;
            ghost(&icons::TRASH, "Click again to delete", ink, theme).border(1.0, theme.danger_line)
        } else {
            ghost(&icons::TRASH, "Delete", theme.muted, theme)
        };
        disarms(delete).key("delete the prompt").on_press(move |app: &mut App, _: &mut Tx| {
            if app.sure_of(Armed::Prompt) {
                app.close_prompt();
                app.tune(Tune::Drop(id.clone()));
            }
        })
    });
    let foot = row().w_full().h(30.0).items_center().gap(12.0).child(tokens).children(changed);
    foot.child(el().grow(1.0)).children(delete)
}
