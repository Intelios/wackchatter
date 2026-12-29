//! A list to choose one thing from. It opens under the button that says what is chosen now, over
//! whatever that button is in.

use std::rc::Rc;

use rune::{
    Align, Anim, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, Side, TextEdit, Tx, col, el, row, text, text_input,
};

use crate::app::App;
use crate::controls::FIELD;
use crate::icons::{self, icon};
use crate::popup::{comes, shadow};
use crate::theme::body;

/// With more than this many, one can be looked for by typing.
const MANY: usize = 10;
/// However long what is in it is.
const WIDEST: f32 = 448.0;

const LIST: &str = "choices";
const SEARCH: &str = "search the choices";

type Pick = Rc<dyn Fn(&mut App, usize, &mut Tx)>;

/// What there is to choose from. It is asked for when the list opens, and stays as it was then.
pub struct Choices {
    names: Vec<String>,
    chosen: Option<usize>,
    least: f32,
    searched: bool,
    pick: Pick,
}

impl Choices {
    pub fn new<N: Into<String>>(
        names: impl IntoIterator<Item = N>,
        chosen: Option<usize>,
        pick: impl Fn(&mut App, usize, &mut Tx) + 'static,
    ) -> Self {
        let names: Vec<String> = names.into_iter().map(Into::into).collect();
        Self { searched: names.len() > MANY, names, chosen, least: 0.0, pick: Rc::new(pick) }
    }

    /// Makes the list this wide, however narrow its button is.
    pub fn at_least(self, least: f32) -> Self {
        Self { least, ..self }
    }

    /// Says that they stand in an order in which one is found without looking for it.
    pub fn in_order(self) -> Self {
        Self { searched: false, ..self }
    }
}

/// The list that is open.
pub struct Choosing {
    button: String,
    label: String,
    choices: Choices,
    search: TextEdit,
}

impl Choosing {
    /// The ones that answer to what was typed.
    fn found(&self) -> Vec<usize> {
        let wanted = self.search.text.trim().to_lowercase();
        let names = self.choices.names.iter().enumerate();
        names.filter(|(_, name)| name.to_lowercase().contains(&wanted)).map(|(n, _)| n).collect()
    }
}

/// What one of them is called on the page.
fn name(n: usize) -> String {
    format!("choice {n}")
}

impl App {
    pub fn is_choosing(&self, button: &str) -> bool {
        self.choosing.as_ref().is_some_and(|open| open.button == button)
    }

    fn choose_from(&mut self, button: &str, label: &str, choices: Choices, tx: &mut Tx) {
        let first = if choices.searched { SEARCH.to_owned() } else { name(choices.chosen.unwrap_or(0)) };
        tx.focus_when_shown(first, true);
        if let Some(chosen) = choices.chosen {
            tx.scroll_center_in_instant(LIST, name(chosen));
        }
        let (button, label) = (button.to_owned(), label.to_owned());
        self.choosing = Some(Choosing { button, label, choices, search: TextEdit::default() });
    }

    fn take_choice(&mut self, n: usize, tx: &mut Tx) {
        if let Some(open) = self.choosing.take() {
            (open.choices.pick)(self, n, tx);
        }
    }

    fn search_choices(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(open) = &self.choosing else { return false };
        let first = open.found().first().copied();
        match (&event.key, first) {
            (Key::Down, Some(first)) => tx.focus(name(first), true),
            (Key::Enter, Some(first)) => self.take_choice(first, tx),
            (Key::Tab, _) => self.choosing = None,
            _ => return false,
        }
        true
    }

    /// The arrows, and typing the beginning of one, are the list's own.
    fn walk_choices(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(open) = &self.choosing else { return false };
        match event.key {
            Key::Tab => self.choosing = None,
            Key::Up if open.choices.searched && open.found().first().is_some_and(|n| tx.focus_within(&name(*n))) => {
                tx.focus(SEARCH, false);
            }
            _ => return false,
        }
        true
    }
}

/// Has a button open a list. `value` is what is chosen now, for those who don't see it.
pub fn opens(
    button: El,
    key: impl Into<String>,
    label: impl Into<String>,
    value: &str,
    app: &App,
    choices: impl Fn(&App) -> Choices + 'static,
) -> El {
    let (key, label) = (key.into(), label.into());
    let open = app.is_choosing(&key);
    let turn = {
        let (key, label) = (key.clone(), label.clone());
        Rc::new(move |app: &mut App, tx: &mut Tx| {
            if app.choosing.take().is_none_or(|open| open.button != key) {
                let choices = choices(app);
                app.choose_from(&key, &label, choices, tx);
            }
        })
    };
    let turned = Rc::clone(&turn);
    button
        .key(key)
        .role("combobox")
        .label(label)
        .a11y_value(value)
        .expanded(open)
        .cursor(Cursor::Pointer)
        .on_key(move |app: &mut App, event: &KeyEvent, tx: &mut Tx| {
            let opens = matches!(event.key, Key::Down | Key::Up);
            if opens {
                turned(app, tx);
            }
            opens
        })
        .on_press(move |app: &mut App, tx: &mut Tx| turn(app, tx))
}

