//! The island opened on who a chat is with: the people talked to last, this chat, and the others
//! with the same character.

use std::sync::Arc;

use rune::{
    Anim, Color, Cursor, El, FileDialogOptions, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, oklcha, row, text,
    text_input,
};
use wackchatter_engine::{Act, ChatLine, Command, Person, Retell, State, Transcript};

use super::options::{armed, armed_pill, count, end, feet, foot, head, hovers, list, note, option, pill, sign};
use super::{Notice, others, over, pane};
use crate::app::App;
use crate::controls::{self, QUICK, off, words};
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::margin::Tool;
use crate::popup::Pane;
use crate::theme::{Theme, body, display};

const WAITS: &str = "Wait for the current operation to finish.";

/// The people in a row, whoever is on screen first.
const PEOPLE: usize = 6;
/// How far back to look for them.
const BACK: usize = 40;
const LARGE: Size = Size { across: 50.0, letter: 21.0 };
/// The chat's name while it is being changed.
const TITLE: &str = "chat name";

#[derive(Default)]
pub struct Cast {
    /// Another name for the chat, while somebody writes one.
    name: Option<TextEdit>,
    /// What another press does for good.
    armed: Option<String>,
}

impl App {
    fn rename(&mut self, tx: &mut Tx) {
        let Some(chat) = &self.view.chat else { return };
        let mut name = TextEdit::new(&*chat.title);
        // Whoever wants another one only has to type it.
        name.set_selection(0, chat.title.len());
        (self.island.cast.name, self.island.cast.armed) = (Some(name), None);
        tx.focus_when_shown(TITLE, false);
    }

    /// Gives the chat the name that was written, unless it says nothing.
    fn renamed(&mut self) {
        let Some(name) = self.island.cast.name.take() else { return };
        let name = name.text.trim();
        if !name.is_empty() && self.view.chat.as_ref().is_some_and(|chat| *chat.title != *name) {
            self.act(Act::Rename(name.to_owned()));
        }
    }

    /// Does something for good the second time somebody asks for it.
    fn twice(&mut self, what: String, act: impl FnOnce(&mut Self)) {
        if self.island.cast.armed.as_ref() == Some(&what) {
            self.island.cast.armed = None;
            act(self);
        } else {
            self.island.cast.armed = Some(what);
        }
    }
}

pub fn view(app: &App, chat: &Transcript) -> El {
    let theme = &app.look.theme;
    let who = &chat.character;
    let name = text(who.name.as_str())
        .font(TextStyle { line_height: 23.4, ..display(18.0, 700.0) })
        .color(theme.text)
        .truncate();
    let intro = (!chat.intro.is_empty()).then(|| {
        text(&*chat.intro)
            .font(TextStyle { line_height: 16.25, ..body(12.5, 400.0) })
            .color(theme.muted)
            .wrap()
            .max_lines(2)
    });
    let top = row()
        .w_full()
        .items_center()
        .gap(14.0)
        .pt(2.0)
        .px(4.0)
        .pb(4.0)
        .child(face(theme, who.portrait.as_deref(), &who.name, false, LARGE))
        .child(col().grow(1.0).min_w(0.0).child(name).children(intro))
        .children(card(app, chat));

    let people = lately(app, chat);
    let people = (people.len() > 1).then(|| {
        let blanks = std::iter::repeat_with(|| el().grow(1.0).flex_basis(0.0)).take(PEOPLE - people.len());
        let row = row().w_full().gap(6.0).children(people.iter().map(|one| person(one, chat, theme))).children(blanks);
        let all = words("All characters", body(12.0, 400.0), theme.accent).on_press(|app: &mut App, tx: &mut Tx| {
            app.popup = None;
            app.open_tool(Some(Tool::Characters), tx);
        });
        [head("Recent characters", Some(all), theme), row]
    });

    let said = chat.rows.len() + chat.live.as_ref().map_or(0, |live| usize::from(live.row.is_some()));
    pane(580.0)
        .child(top)
        .children(people.into_iter().flatten())
        .child(head("This chat", Some(note(count(said, "message"), theme)), theme))
        .child(title(app, chat))
        .child(acts(app, chat))
        .child(head(&format!("Other chats with {}", who.name), None, theme))
        .child(chats(app, chat))
}

