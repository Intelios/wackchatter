//! Where the Co-Creators begin: what somebody left off, and the ways to begin something else.

use std::sync::Arc;

use rune::{Align, Cursor, El, Icon, Side, SurfaceFit, TextStyle, Tx, col, el, row, text};
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{COUNTED, SessionLine};
use wackchatter_engine::{Command, Cut, Person, Sit, State};

use super::Armed;
use super::card::blank_key;
use super::field::dots;
use super::setup::INSTRUCTIONS;
use crate::app::App;
use crate::controls::{QUICK, disarms, few, scrolls, seek, sought};
use crate::faces::{Size, face, tile};
use crate::icons::{self, icon};
use crate::island::count;
use crate::popup::{self, Popup};
use crate::theme::{Theme, body, display};

/// How wide the page gets, and what is beside it and under it.
const WIDEST: f32 = 1280.0;
const SIDE: f32 = 44.0;
const BELOW: f32 = 48.0;
/// The picture of whoever was worked on last.
const FACE: [f32; 2] = [220.0, 330.0];
/// The most cards to pick from at once. Whoever wants another one looks for it.
const MOST: usize = 40;

/// What opens the list of cards, and the field in it. The same for presets.
const EXISTING: &str = "edit existing";
const WHICH: &str = "which card";
const PRESET: &str = "work on a preset";
const WHICH_PRESET: &str = "which preset";

pub fn cut() -> Cut {
    Cut::of(FACE, 15.0)
}

impl App {
    fn choose_card(&mut self, tx: &mut Tx) {
        let open = self.popup == Some(Popup::WhichCard);
        self.popup = (!open).then_some(Popup::WhichCard);
        crate::controls::refill(&mut self.cocreator.seek, "");
        if !open {
            tx.focus_when_shown(WHICH, false);
        }
    }

    fn choose_preset(&mut self, tx: &mut Tx) {
        let open = self.popup == Some(Popup::WhichPreset);
        self.popup = (!open).then_some(Popup::WhichPreset);
        crate::controls::refill(&mut self.cocreator.seek, "");
        if !open {
            tx.focus_when_shown(WHICH_PRESET, false);
        }
    }

