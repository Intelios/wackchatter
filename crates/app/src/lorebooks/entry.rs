//! One entry, opened up: when it comes in, where it goes, and what it says.

use rune::{Cursor, El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, row, text, text_input};
use serde_json::{Value, json};
use wackchatter_engine::{Shelve, Tome};
use wackchatter_story::card::work::when;
use wackchatter_story::js;
use wackchatter_story::lore::{self, Entry, Owner, logic, position};

use super::why::{self, Known, Mark, group};
use super::{Armed, CHANCES, MATCHING, SCAN, book, counts, disarms, number};
use crate::app::App;
use crate::choice::{Choices, deep, word};
use crate::controls::{
    self, FIELD, closes, counted, deletes, field, fold, hint, labelled, refill, select, title_field, toggle,
};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::spelling::spelled;
use crate::theme::{Theme, body, display, mono};

pub const MEMO: &str = "entry memo";
pub(super) const TEXT: &str = "entry text";
pub(super) const SECONDARY: &str = "secondary keys";
pub(super) const GROUP: &str = "entry group";
const ADDING: &str = "add a key";

/// How much of the window its text takes, however short it is.
const TALL: f32 = 0.36;

const PLACES: [(u8, &str); 8] = [
    (position::BEFORE, "before the card"),
    (position::AFTER, "after the card"),
    (position::AT_DEPTH, "into the chat"),
    (position::NOTE_TOP, "above the Author’s Note (as before)"),
    (position::NOTE_BOTTOM, "below the Author’s Note (as after)"),
    (position::EXAMPLES_TOP, "above the examples (as before)"),
    (position::EXAMPLES_BOTTOM, "below the examples (as after)"),
    (position::OUTLET, "to an outlet (as before)"),
];
/// In the order their numbers have.
const ROLES: [&str; 3] = ["system", "user", "assistant"];
const WHENS: [&str; 2] = ["Fires when any key", "Always on"];
const LOGICS: [(u8, &str); 4] = [
    (logic::ANY, "AND ANY — at least one secondary"),
    (logic::ALL, "AND ALL — every secondary"),
    (logic::NONE, "NOT ANY — no secondary"),
    (logic::NOT_ALL, "NOT ALL — at least one missing"),
];

/// What is in its fields. The numbers are with those of the scan.
pub struct Editor {
    pub uid: u64,
    pub(super) memo: TextEdit,
    pub(super) text: TextEdit,
    /// A key that isn't one of its own yet.
    adding: TextEdit,
    pub(super) secondary: TextEdit,
    pub(super) group: TextEdit,
}

impl Editor {
    pub fn new(entry: &Entry) -> Self {
        Self {
            uid: entry.uid(),
            memo: TextEdit::new(entry.text("comment")),
            text: TextEdit::new(entry.text("content")),
            adding: TextEdit::default(),
            secondary: TextEdit::new(lore::join(&entry.texts("keysecondary"))),
            group: TextEdit::new(entry.text("group")),
        }
    }

    /// Has the fields say what the entry does.
    pub fn follow(&mut self, entry: &Entry) {
        for (edit, field) in [(&mut self.memo, "comment"), (&mut self.text, "content"), (&mut self.group, "group")] {
            if *edit.text != *entry.text(field) {
                refill(edit, entry.text(field));
            }
        }
        // A comma that was only just typed has nothing behind it yet.
        let keys = entry.texts("keysecondary");
        if lore::split(&self.secondary.text) != keys {
            refill(&mut self.secondary, lore::join(&keys));
        }
    }
}

impl App {
    /// The entry that is open, as it is now.
    fn open_entry(&self) -> Option<&Entry> {
        let open = self.view.books.open.as_ref()?;
        open.entry(self.lorebooks.editor.as_ref()?.uid).map(|entry| &**entry)
    }

    /// Changes something about the entry that is open.
    pub(super) fn put_entry(&mut self, field: &'static str, value: impl Into<Value>) {
        let entry = self.lorebooks.editor.as_ref().map(|editor| editor.uid);
        let Some((book, entry)) = self.writable().zip(entry) else { return };
        self.shelve(Shelve::Put { book, entry, field, value: value.into() });
    }