/// What can be done with their card, while there is one.
fn card(app: &App, chat: &Transcript) -> Option<El> {
    let theme = &app.look.theme;
    let read = pill(&icons::CARD, "Read card", theme).on_press(|app: &mut App, tx: &mut Tx| {
        app.read_card(Some(""), tx);
    });
    let card = Arc::clone(&chat.card);
    let edit = pill(&icons::PENCIL, "Edit", theme).on_press(move |app: &mut App, tx: &mut Tx| {
        app.popup = None;
        app.read_about(&card, tx);
    });
    app.has(Tool::Card).then(|| row().gap(6.0).child(read).child(edit))
}

/// Whoever is on screen, and those talked to before them.
fn lately<'a>(app: &'a App, chat: &Transcript) -> Vec<&'a Arc<Person>> {
    let of = |card: &str| app.view.people.iter().find(|person| *person.card == *card);
    let mut people: Vec<&Arc<Person>> = of(&chat.card).into_iter().collect();
    for person in app.view.chats.iter().take(BACK).filter_map(|line| of(&line.chat.character)) {
        if people.len() < PEOPLE && !people.iter().any(|one| Arc::ptr_eq(one, person)) {
            people.push(person);
        }
    }
    people
}

fn person(person: &Person, chat: &Transcript, theme: &Theme) -> El {
    let who = &person.who;
    let here = *person.card == *chat.card;
    let card = person.card.to_string();
    let name = text(who.name.as_str()).font(body(12.5, 500.0)).color(theme.text).truncate().max_w_frac(1.0);
    let tile = col()
        .key(format!("person {card}"))
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .items_center()
        .gap(7.0)
        .px(5.0)
        .pt(13.0)
        .pb(11.0)
        .radius(18.0)
        .border(1.0, if here { theme.accent_line } else { Color::TRANSPARENT })
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(who.name.clone())
        .checked(here)
        .on_press(move |app: &mut App, _: &mut Tx| app.go_to(card.clone()))
        .child(face(theme, who.portrait.as_deref(), &who.name, false, LARGE))
        .child(name);
    if here { tile.fill(theme.accent_soft) } else { tile.fill(oklcha(1.0, 0.0, 0.0, 0.03)).hover_fill(over()) }
}

/// What the chat is called. Pressing it makes it a field.
fn title(app: &App, chat: &Transcript) -> El {
    let theme = &app.look.theme;
    let line = row().w_full().min_h(36.0).items_center().px(4.0);
    if let Some(name) = &app.island.cast.name {
        let field = text_input(name, TextStyle { line_height: 22.0, ..display(17.0, 650.0) })
            .key(TITLE)
            .single_line()
            .w_full()
            .h(36.0)
            .px(11.0)
            .radius(10.0)
            .fill(oklcha(1.0, 0.0, 0.0, 0.05))
            .border(1.0, theme.accent_line)
            .no_focus_ring()
            .color(theme.text)
            .caret(theme.text, theme.selection)
            .label_static("Chat name")
            .on_edit(|app: &mut App| app.island.cast.name.get_or_insert_default())
            .on_submit(|app: &mut App, _: &mut Tx| app.renamed())
            .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
                let leave = event.key == Key::Escape;
                if leave {
                    app.island.cast.name = None;
                }
                leave
            })
            .on_focus_change(|app: &mut App, on, _: &mut Tx| {
                if !on {
                    app.renamed();
                }
            });
        return line.child(field);
    }
    let font = TextStyle { line_height: 23.4, ..display(18.0, 650.0) };
    let name = row()
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(8.0)
        .ml(-6.0)
        .px(6.0)
        .py(4.0)
        .radius(8.0)
        .hover_group()
        .hover_fill(oklcha(1.0, 0.0, 0.0, 0.06))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label(format!("Rename {}", chat.title))
        .help("Rename this chat")
        .on_press(|app: &mut App, tx: &mut Tx| app.rename(tx))
        .child(text(&*chat.title).font(font).color(theme.text).truncate().shrink().min_w(0.0))
        .child(icon(&icons::PENCIL, icons::SMALL, theme.faint).group_color(theme.accent));
    line.child(name)
}

