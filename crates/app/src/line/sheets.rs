//! What opens over the composer: quick commands, to put one into it and to write them, and the
//! guides that go with every reply of a chat.

use rune::{Align, Anim, Cursor, El, Key, KeyEvent, ScrollSpec, Side, TextEdit, TextStyle, Tx, col, row, text};
use wackchatter_engine::{Act, Command, Desk};
use wackchatter_story::js;
use wackchatter_story::prompt::{Guidance, Role};
use wackchatter_story::snippets::{Edit, Snippet};

use super::offers::Offers;
use super::{COMMANDS, GUIDES, Line};
use crate::app::App;
use crate::chat::{Voice, inked};
use crate::choice::Choices;
use crate::cocreator::ask;
use crate::controls::{FIELD, QUICK, field, labelled, lines, plain, refill, select, switch};
use crate::icons::{self, icon};
use crate::popup::{self, Popup, sheet};
use crate::spelling::spelled;
use crate::theme::{Theme, body, display, mono};

/// Between what opens and the button it came from.
const GAP: f32 = 4.0;

/// What is being changed in the one that is open.
#[derive(Default)]
pub struct Sheet {
    cards: Vec<Card>,
    /// The one another press deletes.
    armed: Option<String>,
    /// How guidance goes into a prompt, once somebody wants to see that.
    form: Option<Form>,
}

/// One guide or command.
struct Card {
    id: String,
    name: TextEdit,
    text: TextEdit,
}

struct Form {
    guidance: Guidance,
    template: TextEdit,
    offers: Offers,
    focused: bool,
    depths: [TextEdit; 2],
}

impl Form {
    fn new(guidance: Guidance) -> Self {
        let depths = [guidance.depth, guidance.guide_depth].map(|depth| TextEdit::new(depth.to_string()));
        let template = TextEdit::new(&*guidance.template);
        Self { guidance, template, offers: Offers::default(), focused: false, depths }
    }
}

/// What a depth or a role is of: the text typed for one reply, or the guides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    Guidance,
    Guides,
}

impl Whose {
    const fn select(self) -> &'static str {
        match self {
            Self::Guidance => "guidance role",
            Self::Guides => "guide role",
        }
    }

    const fn of(self, guidance: &mut Guidance) -> (&mut i64, &mut Role) {
        match self {
            Self::Guidance => (&mut guidance.depth, &mut guidance.role),
            Self::Guides => (&mut guidance.guide_depth, &mut guidance.guide_role),
        }
    }
}

const ROLES: [(Role, &str); 3] = [(Role::System, "System"), (Role::User, "User"), (Role::Assistant, "Assistant")];
const TEMPLATE: &str = "guidance template";

fn called(role: Role) -> &'static str {
    ROLES.iter().find(|(one, _)| *one == role).map_or("", |(_, name)| name)
}

/// What the two lists say about themselves.
struct Words {
    title: &'static str,
    about: &'static str,
    none: &'static str,
    name: [&'static str; 2],
    text: &'static str,
    add: &'static str,
    delete: &'static str,
}

const OF_COMMANDS: Words = Words {
    title: "Quick commands",
    about: "Named snippets dropped into the message box, ready to send. Nothing ships with the app — these are yours \
            to write.",
    none: "No commands yet. Add one, then pick it from the bolt menu — try “Generate an ending”.",
    name: ["Command name", "Name"],
    text: "What should land in the message box?",
    add: "Add command",
    delete: "Delete command",
};

const FOR_CREATORS: Words = Words {
    title: "Quick commands",
    about: "What you often say to the Co-Creator, ready to be put into the message box. Your chats have a list of \
            their own.",
    none: "No commands yet. Add one — try “Make it shorter, and keep what is specific”.",
    ..OF_COMMANDS
};

const OF_GUIDES: Words = Words {
    title: "Persistent guides",
    about: "Standing instructions the model sees on every reply in this chat. Not a message — nobody has to read them \
            back.",
    none: "",
    name: ["Guide name", ""],
    text: "What should always be true of the replies?",
    add: "Add guide",
    delete: "Delete guide",
};

impl Sheet {
    /// Has a card for each of these, and leaves alone what is being typed in one.
    fn follow(&mut self, snippets: &[Snippet]) {
        let mut before = std::mem::take(&mut self.cards);
        self.cards = snippets
            .iter()
            .map(|snippet| match before.iter().position(|card| card.id == snippet.id) {
                Some(at) => before.swap_remove(at),
                None => Card {
                    id: snippet.id.clone(),
                    name: TextEdit::new(&*snippet.name),
                    text: TextEdit::new(&*snippet.text),
                },
            })
            .collect();
    }

