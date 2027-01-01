//! What happens to text on its way in and out: misspelled words, regex scripts, and tags nobody has to see.

use rune::{Cursor, El, FileDialogOptions, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, row, text, text_input};
use serde_json::json;
use wackchatter_engine::{Amend, Command, Spell};
use wackchatter_story::js;
use wackchatter_story::random::Random;
use wackchatter_story::regex::{Script, Substitute, placement};

use super::{Place, group, hint, lede};
use crate::app::App;
use crate::choice::Choices;
use crate::controls::{
    self, FIELD, QUICK, chevron, deletes, field, in_a_number, labelled, lines, quiet, refill, select, small_switch,
    toggle,
};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::island::Notice;
use crate::theme::{LEADING, Theme, body, mono};

const ADDING: &str = "add a hidden tag";

/// What somebody is doing in this chapter.
#[derive(Default)]
pub struct Text {
    /// The last thing the engine was told to do with the scripts ([`App::heard`]).
    sent: u64,
    /// The script that is open. Its fields come once the engine has it.
    open: Option<String>,
    editor: Option<Editor>,
    /// Another press deletes it.
    sure: bool,
    /// A tag that isn't hidden yet.
    tag: TextEdit,
    /// Another press forgets what the speller learned.
    forgets: bool,
}

/// What is in the fields of a script.
struct Editor {
    id: String,
    name: TextEdit,
    find: TextEdit,
    replace: TextEdit,
    trims: TextEdit,
    depths: [TextEdit; 2],
    /// What it is tried on.
    sample: TextEdit,
}

/// What a script works on, as the two switches of the format have it, and what that is called in a
/// list and in the row of the script.
const TARGETS: [(bool, bool, &str, &str); 4] = [
    (true, false, "Display only — hidden from you, still sent to the AI", "Display"),
    (false, true, "Prompt only — you still see it, the AI does not", "Prompt"),
    (true, true, "Both — display and prompt", "Both"),
    // For a script from SillyTavern that does this. It would become something else otherwise.
    (false, false, "Rewrite stored text (not supported)", "Inactive"),
];
const PLACES: [(i64, &str); 3] =
    [(placement::USER, "Your messages"), (placement::CHARACTER, "Replies"), (placement::REASONING, "Reasoning")];
const MACROS: [(Substitute, &str); 3] =
    [(Substitute::None, "Leave literal"), (Substitute::Raw, "Expand"), (Substitute::Escaped, "Expand and escape")];
const DEPTHS: [(&str, &str, i64); 2] = [("from depth", "From depth", -1), ("to depth", "To depth", 0)];

fn target(script: &Script) -> usize {
    TARGETS.iter().position(|one| (one.0, one.1) == (script.markdown_only, script.prompt_only)).unwrap_or(3)
}

/// What goes in the field of a depth that may not be set.
fn depth(number: Option<i64>) -> String {
    number.map(|number| number.to_string()).unwrap_or_default()
}

fn trims(typed: &str) -> Vec<String> {
    typed.split('\n').filter(|line| !line.is_empty()).map(str::to_owned).collect()
}

fn called(script: &Script) -> &str {
    if script.script_name.is_empty() { "Untitled script" } else { &script.script_name }
}

impl Editor {
    fn new(script: &Script) -> Self {
        let mut name = TextEdit::new(&*script.script_name);
        // A new one is called something else in a moment.
        name.set_selection(0, script.script_name.len());
        Self {
            id: script.id.clone(),
            name,
            find: TextEdit::new(&*script.find_regex),
            replace: TextEdit::new(&*script.replace_string),
            trims: TextEdit::new(script.trim_strings.join("\n")),
            depths: [script.min_depth, script.max_depth].map(|number| TextEdit::new(depth(number))),
            sample: TextEdit::default(),
        }
    }

