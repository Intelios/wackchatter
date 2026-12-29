//! The library as a whole: backing it up, the chats that were deleted, and where it is.

use std::path::PathBuf;

use jiff::Timestamp;
use rune::{Cursor, El, FileDialogOptions, Shape, ShapeGradient, TextEdit, TextStyle, Tx, col, el, oklcha, row, text};
use wackchatter_engine::{Care, Command};
use wackchatter_library::{Binned, Holds, Spot, Verdict, backup_name};

use super::{Place, group, hint, lede};
use crate::app::App;
use crate::controls::{
    self, FIELD, act, disarms, field, labelled, off, plain, quiet, refill, setting, small_switch, solid,
};
use crate::faces;
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::island::{Notice, count};
use crate::theme::{LEADING, Theme, body, display, mono};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// A backup older than this is worth a nudge, in days.
const STALE: i64 = 14;

/// What somebody is doing in this chapter.
#[derive(Default)]
pub struct Safe {
    /// The library that was looked at.
    seen: Option<PathBuf>,
    /// Whether the keys go into a backup.
    keys: bool,
    /// What another press does for good.
    sure: Option<Sure>,
    /// The folder it could be in.
    folder: TextEdit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Sure {
    Chat(String),
    Bin,
    Move,
    Renew,
}

impl App {
    fn care(&self, what: Care) {
        self.send(Command::Library(what));
    }

    /// Has the library looked at once somebody is here to see it.
    pub fn tend_safe(&mut self) {
        let here = self.settings.chapter == super::Chapter::Library && self.margin.tool.is_some_and(is_settings);
        let root = &self.view.safe.root;
        if here && !root.as_os_str().is_empty() && self.settings.safe.seen.as_ref() != Some(root) {
            if self.settings.safe.seen.replace(root.clone()).is_some() {
                refill(&mut self.settings.safe.folder, "");
            }
            self.care(Care::Look);
        }
    }

    /// For the pictures of it.
    #[cfg(any(debug_assertions, test))]
    pub fn name_folder(&mut self, folder: &str) {
        refill(&mut self.settings.safe.folder, folder);
    }