    fn card(&mut self, id: &str) -> Option<&mut Card> {
        self.cards.iter_mut().find(|card| card.id == id)
    }
}

/// What a card's two fields are called.
fn fields(id: &str) -> [String; 2] {
    [format!("name of {id}"), format!("text of {id}")]
}

impl Line {
    /// Shows how what is typed and the guides go into a prompt.
    pub fn unfold_guidance(&mut self, desk: &Desk) {
        self.sheet.form = Some(Form::new(desk.guidance.clone()));
    }
}

impl App {
    /// Opens one of these, or closes it if it is open.
    pub fn open_sheet(&mut self, popup: Popup, tx: &mut Tx) {
        self.line.sheet = Sheet::default();
        if self.popup.as_ref() == Some(&popup) {
            self.popup = None;
            return;
        }
        let first = matches!(popup, Popup::EditCommands | Popup::EditCreatorCommands);
        self.popup = Some(popup);
        self.tend_sheet();
        if let Some(card) = self.line.sheet.cards.first().filter(|_| first) {
            let [name, _] = fields(&card.id);
            tx.focus_when_shown(name, false);
        }
    }

    /// Takes in what became of the list that is open.
    pub fn tend_sheet(&mut self) {
        match (&self.popup, &self.view.chat) {
            (Some(Popup::EditCommands), _) => self.line.sheet.follow(&self.view.desk.commands),
            (Some(Popup::EditCreatorCommands), _) => self.line.sheet.follow(&self.view.desk.workshop.commands),
            // They open from their own row, and that is only there with something in it.
            (Some(Popup::Guides), Some(chat)) if chat.guides.is_empty() => self.popup = None,
            (Some(Popup::Guides), Some(chat)) => self.line.sheet.follow(&chat.guides),
            _ => {}
        }
    }

    /// Changes the list that is open.
    fn change(&self, edit: Edit) {
        match self.popup {
            Some(Popup::Guides) => self.act(Act::Guides(edit)),
            Some(Popup::EditCreatorCommands) => self.send(Command::CreatorCommands(edit)),
            _ => self.send(Command::Commands(edit)),
        }
    }

    /// Changes how replies are guided.
    fn guided(&mut self, change: impl FnOnce(&mut Form)) {
        let Some(form) = &mut self.line.sheet.form else { return };
        let before = form.guidance.clone();
        change(form);
        form.guidance.template.clone_from(&form.template.text);
        if form.guidance != before {
            let guidance = form.guidance.clone();
            self.send(Command::Guidance(guidance));
        }
    }