    /// Has the fields say what the script does.
    fn follow(&mut self, script: &Script) {
        let fields = [
            (&mut self.name, &script.script_name),
            (&mut self.find, &script.find_regex),
            (&mut self.replace, &script.replace_string),
        ];
        for (edit, words) in fields {
            if edit.text != *words {
                refill(edit, &**words);
            }
        }
        // An empty line is one that nothing was typed in yet.
        if trims(&self.trims.text) != script.trim_strings {
            refill(&mut self.trims, script.trim_strings.join("\n"));
        }
        for (edit, number) in self.depths.iter_mut().zip([script.min_depth, script.max_depth]) {
            if edit.text.parse().ok() != number {
                refill(edit, depth(number));
            }
        }
    }
}

fn files(title: &str) -> FileDialogOptions {
    let filters = vec![("Regex scripts".into(), vec!["json".into()])];
    FileDialogOptions { title: title.into(), filters, ..FileDialogOptions::default() }
}

impl App {
    fn amend(&mut self, what: Amend) {
        self.settings.text.sent = self.order(Command::Script(what));
    }

    fn script(&self, id: &str) -> Option<&Script> {
        self.view.rules.scripts.iter().find(|script| script.id == id)
    }

    /// Takes in what became of the scripts.
    pub fn tend_scripts(&mut self) {
        if !self.heard(self.settings.text.sent) {
            return;
        }
        let rules = &self.view.rules;
        let state = &mut self.settings.text;
        let Some(open) = &state.open else { return };
        match (rules.scripts.iter().find(|script| script.id == *open), &mut state.editor) {
            (Some(script), Some(editor)) if editor.id == *open => editor.follow(script),
            (Some(script), _) => state.editor = Some(Editor::new(script)),
            (None, _) => (state.open, state.editor) = (None, None),
        }
    }

    pub fn turn_script(&mut self, id: &str) {
        let open = self.settings.text.open.as_deref() == Some(id);
        self.settings.text.open = (!open).then(|| id.to_owned());
        (self.settings.text.editor, self.settings.text.sure) = (None, false);
        self.tend_scripts();
        self.amend(Amend::Try(None));
    }

    /// Changes the script with this id.
    fn change_script(&mut self, id: &str, change: impl FnOnce(&mut Script)) {
        let Some(mut script) = self.script(id).cloned() else { return };
        // What was typed a moment ago may not be in it yet.
        if let Some(editor) = self.settings.text.editor.as_ref().filter(|editor| editor.id == id) {
            script.script_name.clone_from(&editor.name.text);
            script.find_regex.clone_from(&editor.find.text);
            script.replace_string.clone_from(&editor.replace.text);
            script.trim_strings = trims(&editor.trims.text);
            for (n, number) in [&mut script.min_depth, &mut script.max_depth].into_iter().enumerate() {
                let typed: &str = &editor.depths[n].text;
                match typed.parse::<i64>() {
                    Ok(typed) => *number = Some(typed.clamp(DEPTHS[n].2, 9999)),
                    // On its way to a number.
                    Err(_) if !typed.is_empty() => {}
                    Err(_) => *number = None,
                }
            }
        }
        change(&mut script);
        self.amend(Amend::Put(Box::new(script)));
    }

    /// Somebody typed in one of the fields of the script that is open.
    fn typed_script(&mut self) {
        if let Some(open) = self.settings.text.open.clone() {
            self.change_script(&open, |_| ());
        }
    }

    fn try_script(&mut self) {
        let Some(editor) = &self.settings.text.editor else { return };
        let what = (editor.id.clone(), editor.sample.text.clone());
        self.amend(Amend::Try(Some(what)));
    }

    /// Puts a text in the field to try the script on.
    #[cfg(any(debug_assertions, test))]
    pub fn sample_script(&mut self, text: &str) {
        if let Some(editor) = &mut self.settings.text.editor {
            editor.sample = TextEdit::new(text);
        }
    }

    fn new_script(&mut self, tx: &mut Tx) {
        let id = Random::new().uuid();
        self.amend(Amend::New(id.clone()));
        let text = &mut self.settings.text;
        (text.open, text.editor, text.sure) = (Some(id), None, false);
        tx.focus_when_shown("script name", false);
    }