    pub fn make_backup(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Back up the library".into(),
            file_name: Some(format!("{}.zip", backup_name())),
            filters: vec![("Zip".into(), vec!["zip".into()])],
            ..FileDialogOptions::default()
        };
        let keys = self.settings.safe.keys;
        tx.save_file(options, move |app: &mut App, picked, tx| match picked {
            Ok(Some(to)) => app.care(Care::BackUp { to, keys }),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn browse_for_library(&mut self, tx: &mut Tx) {
        let options =
            FileDialogOptions { title: "Where should the library be?".into(), ..FileDialogOptions::default() };
        tx.open_folder(options, |app: &mut App, picked, tx| match picked {
            Ok(Some(folder)) => app.consider(&folder.display().to_string()),
            Ok(None) => {}
            Err(why) => app.tell(Notice::problem(&why.to_string().into()), tx.clock()),
        });
    }

    fn consider(&mut self, folder: &str) {
        let safe = &mut self.settings.safe;
        safe.sure = None;
        refill(&mut safe.folder, folder);
        self.care(Care::Consider(folder.to_owned()));
    }

    /// Does this the second time it is asked for.
    fn when_sure(&mut self, what: Sure, does: impl FnOnce(&mut Self)) {
        if self.settings.safe.sure.take().as_ref() == Some(&what) {
            does(self);
        } else {
            self.settings.safe.sure = Some(what);
        }
    }
}

fn is_settings(tool: crate::margin::Tool) -> bool {
    tool == crate::margin::Tool::Settings
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let about = "Everything goes in one zip: characters, chats, presets, personas, lorebooks, backgrounds and the bin. \
                 To restore, unzip it anywhere and point “Where it lives” below at the folder inside.";
    let keys = app.settings.safe.keys;
    let keys = small_switch(keys, theme)
        .label_static("Include API keys")
        .on_press(|app: &mut App, _: &mut Tx| app.settings.safe.keys = !app.settings.safe.keys);
    let why = "Off by default: the zip isn’t protected, so anyone who opens it can read them";
    col()
        .w_full()
        .gap(20.0)
        .child(lede("Everything you’ve made, where it lives, and how it’s kept safe.", theme))
        .child(super::found(app, Place::Backup).child(card(app)))
        .child(setting("Include API keys in the backup", why, keys, theme))
        .child(hint(about, theme))
        .child(bin(app))
        .child(place(app))
        .children(origin(app))
}

/// Bytes, as short as they can be said.
fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let (mut value, mut unit) = (bytes as f64 / 1024.0, 0);
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        (value, unit) = (value / 1024.0, unit + 1);
    }
    if value < 10.0 { format!("{value:.1} {}", UNITS[unit]) } else { format!("{value:.0} {}", UNITS[unit]) }
}

/// How long ago the last backup was made, in words.
fn age(made: Option<i64>, now: i64) -> String {
    let Some(made) = made else { return "No backup made from this app yet".into() };
    let ago = |n: i64, unit: &str| format!("Backed up {n} {unit}{} ago", if n == 1 { "" } else { "s" });
    let near = |n: i64, whole: i64| (n + whole / 2) / whole;
    let minutes = near((now - made).max(0), MINUTE);
    let (hours, days) = (near(minutes, 60), near(near(minutes, 60), 24));
    match (minutes, hours, days) {
        (..2, ..) => "Backed up just now".into(),
        (..60, ..) => ago(minutes, "minute"),
        (_, ..24, _) => ago(hours, "hour"),
        (_, _, 1) => "Backed up yesterday".into(),
        (_, _, ..60) => ago(days, "day"),
        _ => ago(near(days, 30), "month"),
    }
}

/// When a chat was deleted.
fn deleted(app: &App, at: i64, now: i64) -> String {
    match (now - at) / DAY {
        ..1 => "today".into(),
        1 => "yesterday".into(),
        days @ 2..30 => format!("{days} days ago"),
        _ => app.dates.borrow().day(at).unwrap_or_default(),
    }
}

/// What there is, and when it was last put somewhere safe.
fn card(app: &App) -> El {
    let theme = &app.look.theme;
    let safe = &app.view.safe;
    let now = Timestamp::now().as_millisecond();
    let made = app.view.desk.backed_up;
    let path = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(icon(&icons::FOLDER, icons::SMALL, theme.muted))
        .child(text(safe.root.display().to_string()).font(mono(11.0)).color(theme.muted).truncate().shrink().min_w(0.0))
        .help(safe.root.display().to_string());
    let number = |number: String, of: &'static str| {
        let font = TextStyle { tracking: -0.52, line_height: 27.3, ..display(26.0, 750.0) };
        let small = TextStyle { line_height: 17.25, ..body(11.5, 400.0) };
        col()
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .child(text(number).font(font).color(theme.text).nowrap())
            .child(text(of).font(small).color(theme.faint))
    };
    let room = safe.size.map_or("…".to_owned(), |(bytes, _)| size(bytes));
    let numbers = row()
        .w_full()
        .gap(10.0)
        .child(number(grouped(app.view.people.len() as u64), "characters"))
        .child(number(grouped(app.view.desk.personas.len() as u64), "personas"))
        .child(number(room, "on disk"));
    let stale = made.is_none_or(|made| now - made > STALE * DAY);
    let dot = el().w(7.0).h(7.0).radius(3.5).fill(if stale { theme.skip } else { theme.lore });
    let (words, making) = match safe.backing_up {
        Some(done) => (format!("Building your backup… {:.0}%", done * 100.0), true),
        None => (age(made, now), false),
    };
    let words = text(words).font(TextStyle { line_height: 18.75, ..body(12.5, 400.0) }).color(theme.muted).truncate();
    let save = row()
        .key("back up")
        .h(30.0)
        .items_center()
        .gap(6.0)
        .px(14.0)
        .radius(15.0)
        .fill(theme.accent)
        .hover_brightness(1.06)
        .cursor(Cursor::Pointer)
        .label_static("Back up now")
        .child(icon(&icons::DOWNLOAD, icons::TINY, theme.accent_ink))
        .child(text("Back up now").font(body(12.5, 600.0)).color(theme.accent_ink).nowrap())
        .on_press(|app: &mut App, tx: &mut Tx| app.make_backup(tx));
    let foot = row().w_full().items_center().gap(10.0).child(dot);
    let foot = foot.child(words.grow(1.0).shrink().min_w(0.0)).child(if making { off(save) } else { save });
    let ground = oklcha(0.5, 0.02 * theme.character.chroma, theme.character.hue, 0.1);
    let light = theme.accent_soft;
    let shine = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).clip_rounded(18.0).inert().shape_with(
        move |[wide, tall], _| {
            let light = ShapeGradient::radial([wide, 0.0], [260.0, 160.0], [(0.0, light), (1.0, light.alpha(0.0))]);
            Shape::new().rect_gradient([0.0, 0.0, wide, tall], light)
        },
    );
    col()
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .radius(18.0)
        .fill(ground)
        .border(1.0, theme.line)
        .child(shine)
        .children([path, numbers, foot])
}