    fn delete_session(&mut self, id: &Arc<str>) {
        let armed = Armed::Session(Arc::clone(id));
        if self.cocreator.armed.as_ref() == Some(&armed) {
            self.disarm_creation();
            self.send(Command::Sessions(Sit::Delete(id.to_string())));
        } else {
            self.cocreator.armed = Some(armed);
        }
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let room = app.margin.room(app.window.get()).1;
    let side = if room < 800.0 { 24.0 } else { SIDE };
    let width = (room - 2.0 * side).min(WIDEST);
    let all = &app.view.sessions;
    let only = app.cocreator.only;
    let sessions: Vec<&SessionLine> = all.iter().filter(|line| only.is_none_or(|only| line.kind == only)).collect();
    let first = sessions.first();
    let rest = &sessions[first.map_or(0, |_| 1)..];
    let earlier = (!rest.is_empty()).then(|| {
        let label = TextStyle { tracking: 0.96, ..body(12.0, 600.0) };
        let label = text("EARLIER").font(label).color(theme.faint).px(12.0).mb(8.0);
        let rows = rest.iter().map(|line| one(app, line, width));
        col().key("earlier").w_full().mt(34.0).child(label).child(col().w_full().gap(2.0).children(rows))
    });
    let page = col()
        .w(width)
        .pt(super::ABOVE + 10.0)
        .pb(BELOW)
        .child(head(app, sessions.len(), only, width))
        .child(
            first.map_or_else(|| nobody(only, theme).key("nobody"), |line| left_off(app, line, width).key("left off")),
        )
        .children(earlier);
    let page = col().key("sessions page").w_full().h_full().items_center().child(page);
    scrolls(page, theme).clip_fade_linear(0.0, super::ABOVE, 0.0, 28.0)
}

/// What this is, and how to begin. `only` is which kind is listed.
fn head(app: &App, many: usize, only: Option<Kind>, width: f32) -> El {
    let theme = &app.look.theme;
    let size = if width < 720.0 { 34.0 } else { 46.0 };
    let title = TextStyle { tracking: -0.025 * size, line_height: size * 1.05, ..display(size, 780.0) };
    let (name, about) = match only {
        None => ("Co-Creator", "Build a card or a preset by talking it through."),
        Some(Kind::Card) => ("Character Co-Creator", "Build a card by talking it through."),
        Some(Kind::Preset) => ("Preset Co-Creator", "Work on a preset by talking it through."),
    };
    let title = text(name).font(title).color(theme.text).nowrap();
    let about = match many {
        0 => about.into(),
        many => count(many, "session"),
    };
    let about = text(about).font(body(13.0, 400.0)).color(theme.faint).nowrap();
    // Whoever came for a preset finds nothing about cards here, and the other way round.
    let [for_cards, for_presets] = [Kind::Card, Kind::Preset].map(|kind| only.is_none_or(|only| only == kind));
    let new = first_way(&icons::PLUS, "New card", theme);
    let new = new.key("new card").on_press(|app: &mut App, tx: &mut Tx| app.create_card(None, tx));
    let open = app.popup == Some(Popup::WhichCard);
    let existing = way("Edit an existing character", theme).key(EXISTING).expanded(open);
    let existing = existing.on_press(|app: &mut App, tx: &mut Tx| app.choose_card(tx));
    let existing = (for_cards && !app.view.people.is_empty()).then_some(existing);
    let open = app.popup == Some(Popup::WhichPreset);
    let on = "Work on a preset";
    let preset = if for_cards { way(on, theme) } else { first_way(&icons::SLIDERS, on, theme) };
    let preset = preset.key(PRESET).expanded(open).on_press(|app: &mut App, tx: &mut Tx| app.choose_preset(tx));
    let preset = (for_presets && !app.view.bench.names.is_empty()).then_some(preset);
    let ways = row().flex_wrap().items_center().gap(8.0);
    let told = way("Instructions", theme).key(INSTRUCTIONS).expanded(app.popup == Some(Popup::Instructions));
    let told = told.on_press(|app: &mut App, tx: &mut Tx| app.open_instructions(tx));
    let ways = ways.children(for_cards.then_some(new)).children(existing).children(preset).child(told);
    let kinds = (!app.view.sessions.is_empty()).then(|| {
        let all = [("All", None), ("Characters", Some(Kind::Card)), ("Presets", Some(Kind::Preset))];
        few("Which sessions", all.map(|(name, kind)| (name, kind == only)), theme, |app, at, _| {
            app.cocreator.only = [None, Some(Kind::Card), Some(Kind::Preset)][at];
        })
    });
    let about = row().items_center().gap(14.0).children(kinds).child(about.key("how many"));
    let words = col().gap(8.0).child(title).child(about);
    row().w_full().flex_wrap().items_end().justify_between().gap(18.0).mb(22.0).child(words).child(ways)
}

/// The pill that most people came to press.
fn first_way(sign: &'static Icon, label: &'static str, theme: &Theme) -> El {
    row()
        .h(38.0)
        .items_center()
        .gap(7.0)
        .pl(14.0)
        .pr(18.0)
        .radius(19.0)
        .fill(theme.accent)
        .hover_brightness(1.06)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(icon(sign, 16.0, theme.accent_ink))
        .child(text(label).font(body(13.5, 650.0)).color(theme.accent_ink).nowrap())
}

/// A pill beside it with only a line around it.
pub fn way(label: &'static str, theme: &Theme) -> El {
    row()
        .h(38.0)
        .items_center()
        .px(16.0)
        .radius(19.0)
        .border(1.0, theme.line_strong)
        .fill(theme.background.alpha(0.4))
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(text(label).font(body(13.5, 500.0)).color(theme.soft).group_color(theme.text).nowrap())
}

/// Before there is any session, or any of this kind.
fn nobody(only: Option<Kind>, theme: &Theme) -> El {
    let title = TextStyle { tracking: -0.5, line_height: 34.0, ..display(28.0, 750.0) };
    let (words, about) = if only == Some(Kind::Preset) {
        let about = "You talk, it works on the blocks, and every word it changes is lit where it stands. Try what \
                     came of it beside the old one. Your library only changes when you save.";
        ("Say what replies get wrong", about)
    } else {
        let about = "You talk, it writes, and every word it changes is lit on the card. Undo what you don’t like. \
                     Your library only changes when you save.";
        ("Say who you have in mind", about)
    };
    let title = text(words).font(title).color(theme.text).wrap();
    let about = text(about).font(TextStyle { line_height: 25.6, ..body(16.0, 400.0) }).color(theme.muted).wrap();
    let sign = el().size(64.0, 64.0).center().radius(32.0).fill(theme.accent_soft);
    let sign = sign.child(icon(&icons::SPARKLES, 30.0, theme.accent));
    let words = col().gap(8.0).max_w(620.0).child(title).child(about);
    let card = row().w_full().items_center().gap(26.0).px(30.0).py(34.0).radius(22.0);
    card.fill(theme.solid).border(1.0, theme.line).child(sign).child(words.shrink())
}

/// Their picture, once it is there.
fn portrait(app: &App, line: &SessionLine, size: [f32; 2]) -> El {
    let theme = &app.look.theme;
    let place = el().size(size[0], size[1]).radius(14.0);
    let Some(own) = &line.face else {
        let sign = if line.kind == Kind::Preset { Some(icon(&icons::SLIDERS, 64.0, theme.accent)) } else { None };
        let letter = || {
            let first = line.who.name.trim().chars().next().unwrap_or('?').to_uppercase().to_string();
            text(first).font(display(92.0, 750.0)).color(theme.accent)
        };
        return place.center().fill(theme.accent_soft).child(sign.unwrap_or_else(letter));
    };
    match app.pictures.as_ref().and_then(|cut| cut.get(&own.path, own.changed, self::cut())) {
        Some(picture) => place.pixels_fit(&picture, SurfaceFit::Fill),
        None => place.fill(theme.raised),
    }
}

/// How far it has come.
pub fn stands(line: &SessionLine, theme: &Theme) -> (String, rune::Color) {
    let about = &line.about;
    let changes = |many: usize| if many == 1 { "1 change to save".into() } else { format!("{many} changes to save") };
    if line.state == State::Writing {
        return ("Writing".into(), theme.accent);
    }
    match (line.kind, &about.saved) {
        (_, Some(_)) if about.changes == 0 => ("Saved".into(), theme.accent),
        (Kind::Card, _) if about.file.is_none() => (format!("New card, {} of {COUNTED}", about.written), theme.faint),
        (_, _) if about.changes == 0 => ("No changes yet".into(), theme.faint),
        (_, _) => (changes(about.changes), theme.faint),
    }
}

/// What was worked on last, with a picture as large as it deserves.
fn left_off(app: &App, line: &SessionLine, width: f32) -> El {
    let theme = &app.look.theme;
    let about = &line.about;
    let dates = app.dates.borrow();
    let when = dates.ago(about.modified.as_millisecond()).unwrap_or_default();
    let eyebrow = TextStyle { tracking: 0.72, ..body(12.0, 600.0) };
    let eyebrow = text(format!("WHERE YOU LEFT OFF · {}", when.to_uppercase())).font(eyebrow).color(theme.accent);
    let title = TextStyle { tracking: -0.8, line_height: 43.0, ..display(40.0, 760.0) };
    let title = text(&*line.who.name).font(title).color(theme.text).wrap().w_full();
    let last = if about.last.is_empty() { "Nothing was said yet." } else { &about.last };
    let last = text(last.to_owned()).font(TextStyle { line_height: 24.8, ..body(15.5, 400.0) });
    let last = last.color(theme.soft).wrap().wrap_anywhere().max_lines(4).max_w(600.0);
    let small = body(12.5, 400.0);
    let (stands, ink) = stands(line, theme);
    let facts = row()
        .flex_wrap()
        .gap(16.0)
        .child(text(count(about.messages, "message")).font(small).color(theme.faint).nowrap())
        .children((line.state == State::Writing).then(|| dots(app.still.get(), theme.accent)))
        .child(text(stands).font(small).color(ink).nowrap());
    let go = row()
        .h(42.0)
        .items_center()
        .gap(6.0)
        .pl(18.0)
        .pr(14.0)
        .radius(21.0)
        .fill(theme.accent)
        .child(text("Keep going").font(body(14.5, 650.0)).color(theme.accent_ink).nowrap())
        .child(icon(&icons::CHEVRON_RIGHT, 16.0, theme.accent_ink));
    let words = col().grow(1.0).min_w(0.0).justify_center().items_start().gap(12.0);
    let words = words.child(eyebrow.nowrap()).child(title).child(last).child(facts).child(go.mt(6.0));
    let wide = width >= 620.0;
    let id = Arc::clone(&line.id);
    row()
        .key("left off")
        .w_full()
        .gap(30.0)
        .padding(22.0)
        .radius(22.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        .hover_border(theme.accent_line)
        .hover_group()
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(format!("Keep going with {}", line.who.name))
        .on_press(move |app: &mut App, tx: &mut Tx| app.open_session(&id, tx))
        .children(wide.then(|| portrait(app, line, FACE)))
        .child(words)
        .child(removes(app, line).pin(None, Some(14.0), Some(14.0), None))
}

/// Takes a session out of the list, once it was pressed a second time.
fn removes(app: &App, line: &SessionLine) -> El {
    let theme = &app.look.theme;
    let armed = app.cocreator.armed == Some(Armed::Session(Arc::clone(&line.id)));
    let id = Arc::clone(&line.id);
    let button = row()
        .key("delete this session")
        .h(32.0)
        .min_w(32.0)
        .center()
        .gap(6.0)
        .radius(16.0)
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, _: &mut Tx| app.delete_session(&id));
    let button = if armed {
        let words = text("Click again").font(body(12.5, 500.0)).color(theme.danger).nowrap();
        let help = "Deletes the conversation. The card in your library stays";
        button.px(12.0).fill(theme.danger_soft).border(1.0, theme.danger_line).help(help).child(words)
    } else {
        let button = button.hover_fill(theme.hover).label_static("Delete this session").help("Delete this session");
        button.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK).child(icon(&icons::TRASH, 15.0, theme.muted))
    };
    disarms(button, App::disarm_creation)
}