    fn add_key(&mut self) {
        let Some(editor) = &mut self.lorebooks.editor else { return };
        let key = js::trim(&editor.adding.text).to_owned();
        refill(&mut editor.adding, "");
        let mut keys = self.open_entry().map(|entry| entry.texts("key")).unwrap_or_default();
        if !key.is_empty() && !keys.contains(&key.as_str()) {
            keys.push(&key);
            let keys = json!(keys);
            self.put_entry("key", keys);
        }
    }

    fn drop_key(&mut self, at: usize) {
        let Some(entry) = self.open_entry() else { return };
        let keys = entry.texts("key").into_iter().enumerate().filter(|(n, _)| *n != at);
        let keys: Vec<&str> = keys.map(|(_, key)| key).collect();
        let keys = json!(keys);
        self.put_entry("key", keys);
    }
}

/// Whether the key that is being typed is a pattern that hasn't ended yet.
fn in_a_pattern(state: &super::Lorebooks) -> bool {
    let typed = state.editor.as_ref().map(|editor| js::trim(&editor.adding.text)).unwrap_or_default();
    typed.strip_prefix('/').is_some_and(|pattern| !pattern.contains('/'))
}

/// A whole number, as the format has them.
fn whole(entry: &Entry, field: &str) -> u64 {
    entry.number(field).max(0.0) as u64
}

fn own_reach(entry: &Entry) -> Option<f64> {
    entry.get("scanDepth").and_then(Value::as_f64)
}

/// So many messages, behind "in the last".
fn messages(count: f64) -> String {
    match count {
        0.0 => "no messages (never scans)".into(),
        1.0 => "message".into(),
        _ => format!("{} messages", js::number_to_string(count)),
    }
}

/// Everything about it, in this place.
pub fn view(app: &App, editor: &Editor, entry: &Entry, place: El, window: f32) -> El {
    let theme = &app.look.theme;
    let card = app.writable().is_none();
    let mark = app.lorebooks.marks.get(&editor.uid);
    let label = entry.label();
    let title = TextStyle { line_height: 38.0, ..display(22.0, 700.0) };
    let name = if card {
        text(label).key(MEMO).font(title).color(theme.text).truncate().grow(1.0).min_w(0.0)
    } else {
        title_field(&editor.memo, title, 40.0, 10.0, theme)
            .key(MEMO)
            .placeholder(label, theme.faint)
            .label_static("Memo")
            .help("For your eyes only: it names the entry in this list.")
            .on_edit_opt(|app: &mut App| app.lorebooks.editor.as_mut().map(|editor| &mut editor.memo))
            .on_input_change(|app: &mut App, _: &mut Tx| {
                if let Some(memo) = app.lorebooks.editor.as_ref().map(|editor| editor.memo.text.clone()) {
                    app.put_entry("comment", &*memo);
                }
            })
            .on_submit(|_: &mut App, tx: &mut Tx| tx.focus(TEXT, false))
    };
    let close = closes("Close the entry", theme).on_press(|app: &mut App, _: &mut Tx| app.turn_entry(None));
    let top = row().w_full().items_center().gap(10.0).child(name).child(close);
    let whole = place
        .on_escape(|app: &mut App, _: &mut Tx| app.turn_entry(None))
        .child(top)
        .child(last_reply(app, mark, entry, theme))
        .child(how(app, entry, card));
    let whole = if entry.flag("constant") { whole } else { whole.child(keys(editor, entry, mark, card, theme)) };
    if card {
        let words = text(entry.text("content")).font(controls::WRITTEN).color(theme.soft).wrap_anywhere();
        let words = words.key(TEXT).selectable(true).w_full();
        let place = col().w_full().px(16.0).py(14.0).radius(14.0).fill(controls::deep(theme));
        return whole.child(place.border(1.0, theme.line).child(words)).child(foot(app, entry, true, theme));
    }
    let content = controls::written(&editor.text, TALL * window, theme)
        .key(TEXT)
        .placeholder("What the model is told when this entry fires.", theme.faint)
        .label_static("Content");
    let typed = |app: &mut App, _: &mut Tx| {
        if let Some(content) = app.lorebooks.editor.as_ref().map(|editor| editor.text.text.clone()) {
            app.put_entry("content", &*content);
        }
    };
    let content = spelled(
        content,
        app,
        TEXT,
        &editor.text,
        |app| app.lorebooks.editor.as_mut().map(|editor| &mut editor.text),
        typed,
    );
    whole.child(content).child(folds(app, editor, entry)).child(foot(app, entry, false, theme))
}