    fn form(&mut self) -> Option<&mut Form> {
        self.line.sheet.form.as_mut()
    }
}

/// Draws what is open, with what lies under it and over it.
pub fn open(app: &App, [width, tall]: [f32; 2]) -> Vec<El> {
    let (sheet, button) = match (&app.popup, &app.view.chat) {
        (Some(Popup::Commands), Some(_)) => (pick(app, false), COMMANDS),
        (Some(Popup::CreatorCommands), None) => (pick(app, true), ask::COMMANDS),
        (Some(Popup::EditCommands), Some(_)) => {
            let width = (0.3 * width).clamp(340.0, 460.0);
            (editor(app, &app.view.desk.commands, &OF_COMMANDS, [width, tall], None), COMMANDS)
        }
        (Some(Popup::EditCreatorCommands), None) => {
            let width = (0.3 * width).clamp(340.0, 460.0);
            let commands = &app.view.desk.workshop.commands;
            (editor(app, commands, &FOR_CREATORS, [width, tall], None), ask::COMMANDS)
        }
        (Some(Popup::Guides), Some(chat)) => {
            let width = (0.32 * width).clamp(360.0, 480.0);
            let settings = settings(app);
            (editor(app, &chat.guides, &OF_GUIDES, [width, tall], Some(settings)), GUIDES)
        }
        _ => return Vec::new(),
    };
    let sheet = popup::beside(sheet.key("sheet").role("dialog"), button, Side::Top, Align::Start, GAP);
    let mut all: Vec<El> = popup::beneath(app).into_iter().chain([sheet]).collect();
    all.extend(over(app, [width, tall]));
    all
}

/// What lies over one that is open: the macros for the template.
fn over(app: &App, [width, tall]: [f32; 2]) -> Option<El> {
    let theme = &app.look.theme;
    let form = app.line.sheet.form.as_ref()?;
    let inside = (0.32 * width).clamp(360.0, 480.0) - 2.0 * (ROOM + SECTION);
    let offer = form.focused.then(|| form.offers.open(&form.template, false)).flatten();
    offer.map(|offer| {
        form.offers.view(&offer, TEMPLATE, [inside, tall], theme, |app, n, _| {
            app.guided(|form| form.offers.press(&mut form.template, false, n));
        })
    })
}

/// Quick commands to put into the composer: into the chat's, or into the Co-Creator's.
fn pick(app: &App, creates: bool) -> El {
    let (theme, desk) = (&app.look.theme, &app.view.desk);
    let commands = if creates { &desk.workshop.commands } else { &desk.commands };
    let what = if creates { "Click one to write it below" } else { "Click one to put it in the Line" };
    let edits = if creates { Popup::EditCreatorCommands } else { Popup::EditCommands };
    let head = row()
        .w_full()
        .items_baseline()
        .justify_between()
        .px(6.0)
        .pb(4.0)
        .child(text("Quick commands").font(display(16.0, 700.0)).color(theme.text))
        .child(text(what).font(body(12.0, 400.0)).color(theme.faint));
    let choices = commands.iter().filter(|command| command.counts()).map(|command| {
        let words = command.text.clone();
        let begins = js::trim(&command.text).split('\n').next().unwrap_or_default().to_owned();
        col()
            .w_full()
            .gap(1.0)
            .px(10.0)
            .py(8.0)
            .radius(12.0)
            .hover_fill(theme.hover)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .cursor(Cursor::Pointer)
            .label(command.label())
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.popup = None;
                if creates { app.suggest_to_cocreator(&words, tx) } else { app.insert(&words, tx) }
            })
            .child(text(command.label()).font(body(13.5, 600.0)).color(theme.text).truncate().w_full())
            .child(text(begins).font(body(12.5, 400.0)).color(theme.faint).truncate().w_full())
    });
    let choices: Vec<_> = choices.collect();
    let list = if choices.is_empty() {
        let none = "No commands yet. Write one with Edit.";
        text(none).font(body(13.0, 400.0)).color(theme.faint).px(10.0).py(8.0)
    } else {
        col()
            .key("commands")
            .w_full()
            .max_h(320.0)
            .gap(1.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .children(choices)
    };
    let edit = row()
        .h(30.0)
        .items_center()
        .gap(6.0)
        .px(12.0)
        .radius(15.0)
        .border(1.0, theme.line_strong)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Edit")
        .on_press(move |app: &mut App, tx: &mut Tx| app.open_sheet(edits.clone(), tx))
        .child(icon(&icons::PENCIL, icons::TINY, theme.soft).group_color(theme.text))
        .child(text("Edit").font(body(12.5, 400.0)).color(theme.soft).group_color(theme.text));
    let foot = row().w_full().justify_end().mt(6.0).pt(9.0).border_sides([1.0, 0.0, 0.0, 0.0], theme.line).child(edit);
    sheet(theme, 360.0, 13.0).label_static("Quick commands").gap(4.0).child(head).child(list).child(foot)
}

/// Room around what is in a sheet, around what a section of it holds, and between two fields.
const ROOM: f32 = 16.0;
const SECTION: f32 = 12.0;
const BETWEEN: f32 = 8.0;