/// A session from before that.
fn one(app: &App, line: &SessionLine, width: f32) -> El {
    let theme = &app.look.theme;
    let about = &line.about;
    let name = text(&*line.who.name).font(display(16.0, 700.0)).color(theme.text).truncate().w_full();
    let last = if about.last.is_empty() { "No messages yet" } else { &about.last };
    let last = text(last.to_owned()).font(body(12.5, 400.0)).color(theme.faint).truncate().w_full();
    let words = col().grow(1.0).min_w(0.0).child(name).child(last);
    let (stands, ink) = stands(line, theme);
    let stands = text(stands).font(body(12.0, 400.0)).color(ink).nowrap();
    let when = app.dates.borrow().ago(about.modified.as_millisecond()).unwrap_or_default();
    let when = text(when).font(body(12.0, 400.0)).color(theme.faint).nowrap().min_w(84.0).align(Align::End);
    let round = if line.kind == Kind::Preset {
        el().size(42.0, 42.0).center().radius(21.0).fill(theme.accent_soft).child(icon(
            &icons::SLIDERS,
            19.0,
            theme.accent,
        ))
    } else {
        face(theme, line.who.portrait.as_deref(), &line.who.name, false, Size { across: 42.0, letter: 17.0 })
    };
    let id = Arc::clone(&line.id);
    row()
        .key(format!("session {}", line.id))
        .w_full()
        .items_center()
        .gap(14.0)
        .px(12.0)
        .py(8.0)
        .radius(14.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(format!("Go on with {}", line.who.name))
        .on_press(move |app: &mut App, tx: &mut Tx| app.open_session(&id, tx))
        .child(round)
        .child(words)
        .children((line.state == State::Writing).then(|| dots(app.still.get(), theme.accent)))
        .children((width >= 560.0).then_some(stands))
        .child(when)
        .child(removes(app, line))
}

/// What hangs over the page: the list of cards, and what can be done about something that isn't written.
pub fn over(app: &App, tall: f32) -> Vec<El> {
    let theme = &app.look.theme;
    let open = match &app.popup {
        Some(Popup::WhichCard) if app.is_creating() => {
            popup::beside(which(app), EXISTING, Side::Bottom, Align::End, 8.0)
        }
        Some(Popup::Instructions) if app.is_creating() => {
            popup::beside(super::setup::instructions(app, tall), INSTRUCTIONS, Side::Bottom, Align::End, 8.0)
        }
        Some(Popup::WhichPreset) if app.is_creating() => {
            popup::beside(which_preset(app), PRESET, Side::Bottom, Align::End, 8.0)
        }
        Some(Popup::Blank(place)) if app.session().is_some() => {
            let place = *place;
            let choices = [
                popup::choice(
                    &icons::SPARKLES,
                    "Have it written",
                    "Asks the Co-Creator for it",
                    theme,
                    move |app, tx| {
                        app.suggest_to_cocreator(asks(place), tx);
                    },
                ),
                popup::choice(&icons::PENCIL, "Write it yourself", "Right here on the card", theme, move |app, tx| {
                    match place {
                        "entries" => app.add_lore(tx),
                        "updates" => app.add_card_update(tx),
                        place => app.open_place(place, tx),
                    }
                }),
            ];
            popup::beside(
                popup::menu(theme, choices).fill(theme.solid.alpha(1.0)),
                blank_key(place),
                Side::Top,
                Align::Start,
                6.0,
            )
        }
        _ => match super::bench::over(app) {
            Some(sheet) => sheet,
            None => return Vec::new(),
        },
    };
    popup::beneath(app).into_iter().chain([open]).collect()
}

/// What to ask for something that isn't there.
fn asks(place: &str) -> &'static str {
    match place {
        "description" => "Write the description.",
        "personality" => "Write the personality.",
        "scenario" => "Write the scenario.",
        "first_mes" => "Write the first message.",
        "mes_example" => "Write some example dialogue.",
        "tags" => "Pick a few tags.",
        "creator_notes" => "Write the creator’s notes.",
        "system_prompt" => "Write a system prompt for this card.",
        "post_history_instructions" => "Write the post-history instructions.",
        "updates" => "Write an update for the card about what we changed.",
        "creator" => "Set the card’s creator to ",
        _ => "Write a lorebook entry about ",
    }
}