/// What the last reply did with it.
fn last_reply(app: &App, mark: Option<&Mark>, entry: &Entry, theme: &Theme) -> El {
    let chat = app.view.chat.as_ref();
    let drawn = |tome: &Tome| {
        let books = chat.map(|chat| &*chat.books).unwrap_or_default();
        books.iter().any(|book| match tome {
            Tome::Card => book.owner == Owner::Card,
            Tome::Shelf(name) => book.owner != Owner::Card && book.name == *name,
            Tome::Studio => false,
        })
    };
    let known = match &app.view.books.open {
        Some(open) if !drawn(&open.tome) => Known::Elsewhere,
        _ if chat.is_none_or(|chat| chat.lore.is_none()) => Known::Nothing,
        _ => Known::All,
    };
    let (ink, fill) = mark.map_or((theme.muted, theme.raised), |mark| {
        let (_, ink, fill) = book::inks(mark, theme);
        (ink, fill)
    });
    let small = TextStyle { tracking: 0.6, line_height: 15.0, ..mono(10.0) };
    let (what, line) = if app.is_on_card_book() {
        // Nobody replies here.
        ("WHEN", when(entry, app.view.books.scan.reach))
    } else {
        ("LAST REPLY", why::line(mark, entry, app.view.books.scan.reach, known))
    };
    let line = text(line).font(TextStyle { line_height: 19.5, ..body(13.0, 400.0) }).color(ink).wrap();
    col()
        .w_full()
        .gap(2.0)
        .px(12.0)
        .py(10.0)
        .radius(12.0)
        .fill(fill)
        .child(text(what).font(small).color(ink).opacity(0.75))
        .child(line)
}

/// When it comes in and where it goes, in a sentence whose words can be changed.
fn how(app: &App, entry: &Entry, card: bool) -> El {
    let theme = &app.look.theme;
    const LINE: f32 = 27.0;
    let say = |words: &'static str| {
        let font = TextStyle { line_height: LINE, ..body(13.5, 400.0) };
        text(words).font(font).color(theme.soft).nowrap()
    };
    // A word that nobody can change here only stands out.
    let fixed = |chosen: String| {
        let word = text(chosen).font(TextStyle { line_height: 21.0, ..body(13.5, 600.0) }).color(theme.text).nowrap();
        el().px(8.0).py(1.0).radius(8.0).fill(theme.raised).child(word)
    };
    // What stands behind a word stays with it.
    let ends = |key: &'static str, word: El, end: &'static str| {
        row().key(key).items_center().mr(4.0).child(word).child(say(end))
    };
    let line = row().w_full().flex_wrap().items_center();

    let always = entry.flag("constant");
    let when = WHENS[usize::from(always)];
    let when = if card {
        fixed(when.into())
    } else {
        word("when it fires", "When it fires", when.into(), 13.5, app, move |_| {
            Choices::new(WHENS, Some(usize::from(always)), |app, n, _| app.put_entry("constant", n == 1))
        })
    };
    let line = if always {
        line.child(ends("when", when, ","))
    } else {
        let (own, usual) = (own_reach(entry), app.view.books.scan.reach);
        let default = format!("{} (the default)", messages(usual));
        let chosen = own.map_or_else(|| default.clone(), messages);
        let reach = if card {
            fixed(chosen)
        } else {
            word("scan depth", "Scan depth", chosen, 13.5, app, move |_| {
                let most = own.unwrap_or(usual).max(10.0) as usize;
                let all = (0..=most).map(|count| messages(count as f64));
                let at = own.map_or(0, |own| own as usize + 1);
                Choices::new(std::iter::once(default.clone()).chain(all), Some(at), |app, n, _| {
                    app.put_entry("scanDepth", n.checked_sub(1));
                })
            })
        };
        line.child(ends("when", when, "")).child(say("appears in the last").mr(4.0)).child(ends("reach", reach, ","))
    };

    let place = entry.number("position");
    let at = PLACES.iter().position(|(position, _)| f64::from(*position) == place);
    let chosen = at.map_or_else(|| js::number_to_string(place), |at| PLACES[at].1.to_owned());
    let word_for_place = if card {
        fixed(chosen)
    } else {
        word("where it goes", "Where it goes", chosen, 13.5, app, move |_| {
            Choices::new(PLACES.map(|(_, name)| name), at, |app, n, _| app.put_entry("position", PLACES[n].0))
        })
    };
    let line = line.child(say("sent").mr(4.0));
    if place != f64::from(position::AT_DEPTH) {
        return line.child(ends("where", word_for_place, "."));
    }
    let depth = whole(entry, "depth");
    let role = whole(entry, "role").min(ROLES.len() as u64 - 1) as usize;
    let (depth_word, role_word) = if card {
        (fixed(deep(depth)), fixed(ROLES[role].into()))
    } else {
        let depth_word = word("entry depth", "Depth", deep(depth), 13.5, app, move |_| {
            let depths = (0..=depth.max(20)).map(deep);
            Choices::new(depths, usize::try_from(depth).ok(), |app, n, _| app.put_entry("depth", n))
        });
        let role_word = word("entry role", "Role", ROLES[role].into(), 13.5, app, move |_| {
            Choices::new(ROLES, Some(role), |app, n, _| app.put_entry("role", n))
        });
        (depth_word, role_word)
    };
    line.child(ends("where", word_for_place, ","))
        .child(ends("how deep", depth_word, ""))
        .child(say("as a").mr(4.0))
        .child(ends("whose", role_word, " message."))
}