/// The deleted chats.
fn bin(app: &App) -> El {
    let theme = &app.look.theme;
    let all = app.view.safe.bin.as_deref().unwrap_or_default();
    let aside = (!all.is_empty()).then(|| count(all.len(), "chat"));
    let place = group(app, Place::Bin, "Recently deleted", aside);
    if all.is_empty() {
        let nothing = app.view.safe.bin.as_ref().map(|_| hint("Nothing here. Deleted chats wait in this bin.", theme));
        return place.children(nothing);
    }
    let now = Timestamp::now().as_millisecond();
    let rows = col().w_full().gap(2.0).children(all.iter().map(|chat| binned(app, chat, now)));
    let sure = app.settings.safe.sure == Some(Sure::Bin);
    let words = if sure { format!("Click again to delete all {} for good", all.len()) } else { "Empty the bin".into() };
    let ink = if sure { theme.danger } else { theme.muted };
    let empty = (all.len() > 1).then(|| {
        let button = quiet(&icons::TRASH, words, ink, theme)
            .key("empty the bin")
            .on_press(|app: &mut App, _: &mut Tx| app.when_sure(Sure::Bin, |app| app.care(Care::Discard(None))));
        let button = if sure { button.border(1.0, theme.danger_line) } else { button };
        row().w_full().child(disarms(button, |app| app.settings.safe.sure = None))
    });
    place.child(rows).children(empty)
}

fn binned(app: &App, chat: &Binned, now: i64) -> El {
    let theme = &app.look.theme;
    let person = app.person(&chat.character);
    let face = match person {
        Some(person) => faces::tile(theme, &person.who, 28.0, 8.0, 13.0),
        None => el().w(28.0).h(28.0).radius(8.0).fill(theme.raised),
    };
    let name = person.map_or_else(|| chat.character.trim_end_matches(".png"), |person| &person.who.name);
    let long = if chat.messages > 0 { format!(" · {}", count(chat.messages, "message")) } else { String::new() };
    let about = format!("{name} · deleted {}{long}", deleted(app, chat.deleted, now));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(chat.title.clone())
                .font(TextStyle { line_height: 19.5, ..body(13.0, 500.0) })
                .color(theme.text)
                .truncate(),
        )
        .child(text(about).font(TextStyle { line_height: 16.5, ..body(11.0, 400.0) }).color(theme.faint).truncate());

    let id = chat.id.clone();
    let back = act(&icons::RESTORE, "Restore this chat", None, theme).label(format!("Restore {}", chat.title));
    let back = if person.is_some() {
        back.on_press(move |app: &mut App, _: &mut Tx| app.care(Care::Restore(id.clone())))
    } else {
        let why = format!("{} no longer exists. Import the character again, then restore.", chat.character);
        off(back).help(why)
    };
    let (id, sure) = (chat.id.clone(), app.settings.safe.sure.as_ref() == Some(&Sure::Chat(chat.id.clone())));
    let away = if sure {
        controls::act_again("Click again to delete for good", theme)
    } else {
        act(&icons::TRASH, "Delete for good", None, theme).label(format!("Delete {} for good", chat.title))
    };
    let away = away.key("away").on_press(move |app: &mut App, _: &mut Tx| {
        let chat = id.clone();
        app.when_sure(Sure::Chat(id.clone()), |app| app.care(Care::Discard(Some(chat))));
    });
    row()
        .key(chat.id.clone())
        .w_full()
        .items_center()
        .gap(10.0)
        .px(8.0)
        .py(6.0)
        .radius(12.0)
        .hover_fill(theme.hover)
        .child(face)
        .child(words)
        .child(back)
        .child(disarms(away, |app| app.settings.safe.sure = None))
}