/// A list of short texts, to write more of and to change.
fn editor(app: &App, snippets: &[Snippet], words: &'static Words, [width, tall]: [f32; 2], more: Option<El>) -> El {
    let (theme, state) = (&app.look.theme, &app.line.sheet);
    let guides = more.is_some();
    let about = text(words.about).font(body(12.5, 400.0)).color(theme.faint).wrap().mt(4.0);
    let title = TextStyle { tracking: -0.17, line_height: 22.1, ..display(17.0, 700.0) };
    let title = text(words.title).font(title).color(theme.text);
    let head = col().w_full().child(title).child(about);
    let list = if snippets.is_empty() {
        // Guides close with the last of them.
        let none = text(words.none).font(body(11.0, 400.0)).color(theme.faint).wrap().align(Align::Center);
        col().w_full().padding(14.0).radius(14.0).border(1.0, theme.line).child(none.w_full())
    } else {
        let cards = snippets.iter().filter_map(|snippet| {
            let card = state.cards.iter().find(|card| card.id == snippet.id)?;
            Some(one(app, card, snippet, state.armed.as_deref() == Some(&*snippet.id), words, guides))
        });
        col().w_full().gap(8.0).children(cards)
    };
    let add = plain(Some(&icons::PLUS), words.add, theme)
        .on_press(|app: &mut App, _: &mut Tx| app.change(Edit::Add { name: None, text: String::new() }));
    let inside = col()
        .w_full()
        .gap(if guides { 12.0 } else { 14.0 })
        .padding(ROOM)
        .child(head)
        .child(list)
        .child(row().child(add))
        .children(more);
    let scroll = col()
        .key("page")
        .w_full()
        .max_h(f32::min(0.6 * tall, 420.0) - 2.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(inside);
    sheet(theme, width, 1.0).label_static(words.title).child(scroll)
}

/// One of them.
fn one(app: &App, card: &Card, snippet: &Snippet, armed: bool, words: &Words, guides: bool) -> El {
    let theme = &app.look.theme;
    let [name_key, text_key] = fields(&card.id);
    let id = || card.id.clone();
    let on = snippet.on;
    let turn = guides.then(|| {
        let id = id();
        switch(on, theme)
            .label(format!("Enable {}", snippet.name))
            .on_press(move |app: &mut App, _: &mut Tx| app.change(Edit::Turn { id: id.clone(), on: !on }))
    });
    let (edits, changes) = (id(), id());
    let name = field(&card.name, name_key, FIELD, words.name[1], theme)
        .grow(1.0)
        .single_line()
        .label_static(words.name[0])
        .on_edit_opt(move |app: &mut App| app.line.sheet.card(&edits).map(|card| &mut card.name))
        .on_input_change(move |app: &mut App, _: &mut Tx| {
            let name = app.line.sheet.card(&changes).map(|card| card.name.text.clone());
            if let Some(name) = name {
                app.change(Edit::Name { id: changes.clone(), name });
            }
        });
    let (edits, changes) = (id(), id());
    let called = if snippet.name.is_empty() { if guides { "Guide" } else { "Command" } } else { &snippet.name };
    let written = field(&card.text, text_key.clone(), FIELD, words.text, theme).label(format!("{called} text"));
    let typed = move |app: &mut App, _: &mut Tx| {
        let text = app.line.sheet.card(&changes).map(|card| card.text.text.clone());
        if let Some(text) = text {
            app.change(Edit::Text { id: changes.clone(), text });
        }
    };
    let written = spelled(
        lines(written, FIELD, 3.0),
        app,
        text_key,
        &card.text,
        move |app| app.line.sheet.card(&edits).map(|card| &mut card.text),
        typed,
    );
    col()
        .key(format!("card {}", card.id))
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .radius(14.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        // Still something you wrote, which has to be found again to be switched on.
        .opacity(if on { 1.0 } else { 0.55 })
        .child(
            row().w_full().items_center().gap(8.0).children(turn).child(name).child(delete(card, armed, words, theme)),
        )
        .child(written)
}

/// The button that throws one away, on the second press.
fn delete(card: &Card, armed: bool, words: &Words, theme: &Theme) -> El {
    let id = card.id.clone();
    let button = row()
        .key("delete")
        .h(32.0)
        .items_center()
        .px(13.0)
        .radius(16.0)
        .hover_group()
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer);
    if !armed {
        return button
            .label_static(words.delete)
            .help(words.delete)
            .hover_fill(theme.hover)
            .on_press(move |app: &mut App, _: &mut Tx| app.line.sheet.armed = Some(id.clone()))
            .child(icon(&icons::TRASH, icons::SMALL, theme.faint).group_color(theme.text));
    }
    let disarm = |app: &mut App, on_it: bool, _: &mut Tx| {
        if !on_it {
            app.line.sheet.armed = None;
        }
    };
    button
        .label_static("Click again to delete")
        .help("Click again to delete")
        .fill(theme.danger_soft)
        .border(1.0, theme.danger)
        .on_hover_change(disarm)
        .on_focus_change(disarm)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.line.sheet.armed = None;
            app.change(Edit::Remove(id.clone()));
        })
        .child(text("Sure?").font(body(12.5, 500.0)).color(theme.text))
}

/// How what is typed for one reply, and the guides, go into a prompt.
fn settings(app: &App) -> El {
    let (theme, form) = (&app.look.theme, app.line.sheet.form.as_ref());
    let unfolded = form.is_some();
    let title = TextStyle { weight: 600.0, tracking: 0.84, ..mono(13.0) };
    let head = row()
        .key("guidance settings")
        .w_full()
        .items_center()
        .gap(8.0)
        .padding(SECTION)
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label_static("Guidance settings")
        .expanded(unfolded)
        .on_press(|app: &mut App, _: &mut Tx| match app.line.sheet.form.take() {
            Some(_) => {}
            None => app.line.unfold_guidance(&app.view.desk),
        })
        .child(
            icon(&icons::CHEVRON_RIGHT, icons::SMALL, theme.faint)
                .rotate(if unfolded { std::f32::consts::FRAC_PI_2 } else { 0.0 })
                .rotate_motion(QUICK),
        )
        .child(text("GUIDANCE SETTINGS").font(title).color(theme.faint));
    let section = col().w_full().pt(11.0).border_sides([1.0, 0.0, 1.0, 0.0], theme.line).child(head);
    section.children(form.map(|form| unfold(app, form)))
}