/// What one of its keys is called.
pub(super) fn key_of(at: usize, key: &str) -> String {
    format!("key {at} {key}")
}

/// What sets it off.
fn keys(editor: &Editor, entry: &Entry, mark: Option<&Mark>, card: bool, theme: &Theme) -> El {
    let found = mark.and_then(Mark::key).map(js::trim);
    let font = TextStyle { line_height: 17.0, ..mono(11.5) };
    let chips = entry.texts("key").into_iter().enumerate().map(|(at, key)| {
        let words = text(key).font(font).color(theme.text).truncate().shrink().min_w(0.0);
        let remove = (!card).then(|| {
            el().w(16.0)
                .h(16.0)
                .center()
                .radius(4.0)
                .hover_group()
                .cursor(Cursor::Pointer)
                .label(format!("Remove the key {key}"))
                .on_press(move |app: &mut App, _: &mut Tx| app.drop_key(at))
                .child(icon(&icons::CLOSE, icons::TINY, theme.faint).group_color(theme.text))
        });
        let chip = row()
            .key(key_of(at, key))
            .h(26.0)
            .max_w_frac(1.0)
            .items_center()
            .gap(4.0)
            .pr(if card { 10.0 } else { 6.0 })
            .pl(10.0)
            .radius(8.0);
        let chip = if found == Some(js::trim(key)) {
            chip.fill(theme.lore_soft).border(1.0, theme.lore_line)
        } else {
            chip.fill(theme.raised)
        };
        chip.child(words).children(remove)
    });
    let add = (!card).then(|| {
        text_input(&editor.adding, font)
            .key(ADDING)
            .single_line()
            .w(120.0)
            .h(26.0)
            .px(8.0)
            .py(4.5)
            .radius(8.0)
            .border(1.0, theme.line_strong)
            .border_dash(3.0, 3.0)
            .color(theme.text)
            .caret(theme.text, theme.selection)
            .placeholder("Add a key", theme.faint)
            .focus_ring(1.0, -1.0, theme.accent_line)
            .focus_ring_always()
            .label_static("Add a key")
            .help("Enter adds it. A /pattern/flags key is a regex.")
            .on_edit_opt(|app: &mut App| app.lorebooks.editor.as_mut().map(|editor| &mut editor.adding))
            .on_submit(|app: &mut App, _: &mut Tx| app.add_key())
            .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
                let comma = matches!(&event.key, Key::Text(typed) if typed == ",");
                let adds = comma && !in_a_pattern(&app.lorebooks);
                if adds {
                    app.add_key();
                }
                adds
            })
            .on_focus_change(|app: &mut App, on, _: &mut Tx| {
                if !on {
                    app.add_key();
                }
            })
    });
    row().key("keys").w_full().flex_wrap().items_center().gap(5.0).children(chips).children(add)
}