    fn import_scripts(&mut self, tx: &mut Tx) {
        tx.open_file(files("Import regex scripts"), |app: &mut App, picked, tx| match picked {
            Ok(Some(path)) => app.amend(Amend::Import(path)),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn export_scripts(&mut self, script: Option<String>, tx: &mut Tx) {
        let name = script.as_deref().and_then(|id| self.script(id)).map(Script::file_name);
        let name = name.unwrap_or_else(|| "wackchatter-regex-scripts.json".into());
        let options = FileDialogOptions { file_name: Some(name), ..files("Export regex scripts") };
        tx.save_file(options, move |app: &mut App, picked, tx| match picked {
            Ok(Some(to)) => app.amend(Amend::Export { script: script.clone(), to }),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn hide_tags(&mut self, change: impl FnOnce(&mut Vec<String>)) {
        let mut tags = self.view.desk.hidden_tags.to_vec();
        change(&mut tags);
        self.set_to("hiddenTags", json!(tags));
    }

    fn hide_tag(&mut self) {
        let tag = js::trim(&self.settings.text.tag.text).to_owned();
        refill(&mut self.settings.text.tag, "");
        if !tag.is_empty() && !self.view.desk.hidden_tags.contains(&tag) {
            self.hide_tags(|tags| tags.push(tag));
        }
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let scripts = &app.view.rules.scripts;
    let on = scripts.iter().filter(|script| !script.disabled).count();
    let about = "Rewrite message text on its way to the screen, on its way to the model, or both. SillyTavern’s format: \
                 script files move between the two apps untouched.";
    let regex = group(app, Place::Regex, "Regex scripts", Some(format!("{on} of {} on", scripts.len())));
    let regex = regex.child(col().w_full().gap(12.0).child(hint(about, theme)).child(list(app)).child(doing(app)));

    let hidden = group(app, Place::HiddenTags, "Hidden tags", Some("kept off character cards".into()));
    let about = "These tags don’t show on character cards. The cards themselves stay visible.";
    let hidden = hidden.child(tags(app)).child(hint(about, theme));
    col()
        .w_full()
        .gap(20.0)
        .child(lede("What happens to text on its way in and out.", theme))
        .child(spelling(app))
        .child(regex)
        .child(hidden)
}

/// Whether words are marked where somebody writes, and what the speller has from them.
fn spelling(app: &App) -> El {
    let theme = &app.look.theme;
    let on = app.view.desk.spells;
    let about = "Red is misspelled. Amber is a real word in the wrong place, like “there” for “their”. Click an \
                 underlined word for suggestions.";
    let marks = toggle("Mark misspelled words", about, on, theme, move |app| app.set_to("spellcheck", !on));
    let group = group(app, Place::Spelling, "Spelling", None).child(marks);
    let Some(known) = app.view.vocabulary.as_ref().filter(|_| on) else { return group };

    let words = known.words.iter().map(|word| {
        let (one, label) = (word.to_string(), format!("Take {word} out"));
        chip("word", word, label, theme, move |app| app.send(Command::Spelling(Spell::Remove(one.clone()))))
    });
    let words = (!known.words.is_empty()).then(|| {
        let words = row().w_full().flex_wrap().items_center().gap(5.0).children(words);
        labelled("Your words", words, None, theme)
    });
    let about = "Words you add to the dictionary appear here. Names and words from your library are known already.";
    let about = words.is_none().then(|| hint(about, theme));

    let learned = (known.learned + known.made_up > 0).then(|| {
        let armed = app.settings.text.forgets;
        let button = if armed {
            quiet(&icons::TRASH, "Click again to forget", theme.danger, theme).border(1.0, theme.danger_line)
        } else {
            quiet(&icons::TRASH, "Forget it", theme.muted, theme).help("Your words stay")
        };
        let button = controls::disarms(button.key("forget"), |app| app.settings.text.forgets = false);
        let button = button.on_press(|app: &mut App, _: &mut Tx| {
            if std::mem::replace(&mut app.settings.text.forgets, true) {
                app.settings.text.forgets = false;
                app.send(Command::Spelling(Spell::Forget));
            }
        });
        let told = learned_from(known.learned, known.made_up);
        row().w_full().items_center().justify_between().gap(12.0).child(hint(told, theme)).child(button)
    });
    group.children(words).children(about).children(learned)
}

/// Where the speller has it from: what they fixed or left, and slips that their AI made up for them.
fn learned_from(times: usize, made_up: usize) -> String {
    let count = |count: usize| grouped(count as u64);
    let you = match times {
        0 => String::new(),
        1 => "you once".into(),
        times => format!("you {} times", count(times)),
    };
    let ai = match made_up {
        0 => String::new(),
        1 => "a slip your AI made up".into(),
        slips => format!("{} slips your AI made up", count(slips)),
    };
    let both = if times > 0 && made_up > 0 { ", and from " } else { "" };
    format!("It learned from {you}{both}{ai}. That never leaves this Mac.")
}

/// What can be done with all of them.
fn doing(app: &App) -> El {
    let theme = &app.look.theme;
    let add =
        quiet(&icons::PLUS, "Add script", theme.muted, theme).on_press(|app: &mut App, tx: &mut Tx| app.new_script(tx));
    let import = quiet(&icons::UPLOAD, "Import", theme.muted, theme)
        .on_press(|app: &mut App, tx: &mut Tx| app.import_scripts(tx));
    let export = (!app.view.rules.scripts.is_empty()).then(|| {
        quiet(&icons::DOWNLOAD, "Export all", theme.muted, theme)
            .on_press(|app: &mut App, tx: &mut Tx| app.export_scripts(None, tx))
    });
    row().w_full().flex_wrap().gap(8.0).child(add).child(import).children(export)
}

fn list(app: &App) -> El {
    let theme = &app.look.theme;
    let scripts = &app.view.rules.scripts;
    if scripts.is_empty() {
        let none = "No scripts yet. A script that hides text from you but still sends it to the AI is “Display only” \
                    with an empty replacement.";
        let none = text(none).font(TextStyle { line_height: 16.5, ..body(11.0, 400.0) }).color(theme.faint).wrap();
        let place = col().w_full().padding(13.0).radius(8.0).border(1.0, theme.line).border_dash(3.0, 3.0);
        return place.child(none.align(rune::Align::Center));
    }
    let last = scripts.len() - 1;
    col().w_full().gap(8.0).children(scripts.iter().enumerate().map(|(n, script)| one(app, script, n, last)))
}

/// A script as a row, and all of it once it is open.
fn one(app: &App, script: &Script, n: usize, last: usize) -> El {
    let theme = &app.look.theme;
    let open = app.settings.text.open.as_ref() == Some(&script.id);
    let (name, on) = (called(script), !script.disabled);
    let id = || script.id.clone();
    let ink = if on { theme.text } else { theme.faint };

    let turned = id();
    let switch = small_switch(on, theme)
        .label(format!("{name} enabled"))
        .help(if on { "Enabled" } else { "Disabled" })
        .on_press(move |app: &mut App, _: &mut Tx| app.change_script(&turned, |script| script.disabled = on));
    let opened = id();
    let title = TextStyle { line_height: 13.0 * LEADING, ..body(13.0, 400.0) };
    let title = row()
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .py(3.0)
        .cursor(Cursor::Pointer)
        .label(name)
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| app.turn_script(&opened))
        .child(chevron(open, theme.faint))
        .child(text(name).font(title).color(ink).truncate().shrink().min_w(0.0));
    let broken = app.view.rules.broken.contains(&script.id).then(|| {
        el().key("broken").w(7.0).h(7.0).mr(4.0).radius(3.5).fill(theme.danger).help("This pattern does not compile")
    });
    let aim = text(TARGETS[target(script)].3).font(body(11.0, 400.0));
    let aim = aim.color(if on { theme.muted } else { theme.faint }).nowrap();
    let aim = el().key("aim").px(8.0).py(2.0).radius(4.0).fill(theme.raised).child(aim);
    let step = |up: bool| {
        let (way, there, id) = if up { ("up", n > 0, id()) } else { ("down", n < last, id()) };
        let sign = icon(&icons::SEND, icons::TINY, theme.muted).group_color(theme.text);
        let sign = if up { sign } else { sign.rotate(std::f32::consts::PI) };
        let button = el().key(way).w(26.0).h(26.0).center().radius(8.0).label(format!("Move {name} {way}"));
        if !there {
            return button.disabled(true).opacity(0.35).cursor(Cursor::Default).child(sign);
        }
        let to = if up { n - 1 } else { n + 1 };
        button
            .help(if up { "Move up" } else { "Move down" })
            .hover_group()
            .hover_fill(theme.hover)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .on_press(move |app: &mut App, _: &mut Tx| app.amend(Amend::Move { script: id.clone(), to }))
            .child(sign)
    };
    let head = row()
        .w_full()
        .items_center()
        .gap(6.0)
        .padding(8.0)
        .child(switch)
        .child(title)
        .children(broken)
        .child(aim)
        .child(row().key("order").child(step(true)).child(step(false)));
    let editor = app.settings.text.editor.as_ref().filter(|editor| open && editor.id == script.id);
    let inside = editor.map(|editor| form(app, script, editor));
    let line = if open { theme.accent_line } else { theme.line };
    col()
        .key(format!("script {}", script.id))
        .w_full()
        .radius(12.0)
        .fill(theme.under(0.08))
        .border(1.0, line)
        .child(head)
        .children(inside)
}

/// A field that is written into the script with every letter.
fn typed(field: El, which: fn(&mut Editor) -> &mut TextEdit) -> El {
    field
        .on_edit_opt(move |app: &mut App| app.settings.text.editor.as_mut().map(which))
        .on_input_change(|app: &mut App, _: &mut Tx| app.typed_script())
}

fn form(app: &App, script: &Script, editor: &Editor) -> El {
    let theme = &app.look.theme;
    let code = TextStyle { line_height: 19.5, ..mono(12.5) };
    let name = field(&editor.name, "script name", FIELD, "What this script does", theme).single_line();
    let name = typed(name.label_static("Name"), |editor| &mut editor.name);
    let find = field(&editor.find, "script pattern", code, "/pattern/flags", theme);
    let find = typed(find.label_static("Find"), |editor| &mut editor.find);
    let replace = field(&editor.replace, "script replacement", FIELD, "Leave empty to delete the match", theme);
    let replace = lines(replace, FIELD, 2.0).label_static("Replace with");
    let replace = typed(replace, |editor| &mut editor.replace);

    let (id, aim) = (script.id.clone(), target(script));
    let affects = select("script target", "Affects", TARGETS[aim].2, app, move |_| {
        let id = id.clone();
        Choices::new(TARGETS.map(|one| one.2), Some(aim), move |app, n, _| {
            app.change_script(&id, |script| (script.markdown_only, script.prompt_only) = (TARGETS[n].0, TARGETS[n].1));
        })
    });
    let stored = "SillyTavern would rewrite the stored chat text here. WackChatter never edits your transcript, so this \
                  script will not run. Pick one of the others.";
    let stored = (aim == 3).then_some(stored);

    let places = PLACES.map(|(place, name)| {
        let (on, id) = (script.placement.contains(&place), script.id.clone());
        toggle(name, "", on, theme, move |app| {
            app.change_script(&id, |script| {
                // Whatever else stands there is for SillyTavern, and stays.
                script.placement.retain(|one| *one != place);
                if !on {
                    script.placement.push(place);
                }
            });
        })
    });
    let never = !PLACES.iter().any(|(place, _)| script.placement.contains(place));
    let never = never.then(|| hint("Nothing selected, so this script never runs.", theme));
    let places = col().w_full().children(places).children(never);

    let depths = [0, 1].map(|n| {
        let (key, label, _) = DEPTHS[n];
        let edit = field(&editor.depths[n], key, FIELD, "Unlimited", theme).single_line().label_static(label);
        let edit = edit.on_input_key(|_: &mut App, event: &KeyEvent, _: &mut Tx| match &event.key {
            Key::Text(typed) if !event.mods.cmd && !event.mods.ctrl => !in_a_number(typed),
            _ => false,
        });
        let edit = match n {
            0 => typed(edit, |editor| &mut editor.depths[0]),
            _ => typed(edit, |editor| &mut editor.depths[1]),
        };
        // Whatever isn't a number was on its way to one, and never got there.
        let edit = edit.on_focus_change(|app: &mut App, on, _: &mut Tx| {
            if !on {
                app.tend_scripts();
            }
        });
        labelled(label, edit, None, theme).grow(1.0).flex_basis(0.0)
    });
    let depths = col()
        .w_full()
        .gap(8.0)
        .child(row().w_full().gap(8.0).children(depths))
        .child(hint("0 is the newest message. Both ends are included.", theme));

    let trims = field(&editor.trims, "script trims", FIELD, "One per line", theme);
    let trims = lines(trims, FIELD, 2.0).label_static("Trim from matches");
    let trims = typed(trims, |editor| &mut editor.trims);

    let (id, how) = (script.id.clone(), MACROS.iter().position(|(how, _)| *how == script.substitute_regex));
    let macros = select("script macros", "Macros in the find pattern", MACROS[how.unwrap_or(0)].1, app, move |_| {
        let id = id.clone();
        Choices::new(MACROS.map(|(_, name)| name), how, move |app, n, _| {
            app.change_script(&id, |script| script.substitute_regex = MACROS[n].0);
        })
    });

    let bare = "A bare pattern gets no flags: write /…/g to replace every match, not just the first.";
    let captures = "$1…$9, $<name>, and {{match}} for the whole match. $& is not supported. Macros expand.";
    let pulled = "Removed from the text a capture group pulled in, not from what you typed above.";
    let raw = "Expand puts a name straight into the pattern, where a . or ( in it becomes live regex syntax. Escape \
               unless you meant that.";
    col()
        .w_full()
        .gap(14.0)
        .pt(12.0)
        .px(10.0)
        .pb(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.line)
        .child(labelled("Name", name, None, theme))
        .child(labelled("Find", find, Some(bare), theme))
        .child(labelled("Replace with", replace, Some(captures), theme))
        .child(labelled("Affects", affects, stored, theme))
        .child(labelled("Applies to", places, None, theme))
        .child(depths)
        .child(labelled("Trim from matches", trims, Some(pulled), theme))
        .child(labelled("Macros in the find pattern", macros, Some(raw), theme))
        .child(tried(app, script, editor))
        .child(foot(app, script))
}

/// What the script does to something somebody pasted here. Macros stay as they are: there is nobody to
/// fill them in for.
fn tried(app: &App, script: &Script, editor: &Editor) -> El {
    let theme = &app.look.theme;
    let sample = "Paste a message to see what this script does to it";
    let edit = field(&editor.sample, "script sample", FIELD, sample, theme);
    let edit = lines(edit, FIELD, 2.0)
        .label_static("Try it")
        .on_edit_opt(|app: &mut App| app.settings.text.editor.as_mut().map(|editor| &mut editor.sample))
        .on_input_change(|app: &mut App, _: &mut Tx| app.try_script());
    let rules = &app.view.rules;
    let came = rules.tried.as_ref().filter(|tried| tried.script == script.id && tried.text == editor.sample.text);
    let said = if script.find_regex.is_empty() {
        hint("Enter a pattern above.", theme)
    } else if rules.broken.contains(&script.id) {
        hint("This pattern does not compile.", theme).color(theme.danger)
    } else if editor.sample.text.is_empty() {
        hint("Nothing to try yet.", theme)
    } else {
        match came.and_then(|tried| tried.came.as_deref()) {
            Some(came) => {
                let font = TextStyle { line_height: 16.5, ..mono(11.0) };
                let words = text(came).font(font).color(theme.text).wrap_anywhere().selectable(true);
                col().w_full().padding(8.0).radius(8.0).fill(controls::deep(theme)).child(words)
            }
            None => hint("No change: the pattern did not match.", theme),
        }
    };
    let whole = col().w_full().gap(8.0).padding(10.0).radius(12.0).fill(theme.raised).border(1.0, theme.line);
    whole.child(labelled("Try it", edit, None, theme)).child(said.role("status"))
}

fn foot(app: &App, script: &Script) -> El {
    let theme = &app.look.theme;
    let id = || script.id.clone();
    let (copied, sent, dropped) = (id(), id(), id());
    let copy = quiet(&icons::COPY, "Duplicate", theme.muted, theme).on_press(move |app: &mut App, _: &mut Tx| {
        app.amend(Amend::Copy { script: copied.clone(), id: Random::new().uuid() });
    });
    let export = quiet(&icons::DOWNLOAD, "Export", theme.muted, theme)
        .on_press(move |app: &mut App, tx: &mut Tx| app.export_scripts(Some(sent.clone()), tx));
    let delete = deletes("Delete", app.settings.text.sure, theme).key("delete the script");
    let delete = controls::disarms(delete, |app| app.settings.text.sure = false);
    let delete = delete.on_press(move |app: &mut App, _: &mut Tx| {
        if std::mem::replace(&mut app.settings.text.sure, true) {
            app.settings.text.sure = false;
            app.amend(Amend::Drop(dropped.clone()));
        }
    });
    row().w_full().flex_wrap().justify_end().gap(8.0).child(copy).child(export).child(delete)
}

/// The tags nobody wants to see, and room for another.
fn tags(app: &App) -> El {
    let theme = &app.look.theme;
    let chips = app.view.desk.hidden_tags.iter().map(|tag| {
        let shown = tag.clone();
        chip("tag", tag, format!("Stop hiding {tag}"), theme, move |app| {
            app.hide_tags(|tags| tags.retain(|one| *one != shown));
        })
    });
    let add = dashed(&app.settings.text.tag, CHIP, 110.0, "Add a tag", theme)
        .key(ADDING)
        .label_static("Add a tag to hide")
        .on_edit(|app: &mut App| &mut app.settings.text.tag)
        .on_submit(|app: &mut App, _: &mut Tx| app.hide_tag())
        .on_focus_change(|app: &mut App, on, _: &mut Tx| {
            if !on {
                app.hide_tag();
            }
        });
    row().w_full().flex_wrap().items_center().gap(5.0).children(chips).child(add)
}

const CHIP: TextStyle = TextStyle { line_height: 18.0, ..body(12.0, 400.0) };

/// One of the words that are listed here, with a way to be rid of it, which is called `label`.
fn chip(kind: &str, word: &str, label: String, theme: &Theme, drop: impl Fn(&mut App) + 'static) -> El {
    let close = el()
        .w(18.0)
        .h(18.0)
        .center()
        .radius(5.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label(label)
        .on_press(move |app: &mut App, _: &mut Tx| drop(app))
        .child(icon(&icons::CLOSE, icons::TINY, theme.faint).group_color(theme.text));
    let words = text(word.to_owned()).font(CHIP).color(theme.soft).truncate().shrink().min_w(0.0);
    let chip = row().key(format!("{kind} {word}")).h(26.0).max_w_frac(1.0).items_center().gap(4.0);
    chip.pr(4.0).pl(10.0).radius(8.0).fill(theme.raised).child(words).child(close)
}

/// A small field at the end of what there is, for one more.
pub fn dashed(edit: &TextEdit, font: TextStyle, across: f32, hint: &'static str, theme: &Theme) -> El {
    text_input(edit, font)
        .single_line()
        .w(across)
        .h(26.0)
        .px(8.0)
        .py((26.0 - font.line_height) / 2.0)
        .radius(8.0)
        .border(1.0, theme.line_strong)
        .border_dash(3.0, 3.0)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .placeholder(hint, theme.faint)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
}

#[cfg(test)]
mod tests {
    use super::learned_from;

    #[test]
    fn it_says_where_it_has_it_from() {
        let says = |times, made_up| learned_from(times, made_up).split('.').next().unwrap().to_owned();
        assert_eq!(says(1, 0), "It learned from you once");
        assert_eq!(says(12, 1), "It learned from you 12 times, and from a slip your AI made up");
        assert_eq!(says(0, 1140), "It learned from 1,140 slips your AI made up");
    }
}