/// A word in a sentence that can be another one, in letters this large.
pub fn word(
    key: &'static str,
    label: &'static str,
    chosen: String,
    size: f32,
    app: &App,
    choices: impl Fn(&App) -> Choices + 'static,
) -> El {
    let theme = &app.look.theme;
    let lit = theme.character.at(0.77, 0.15, 0.26);
    let chevron = icon(&icons::CHEVRON_DOWN, 11.0, theme.text).opacity(0.7);
    let word = row()
        .items_center()
        .gap(3.0)
        .h(1.75 * size)
        .pr(7.0)
        .pl(8.0)
        .radius(8.0)
        .fill(if app.is_choosing(key) { lit } else { theme.accent_soft })
        .hover_fill(lit)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .child(text(chosen.as_str()).font(body(size, 600.0)).color(theme.text).nowrap())
        .child(chevron);
    opens(word, key, label, &chosen, app, move |app| choices(app).in_order().at_least(230.0))
}

/// How far from the end of a chat something goes in, in words.
pub fn deep(depth: u64) -> String {
    match depth {
        0 => "after the last message".into(),
        1 => "1 message from the end".into(),
        _ => format!("{depth} messages from the end"),
    }
}

/// The list that is open, and what lies under it for the press beside it.
pub fn view(app: &App, cx: &Cx<App>) -> Vec<El> {
    let Some(open) = &app.choosing else { return Vec::new() };
    // Its button may be gone by now.
    let Some([width, _]) = cx.layout_size(&open.button) else { return Vec::new() };
    let theme = &app.look.theme;
    let close = |app: &mut App, _: &mut Tx| app.choosing = None;

    let found = open.found();
    let nothing =
        found.is_empty().then(|| text("No matches.").font(body(13.0, 400.0)).color(theme.faint).px(13.0).py(9.0));
    let choices = found.into_iter().map(|n| {
        let chosen = open.choices.chosen == Some(n);
        let words = text(open.choices.names[n].as_str()).font(body(13.0, 400.0)).color(theme.text);
        let choice = row()
            .key(name(n))
            .px(13.0)
            .py(9.0)
            .radius(4.0)
            .role("option")
            .checked(chosen)
            .label(open.choices.names[n].clone())
            .cursor(Cursor::Pointer)
            // Where the keyboard is looks as under the pointer: it is only ever here on purpose.
            .no_focus_ring()
            .focus_fill(theme.hover)
            .on_press(move |app: &mut App, tx: &mut Tx| app.take_choice(n, tx))
            .child(words.truncate().help_when_truncated(open.choices.names[n].clone()).min_w(0.0));
        if chosen {
            choice.fill(theme.accent_soft).border(1.0, theme.accent_line)
        } else {
            choice.hover_fill(theme.hover).hover_motion(Anim::INSTANT, Anim::INSTANT)
        }
    });
    let list = col()
        .key(LIST)
        .role("listbox")
        .label(open.label.clone())
        .focus_group()
        .shrink()
        .min_h(0.0)
        .gap(2.0)
        .padding(5.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .on_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| app.walk_choices(event, tx))
        .children(choices)
        .children(nothing);
    let search = open.choices.searched.then(|| {
        let field = text_input(&open.search, FIELD)
            .key(SEARCH)
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .py(5.0)
            .color(theme.text)
            .placeholder("Search…", theme.faint)
            .caret(theme.text, theme.selection)
            .no_focus_ring()
            .label(format!("Search {}", open.label.to_lowercase()))
            .on_edit_opt(|app: &mut App| app.choosing.as_mut().map(|open| &mut open.search))
            .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| app.search_choices(event, tx));
        row()
            .key("search")
            .items_center()
            .gap(8.0)
            .px(13.0)
            .py(5.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
            .child(icon(&icons::SEARCH, icons::SMALL, theme.faint))
            .child(field)
    });
    let list = col()
        .key("list to choose from")
        .min_w(width.max(open.choices.least))
        .max_w(WIDEST)
        .max_h(f32::min(0.6 * cx.window_height(), 420.0))
        .radius(8.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        .box_shadow(shadow())
        // What is found is there at once: it changes with every letter.
        .instant_changes()
        .children(search)
        .child(list)
        .anchored_fit(open.button.clone(), Side::Bottom, Align::Start, 4.0)
        .focus_return(open.button.clone())
        .on_escape(close);
    let beneath = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden().cursor(Cursor::Default);
    vec![beneath.key("under the choices").on_press(close), comes(list, Side::Bottom)]
}