/// Whatever else there is to say about when it comes in.
fn folds(app: &App, editor: &Editor, entry: &Entry) -> El {
    let theme = &app.look.theme;
    let switch = |field: &'static str, name, about| {
        let on = entry.flag(field);
        toggle(name, about, on, theme, move |app| app.put_entry(field, !on))
    };
    let folded = |name: &'static str, about: String, inside: &dyn Fn() -> El| {
        let inside = app.lorebooks.unfolded.contains(name).then(inside);
        fold(name, about, None, inside, theme, move |app| app.turn_lore_fold(name))
    };
    let selective = entry.flag("selective");
    let secondary = selective && !entry.texts("keysecondary").is_empty();
    let matching = folded(MATCHING, if secondary { "Secondary keys" } else { "Book defaults" }.into(), &|| {
        let inside = col();
        let inside = if entry.flag("constant") {
            inside
        } else {
            let more = selective.then(|| secondary_keys(app, editor, entry));
            inside.child(switch("selective", "Also needs secondary keys", "")).children(more)
        };
        let usual = &app.view.books.scan;
        let reach = js::number_to_string(usual.reach);
        let about = format!("Messages to search. Global default is {reach}. 0 means this entry never scans.");
        let inherit = own_reach(entry).is_some().then(|| {
            let inherit = controls::ghost("Inherit the global scan depth", theme);
            row().child(inherit.on_press(|app: &mut App, _: &mut Tx| app.put_entry("scanDepth", Value::Null)))
        });
        inside
            .child(number(app, "scanDepth", SCAN[0].1, about))
            .children(inherit)
            .child(either(app, entry, "caseSensitive", "Case sensitive", usual.case, None))
            .child(either(
                app,
                entry,
                "matchWholeWords",
                "Match whole words",
                usual.words,
                Some("Multi-word keys ignore this and match as substrings, matching SillyTavern."),
            ))
    });

    let (chance, group) = (entry.number("probability"), group(entry));
    let rolled = entry.flag("useProbability");
    let about = [
        (rolled && chance < 100.0).then(|| format!("{}%", js::number_to_string(chance))),
        (!group.is_empty()).then(|| format!("Group: {group}")),
    ];
    let about = about.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let about = if about.is_empty() { "Always".into() } else { about };
    let chances = folded(CHANCES, about, &|| {
        let once = "Rolled once per turn, seeded: a regenerate sees the same result.";
        let chance = rolled.then(|| number(app, "probability", "Probability (%)", once.into()));
        let groups = field(&editor.group, GROUP, FIELD, "weather", theme)
            .single_line()
            .label_static("Inclusion group")
            .on_edit_opt(|app: &mut App| app.lorebooks.editor.as_mut().map(|editor| &mut editor.group))
            .on_input_change(|app: &mut App, _: &mut Tx| {
                if let Some(group) = app.lorebooks.editor.as_ref().map(|editor| editor.group.text.clone()) {
                    app.put_entry("group", &*group);
                }
            });
        let about = "Only one entry from a group fires per turn. Comma-separate for several groups.";
        let inside = col().child(switch("useProbability", "Use probability", "")).children(chance).child(labelled(
            "Inclusion group",
            groups,
            Some(about),
            theme,
        ));
        if entry.text("group").is_empty() {
            return inside;
        }
        let wins = "Beats weight. Highest order wins among several.";
        inside.child(number(app, "groupWeight", "Group weight", "The heavier, the likelier.".into())).child(switch(
            "groupOverride",
            "Always win",
            wins,
        ))
    });

    let ignores = entry.flag("ignoreBudget");
    let about = if ignores { "Ignores the budget" } else { "Default" };
    let recursion = folded("Recursion and budget", about.into(), &|| {
        // A number here is the round it waits for, and any of them means that it waits.
        let waits = entry.get("delayUntilRecursion").is_some_and(js::truthy);
        let vectors = "This entry is marked for vector search, which this app does not do, so it will never fire. It \
                       is preserved exactly as it was for SillyTavern.";
        col()
            .child(switch("excludeRecursion", "Cannot be triggered by other entries", ""))
            .child(switch("preventRecursion", "Cannot trigger other entries", ""))
            .child(toggle("Only after recursion has started", "", waits, theme, move |app| {
                app.put_entry("delayUntilRecursion", !waits);
            }))
            .child(switch(
                "ignoreBudget",
                "Ignore the token budget",
                "Always included, even once the lore budget is spent.",
            ))
            .children(entry.flag("vectorized").then(|| hint(vectors, theme)))
    });
    col().w_full().child(matching).child(chances).child(recursion)
}