/// What can be done with the chat.
fn acts(app: &App, chat: &Transcript) -> El {
    let theme = &app.look.theme;
    let card = chat.card.to_string();
    let new = pill(&icons::PLUS, "New chat", theme)
        .key("new")
        .help(format!("Start over with {}", chat.character.name))
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.popup = None;
            app.send(Command::NewChat(card.clone()));
        });
    let checkpoint = pill(&icons::BRANCH, "Save checkpoint", theme).key("checkpoint");
    let checkpoint = match chat.rows.last().map(|last| Arc::clone(&last.id)) {
        Some(last) => checkpoint.help("Go on in a copy, and leave this one as it is").on_press(
            move |app: &mut App, _: &mut Tx| {
                app.popup = None;
                app.act(Act::Branch(Arc::clone(&last)));
            },
        ),
        None => off(checkpoint).help("This chat has no messages yet."),
    };
    let recap =
        pill(&icons::REWIND, "Previously on…", theme).key("recap").help("Have a model tell what happened so far");
    let told = chat.chat.to_string();
    let busy = chat.live.is_some() || chat.remembering.is_some();
    let why = match (busy, chat.rows.is_empty()) {
        (true, _) => Some(WAITS),
        (_, true) => Some("This chat has no messages yet."),
        _ => None,
    };
    let recap = match why {
        Some(why) => off(recap).help(why),
        None => recap.on_press(move |app: &mut App, tx: &mut Tx| {
            app.send(Command::Recap(Retell::Tell(told.clone())));
            app.open_island(Pane::Recap, tx);
        }),
    };
    let name = files_name(&chat.title);
    let from = chat.chat.to_string();
    let export = pill(&icons::DOWNLOAD, "Export", theme).key("export");
    let export = if busy {
        off(export).help(WAITS)
    } else {
        export.help("Write this chat into a file").on_press(move |app: &mut App, tx: &mut Tx| {
            app.popup = None;
            export_chat(from.clone(), format!("{name}.json"), tx);
        })
    };
    let card = chat.card.to_string();
    let import = pill(&icons::UPLOAD, "Import", theme)
        .key("import")
        .help(format!("Read a chat from a file, as one with {}", chat.character.name))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.popup = None;
            import_chat(card.clone(), tx);
        });
    let id = chat.chat.to_string();
    let delete = if app.island.cast.armed.as_ref() == Some(&id) {
        armed_pill(&icons::TRASH, "Delete this chat?", theme)
    } else {
        pill(&icons::TRASH, "Delete chat", theme)
    };
    let delete = disarms(delete).key("delete").on_press(move |app: &mut App, _: &mut Tx| {
        let chat = id.clone();
        app.twice(id.clone(), |app| {
            app.popup = None;
            app.send(Command::DeleteChat(chat));
        });
    });
    let close = pill(&icons::CLOSE, "Close chat", theme).key("close").on_press(|app: &mut App, _: &mut Tx| {
        app.popup = None;
        app.send(Command::CloseChat);
    });
    row()
        .w_full()
        .flex_wrap()
        .gap(6.0)
        .px(4.0)
        .pb(2.0)
        .children([new, checkpoint, recap, export, import, delete, close])
}

impl App {
    /// Writes the chat on screen into a file.
    pub fn export_here(&mut self, tx: &mut Tx) {
        let Some(chat) = &self.view.chat else { return };
        if chat.live.is_some() || chat.remembering.is_some() {
            self.tell(Notice::problem(&WAITS.into()), tx.clock());
        } else {
            export_chat(chat.chat.to_string(), format!("{}.json", files_name(&chat.title)), tx);
        }
    }

    /// Reads one from a file, as another with whoever is on screen.
    pub fn import_here(&mut self, tx: &mut Tx) {
        if let Some(chat) = &self.view.chat {
            import_chat(chat.card.to_string(), tx);
        }
    }
}