/// The cards there are, to pick one from.
fn which(app: &App) -> El {
    let theme = &app.look.theme;
    let looks_for = app.cocreator.seek.text.trim().to_lowercase();
    let fits = |person: &&Arc<Person>| looks_for.is_empty() || person.who.name.to_lowercase().contains(&looks_for);
    let mut found: Vec<&Arc<Person>> = app.view.people.iter().filter(fits).collect();
    let more = found.len().saturating_sub(MOST);
    found.truncate(MOST);
    let field = seek(&app.cocreator.seek, WHICH, "Which card?", "Which card?".into(), theme)
        .on_edit(|app: &mut App| &mut app.cocreator.seek)
        .on_submit(|app: &mut App, tx: &mut Tx| {
            let looks_for = app.cocreator.seek.text.trim().to_lowercase();
            let first = app.view.people.iter().find(|person| person.who.name.to_lowercase().contains(&looks_for));
            if let Some(card) = first.map(|person| person.card.to_string()) {
                app.popup = None;
                app.create_card(Some(card), tx);
            }
        });
    let rows = found.iter().map(|person| {
        let card = person.card.to_string();
        row()
            .key(format!("card {}", person.card))
            .w_full()
            .items_center()
            .gap(11.0)
            .px(8.0)
            .py(6.0)
            .radius(12.0)
            .hover_fill(theme.hover)
            .hover_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
            .cursor(Cursor::Pointer)
            .label(person.who.name.clone())
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.popup = None;
                app.create_card(Some(card.clone()), tx);
            })
            .child(tile(theme, &person.who, 34.0, 10.0, 15.0))
            .child(text(&*person.who.name).font(body(14.0, 500.0)).color(theme.text).truncate().shrink().min_w(0.0))
    });
    let rows: Vec<El> = rows.collect();
    let none = rows.is_empty().then(|| crate::controls::hint("Nobody by that name.", theme).px(8.0).py(6.0));
    let further = (more > 0).then(|| {
        crate::controls::hint(format!("{} more. Type a name to find them.", count(more, "card")), theme).px(8.0).py(6.0)
    });
    let list = col().key("cards").w_full().max_h(380.0).children(rows).children(none).children(further);
    let sheet = popup::sheet(theme, 330.0, 10.0).gap(8.0).role("dialog").label_static("Which card?");
    sheet.child(row().w_full().child(sought(field, theme))).child(scrolls(list, theme))
}