fn secondary_keys(app: &App, editor: &Editor, entry: &Entry) -> El {
    let theme = &app.look.theme;
    let keys = field(&editor.secondary, SECONDARY, FIELD, "castle, dragon, /wyrm(s)?/i", theme)
        .single_line()
        .label_static("Secondary keys")
        .on_edit_opt(|app: &mut App| app.lorebooks.editor.as_mut().map(|editor| &mut editor.secondary))
        .on_input_change(|app: &mut App, _: &mut Tx| {
            if let Some(keys) = app.lorebooks.editor.as_ref().map(|editor| lore::split(&editor.secondary.text)) {
                app.put_entry("keysecondary", keys);
            }
        });
    let logic = entry.number("selectiveLogic");
    let at = LOGICS.iter().position(|(number, _)| f64::from(*number) == logic);
    let chosen = at.map_or("", |at| LOGICS[at].1);
    let logic = select("secondary logic", "Secondary logic", chosen, app, move |_| {
        Choices::new(LOGICS.map(|(_, name)| name), at, |app, n, _| app.put_entry("selectiveLogic", LOGICS[n].0))
    });
    col().key("secondary").w_full().gap(10.0).child(labelled("Secondary keys", keys, None, theme)).child(labelled(
        "Secondary logic",
        logic,
        None,
        theme,
    ))
}

/// Something that is on, off, or as it is for every entry.
fn either(
    app: &App,
    entry: &Entry,
    field: &'static str,
    name: &'static str,
    usual: bool,
    about: Option<&'static str>,
) -> El {
    let inherit = format!("Inherit ({})", if usual { "on" } else { "off" });
    let names = [inherit, "On".into(), "Off".into()];
    let at = match entry.get(field).and_then(Value::as_bool) {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    };
    let chosen = names[at].clone();
    let select = select(field, name, &chosen, app, move |_| {
        Choices::new(names.clone(), Some(at), move |app, n, _| {
            app.put_entry(field, [Value::Null, true.into(), false.into()][n].clone());
        })
    });
    labelled(name, select, about, &app.look.theme)
}

/// How long it is, what it weighs, and the way to be rid of it.
fn foot(app: &App, entry: &Entry, card: bool, theme: &Theme) -> El {
    let tokens = app.view.books.open.as_ref().map_or(0, |open| open.tokens);
    let say = |words: String| text(words).font(mono(10.5)).color(theme.faint).nowrap();
    let empty = TextEdit::default();
    let order = if card {
        say(js::number_to_string(entry.number("order")))
    } else {
        let order = app.lorebooks.numbers.get("order").unwrap_or(&empty);
        let order =
            counted(order, theme).key("order").label_static("Insertion order").help("Higher sits closer to the chat");
        counts(order, "order")
    };
    let foot = row()
        .w_full()
        .min_h(30.0)
        .items_center()
        .gap(6.0)
        .child(say(grouped(tokens as u64)).color(theme.soft))
        .child(say("tokens · order".into()))
        .child(order)
        .child(el().grow(1.0));
    let uid = entry.uid();
    let delete = (!card).then(|| {
        let delete = deletes("Delete", app.lorebooks.armed == Some(Armed::Entry), theme);
        disarms(delete).key("delete the entry").on_press(move |app: &mut App, _: &mut Tx| {
            if let Some(book) = app.writable()
                && app.sure_to(Armed::Entry)
            {
                app.shelve(Shelve::Drop { book, entry: uid });
            }
        })
    });
    foot.children(delete)
}