fn unfold(app: &App, form: &Form) -> El {
    let theme = &app.look.theme;
    let template = lines(field(&form.template, TEMPLATE, FIELD, "", theme), FIELD, 3.0)
        .label_static("Guidance template")
        .spans(inked(&form.template.text, &Voice::Plain, None, theme))
        .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| {
            let mut done = false;
            app.guided(|form| done = form.offers.key(&mut form.template, false, event, tx));
            done
        })
        .on_input_selection(|app: &mut App, _: &mut Tx| {
            if let Some(form) = app.form() {
                form.offers.moved();
            }
        })
        .on_focus_change(|app: &mut App, focused: bool, _: &mut Tx| {
            if let Some(form) = app.form() {
                form.focused = focused;
            }
        });
    let typed = |app: &mut App, _: &mut Tx| app.guided(|form| form.offers.typed());
    let template =
        spelled(template, app, TEMPLATE, &form.template, |app| app.form().map(|form| &mut form.template), typed);
    let about = "{{input}} is replaced with what you typed. Type {{ for the rest of the macros.";
    let depth = |whose: Whose, label: &'static str, about: &'static str| {
        let number = field(&form.depths[whose as usize], label, FIELD, "", theme)
            .single_line()
            .label_static(label)
            .on_edit_opt(move |app: &mut App| app.form().map(|form| &mut form.depths[whose as usize]))
            .on_input_key(move |app: &mut App, event: &KeyEvent, _: &mut Tx| {
                let step = match &event.key {
                    Key::Up => 1,
                    Key::Down => -1,
                    // Only a number can be typed.
                    Key::Text(typed) if !event.mods.cmd && !event.mods.ctrl => {
                        return !typed.bytes().all(|letter| letter.is_ascii_digit());
                    }
                    _ => return false,
                };
                app.guided(|form| {
                    let (depth, _) = whose.of(&mut form.guidance);
                    *depth = (*depth + step).max(0);
                    refill(&mut form.depths[whose as usize], depth.to_string());
                });
                true
            })
            .on_input_change(move |app: &mut App, _: &mut Tx| {
                // While it is being typed there may be nothing in it, and that isn't a depth.
                app.guided(|form| {
                    if let Ok(depth) = form.depths[whose as usize].text.parse() {
                        *whose.of(&mut form.guidance).0 = depth;
                    }
                });
            })
            .on_focus_change(move |app: &mut App, focused: bool, _: &mut Tx| {
                if let Some(form) = app.form().filter(|_| !focused) {
                    let depth = whose.of(&mut form.guidance).0.to_string();
                    if form.depths[whose as usize].text != depth {
                        form.depths[whose as usize] = TextEdit::new(depth);
                    }
                }
            });
        labelled(label, number, Some(about), theme).grow(1.0)
    };
    let role = |whose: Whose, label: &'static str| {
        let role = *whose.of(&mut form.guidance.clone()).1;
        let select = select(whose.select(), label, called(role), app, move |_| {
            let chosen = ROLES.iter().position(|(one, _)| *one == role);
            Choices::new(ROLES.map(|(_, name)| name), chosen, move |app, n, _| {
                app.guided(|form| *whose.of(&mut form.guidance).1 = ROLES[n].0);
            })
        });
        labelled(label, select, None, theme).grow(1.0)
    };
    let pair = |one: El, other: El| row().w_full().items_start().gap(BETWEEN).child(one).child(other);
    let reset = plain(None, "Reset to defaults", theme).on_press(|app: &mut App, _: &mut Tx| {
        app.guided(|form| *form = Form::new(Guidance::default()));
    });
    col()
        .w_full()
        .gap(16.0)
        .px(SECTION)
        .pb(16.0)
        .child(labelled("Guidance template", template, Some(about), theme))
        .child(pair(
            depth(Whose::Guidance, "Guidance depth", "0 places it after the last message."),
            role(Whose::Guidance, "Guidance role"),
        ))
        .child(pair(depth(Whose::Guides, "Guide depth", "Shared by every guide."), role(Whose::Guides, "Guide role")))
        .child(row().child(reset))
}