/// The presets there are, to pick one from. The one in use comes first, as the likeliest.
fn which_preset(app: &App) -> El {
    let theme = &app.look.theme;
    let bench = &app.view.bench;
    let looks_for = app.cocreator.seek.text.trim().to_lowercase();
    let in_use = |name: &str| bench.name.as_deref() == Some(name);
    let mut found: Vec<&String> = bench.names.iter().filter(|name| name.to_lowercase().contains(&looks_for)).collect();
    found.sort_by_key(|name| !in_use(name));
    let first = found.first().map(|name| (*name).clone());
    let field = seek(&app.cocreator.seek, WHICH_PRESET, "Which preset?", "Which preset?".into(), theme)
        .on_edit(|app: &mut App| &mut app.cocreator.seek)
        .on_submit(move |app: &mut App, tx: &mut Tx| {
            if let Some(name) = first.clone() {
                app.popup = None;
                app.work_on_preset(name, tx);
            }
        });
    let rows = found.iter().map(|name| {
        let label = (*name).clone();
        let used = in_use(name).then(|| text("Your chats use it").font(body(12.0, 400.0)).color(theme.faint).nowrap());
        let sign = el().size(34.0, 34.0).center().radius(10.0).fill(theme.accent_soft);
        row()
            .key(format!("preset {name}"))
            .w_full()
            .items_center()
            .gap(11.0)
            .px(8.0)
            .py(6.0)
            .radius(12.0)
            .hover_fill(theme.hover)
            .hover_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
            .cursor(Cursor::Pointer)
            .label(label.clone())
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.popup = None;
                app.work_on_preset(label.clone(), tx);
            })
            .child(sign.child(icon(&icons::SLIDERS, 16.0, theme.accent)))
            .child(text(name.as_str()).font(body(14.0, 500.0)).color(theme.text).truncate().grow(1.0).min_w(0.0))
            .children(used)
    });
    let rows: Vec<El> = rows.collect();
    let none = rows.is_empty().then(|| crate::controls::hint("No preset by that name.", theme).px(8.0).py(6.0));
    let list = col().key("presets").w_full().max_h(380.0).children(rows).children(none);
    let sheet = popup::sheet(theme, 330.0, 10.0).gap(8.0).role("dialog").label_static("Which preset?");
    sheet.child(row().w_full().child(sought(field, theme))).child(scrolls(list, theme))
}