/// The folder it is in, which it can be moved out of.
fn place(app: &App) -> El {
    let theme = &app.look.theme;
    let safe = &app.view.safe;
    let root = safe.root.clone();
    let path = text(root.display().to_string())
        .font(TextStyle { line_height: 13.0 * LEADING, ..mono(13.0) })
        .color(theme.text)
        .wrap_anywhere()
        .min_w(0.0)
        .cursor(Cursor::Pointer)
        .role("button")
        .label_static("Show the library in Finder")
        .help("Show in Finder")
        .on_press(move |app: &mut App, tx: &mut Tx| {
            if let Err(why) = tx.reveal_path(&root) {
                app.tell(Notice::problem(&why.to_string().into()), tx.clock());
            }
        });
    let whose = match &safe.usual {
        None => "Named by WACKCHATTER_LIBRARY.",
        Some(usual) if *usual == safe.root => "Default folder.",
        Some(_) => "Custom folder.",
    };
    let long = safe.size.map(|(bytes, files)| format!(" · {} · {}", size(bytes), count(files, "file")));
    let about = text(format!("{whose}{}", long.unwrap_or_default()));
    let about = about.font(TextStyle { line_height: 16.5, ..body(11.0, 400.0) }).color(theme.muted).wrap();
    let known = safe.warnings.iter().map(|warning| note(warning, theme));
    let whole = group(app, Place::Folder, "Where it lives", None)
        .child(col().w_full().gap(4.0).child(path).child(about))
        .children(known);
    let told = safe.told.as_ref().map(|told| hint(&**told, theme).key("told"));
    let Some(usual) = &safe.usual else {
        let why = "WACKCHATTER_LIBRARY names this folder. Start without it to change it here.";
        return whole.child(hint(why, theme)).children(told);
    };

    let here = &app.settings.safe;
    let edit = field(&here.folder, "library folder", FIELD, "Pick a folder, or type a full path", theme)
        .label_static("Move to")
        .single_line()
        .on_edit_opt(|app: &mut App| Some(&mut app.settings.safe.folder))
        .on_input_change(|app: &mut App, _: &mut Tx| app.settings.safe.sure = None)
        .on_submit(|app: &mut App, _: &mut Tx| app.consider(&app.settings.safe.folder.text.clone()))
        .on_focus_change(|app: &mut App, on: bool, _: &mut Tx| {
            if !on {
                app.consider(&app.settings.safe.folder.text.clone());
            }
        });
    let browse = plain(None, "Browse…", theme).on_press(|app: &mut App, tx: &mut Tx| app.browse_for_library(tx));
    let pick = row().w_full().items_center().gap(8.0).child(edit.grow(1.0).min_w(0.0)).child(browse);
    let pick = labelled("Move to", pick, None, theme);

    // It is about what is in the field, or about nothing.
    let verdict = safe.verdict.as_ref().filter(|verdict| verdict.0 == here.folder.text && !verdict.0.is_empty());
    let said = verdict.map(|verdict| says(app, &verdict.1));
    let (label, to) = match verdict.map(|verdict| &verdict.1) {
        Some(Verdict { spot: Spot::Library(_), path, .. }) => ("Use the library already here", Some(path.clone())),
        Some(Verdict { spot: Spot::Free { .. }, path, .. }) => ("Move here", Some(path.clone())),
        _ => ("Move here", None),
    };
    let sure = here.sure == Some(Sure::Move);
    let go = match to {
        None => off(plain(None, label, theme)),
        Some(to) => {
            let button = if sure {
                solid("Click again to confirm", theme.danger, theme.background)
            } else {
                plain(None, label, theme)
            };
            disarms(button, |app| app.settings.safe.sure = None).on_press(move |app: &mut App, _: &mut Tx| {
                let to = to.clone();
                app.when_sure(Sure::Move, |app| app.care(Care::Settle(to)));
            })
        }
    };
    let back = (*usual != safe.root).then(|| {
        let usual = usual.display().to_string();
        plain(None, "Use the default folder", theme)
            .key("default")
            .on_press(move |app: &mut App, _: &mut Tx| app.consider(&usual))
    });
    let buttons = row().w_full().flex_wrap().gap(8.0).child(go.key("go")).children(back);
    whole.child(pick).children(said).child(buttons).children(told)
}

/// Something to know before it costs somebody something.
fn note(words: &str, theme: &Theme) -> El {
    let font = TextStyle { line_height: 18.0, ..body(12.5, 400.0) };
    let words = text(words.to_owned()).font(font).color(theme.text).wrap().shrink().min_w(0.0);
    row().w_full().px(12.0).py(8.0).radius(12.0).fill(theme.skip_soft).child(words)
}