/// What a chat's file would be called.
fn files_name(title: &str) -> String {
    let name: String = title.chars().map(|c| if matches!(c, '/' | ':' | '\\') { '-' } else { c }).collect();
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() { "chat".into() } else { name.into() }
}

fn chat_file(title: &str) -> FileDialogOptions {
    let kinds = vec![("Chats".into(), vec!["json".into()])];
    FileDialogOptions { title: title.into(), filters: kinds, ..FileDialogOptions::default() }
}

fn export_chat(chat: String, name: String, tx: &mut Tx) {
    let options = FileDialogOptions { file_name: Some(name), ..chat_file("Export chat") };
    tx.save_file(options, move |app: &mut App, picked, tx| match picked {
        Ok(Some(to)) => app.send(Command::ExportChat { chat, to }),
        Ok(None) => {}
        Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
    });
}

fn import_chat(card: String, tx: &mut Tx) {
    tx.open_file(chat_file("Import chat"), move |app: &mut App, picked, tx| match picked {
        Ok(Some(from)) => app.send(Command::ImportChat { card, from }),
        Ok(None) => {}
        Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
    });
}

/// Whoever goes elsewhere has thought better of it.
fn disarms(button: El) -> El {
    controls::disarms(button, |app| app.island.cast.armed = None)
}

/// Every other chat with the same character.
fn chats(app: &App, chat: &Transcript) -> El {
    let theme = &app.look.theme;
    let others = app.view.chats.iter().filter(|line| *line.chat.character == *chat.card && *line.chat.id != *chat.chat);
    let others: Vec<El> = others.map(|line| other(app, line)).collect();
    if others.is_empty() {
        return feet([foot("No other chats yet.", theme)]);
    }
    list(300.0).children(others)
}

fn other(app: &App, line: &ChatLine) -> El {
    let theme = &app.look.theme;
    let ChatLine { chat, state, .. } = line;
    let before = match state {
        State::Quiet => sign(&icons::CHAT, theme),
        // A chat that something goes on in says so here too.
        State::Writing | State::Unread => {
            el().w(30.0).center().child(others::portrait(line, others::FACE, theme, app.still.get()))
        }
    };
    let last: Vec<&str> = chat.last.split_whitespace().collect();
    let last: String = last.join(" ").chars().take(120).collect();
    let about = if last.is_empty() { count(chat.messages, "message") } else { last };
    let used = app.dates.borrow().short(chat.modified).unwrap_or_default();
    let id = chat.id.clone();
    let go = option(before, &chat.title, &about, Some(end(used, theme)), theme)
        .label(format!("{} · {}", chat.title, line.character.name))
        .on_press(move |app: &mut App, tx: &mut Tx| app.open_chat(id.clone(), tx));

    let id = chat.id.clone();
    let sure = app.island.cast.armed.as_ref() == Some(&chat.id);
    let delete = disarms(row())
        .h(30.0)
        .min_w(30.0)
        .center()
        .radius(9.0)
        .cursor(Cursor::Pointer)
        .label(format!("Delete {}", chat.title))
        .help(if sure { "Click again to delete. It goes to the trash bin." } else { "Delete this chat" })
        .on_press(move |app: &mut App, _: &mut Tx| {
            let chat = id.clone();
            app.twice(id.clone(), |app| app.send(Command::DeleteChat(chat)));
        });
    let delete = if sure {
        armed(delete, theme).px(10.0).child(text("Delete?").font(body(12.0, 600.0)).color(theme.text).nowrap())
    } else {
        delete
            .group_opacity(0.0, 1.0)
            .hover_group()
            .hover_fill(over())
            .child(icon(&icons::TRASH, icons::SMALL, theme.faint).group_color(theme.text))
    };
    let delete = row().pin(None, Some(0.0), Some(6.0), Some(0.0)).items_center().child(delete);
    row().key(format!("chat {}", chat.id)).w_full().hover_group().child(hovers(go).pr(46.0)).child(delete)
}