/// What would become of the folder in the field.
fn says(app: &App, verdict: &Verdict) -> El {
    let theme = &app.look.theme;
    let mut lines: Vec<String> = verdict.warnings.clone();
    let edge = match &verdict.spot {
        Spot::No(_) => theme.danger,
        _ if !lines.is_empty() => theme.skip,
        _ => theme.line_strong,
    };
    match &verdict.spot {
        Spot::Same => lines = vec!["Already using this folder.".into()],
        Spot::No(why) => lines.push(why.clone()),
        Spot::Free { same_disk } => {
            lines.push("Empty folder. Your library will be moved into it.".into());
            if *same_disk {
                lines.push("Same disk, so this is instant.".into());
            } else {
                lines.push("A different disk, so everything is copied. This can take a minute.".into());
                lines.push("Your old folder is kept until you delete it yourself.".into());
            }
        }
        Spot::Library(Holds { characters, presets, lorebooks, used }) => {
            let more = [(*presets, "preset"), (*lorebooks, "lorebook")].into_iter().filter(|(n, _)| *n > 0);
            let more = more.map(|(n, what)| format!(" · {}", count(n, what))).collect::<String>();
            lines.push(format!("A WackChatter library: {}{more}.", count(*characters, "character")));
            let day = used.and_then(|used| app.dates.borrow().day(used));
            lines.extend(day.map(|day| format!("Last used {day}.")));
            lines.push("Nothing is moved. Your current folder is left exactly as it is.".into());
        }
    }
    let font = TextStyle { line_height: 18.85, ..body(13.0, 400.0) };
    let lines = lines
        .into_iter()
        .enumerate()
        .map(|(n, line)| text(line).font(font).color(if n == 0 { theme.text } else { theme.muted }).wrap().w_full());
    row()
        .key("verdict")
        .w_full()
        .items_stretch()
        .gap(12.0)
        .child(el().w(2.0).radius(1.0).fill(edge))
        .child(col().grow(1.0).min_w(0.0).gap(4.0).children(lines))
}

/// The library of 3.x it was copied from.
fn origin(app: &App) -> Option<El> {
    let theme = &app.look.theme;
    let (from, made) = app.view.safe.origin.as_ref()?;
    let copied = app.dates.borrow().day(*made).unwrap_or_default();
    let path = text(from.display().to_string());
    let path = path.font(TextStyle { line_height: 16.5, ..mono(11.0) }).color(theme.muted).wrap_anywhere().min_w(0.0);
    let about = "Whatever you wrote in version 3 comes over each time WackChatter starts, and everything you did here \
                 stays. If something changed in both, both are kept. This does it now, and leaves the library as it is \
                 beside the new one until you delete it.";
    let sure = app.settings.safe.sure == Some(Sure::Renew);
    let button = if sure {
        solid("Click again to confirm", theme.accent, theme.accent_ink)
    } else {
        plain(Some(&icons::REFRESH), "Bring it up to date", theme)
    };
    let button = disarms(button, |app| app.settings.safe.sure = None)
        .key("renew")
        .on_press(|app: &mut App, _: &mut Tx| app.when_sure(Sure::Renew, |app| app.care(Care::Renew)));
    Some(
        group(app, Place::Origin, "From WackChatter 3", Some(format!("copied {copied}")))
            .child(path)
            .child(hint(about, theme))
            .child(row().w_full().child(button)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_said_as_3_x_says_it() {
        let all = [(512, "512 B"), (1536, "1.5 KB"), (11 << 20, "11 MB"), (177_524_736, "169 MB"), (3 << 30, "3.0 GB")];
        for (bytes, said) in all {
            assert_eq!(size(bytes), said);
        }
    }

    #[test]
    fn how_old_a_backup_is() {
        let said = |ago: i64| age(Some(1_000_000_000_000 - ago), 1_000_000_000_000);
        assert_eq!(age(None, 0), "No backup made from this app yet");
        let (hour, ends) = (60 * MINUTE, [(0, "just now"), (-5000, "just now"), (3 * MINUTE, "3 minutes ago")]);
        for (ago, end) in ends {
            assert_eq!(said(ago), format!("Backed up {end}"));
        }
        let ends = [(hour, "1 hour ago"), (5 * hour, "5 hours ago"), (DAY, "yesterday"), (9 * DAY, "9 days ago")];
        for (ago, end) in ends {
            assert_eq!(said(ago), format!("Backed up {end}"));
        }
        assert_eq!(said(90 * DAY), "Backed up 3 months ago");
    }
}
