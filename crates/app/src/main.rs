//! WackChatter 4: the window. What goes on behind it is `wackchatter-engine`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod arena;
mod backdrop;
mod brands;
mod characters;
mod chat;
mod choice;
mod cocreator;
mod colors;
mod controls;
mod dates;
mod dots;
mod drops;
mod faces;
mod find;
mod fonts;
mod frame;
mod home;
mod icons;
mod inspect;
mod island;
mod line;
mod links;
mod lorebooks;
mod margin;
mod memory;
mod menu;
mod menus;
mod personas;
mod popup;
mod preset;
mod reader;
#[cfg(any(debug_assertions, test))]
mod scenes;
mod settings;
mod spelling;
mod studio;
#[cfg(test)]
mod tests;
mod theme;
mod ways;
mod zoom;

use std::time::Duration;

use rune::{AppSpec, Chrome, Cursor, Cx, El, FontSmoothing, col, el};
use wackchatter_engine::{Folders, Outside};
use wackchatter_library::{Library, Whereabouts};

use crate::app::App;
use crate::find::Area;
use crate::margin::glides;

const APP_ID: &str = "com.intelios.wackchatter";

/// Rune's own flags for drawing without a window, which a release doesn't have. Those runs draw
/// made-up chats, never a library.
const HEADLESS: &[&str] = &["snap", "tree", "script", "list-scenes", "strip", "video", "trace", "html", "list-windows"];

fn is_headless(args: impl IntoIterator<Item = String>) -> bool {
    cfg!(debug_assertions)
        && args.into_iter().take_while(|arg| arg != "--").any(|arg| {
            let flag = arg.split('=').next().unwrap_or("");
            let flag = flag.strip_prefix("--rune-").or_else(|| flag.strip_prefix("--"));
            flag.is_some_and(|flag| HEADLESS.contains(&flag))
        })
}

fn main() {
    rune::set_app_id(APP_ID);
    rune::url_schemes([wackchatter_engine::links::SCHEME]);
    let headless = is_headless(std::env::args().skip(1));
    if !headless && !rune::single_instance(APP_ID) {
        return;
    }
    rune::prewarm_gpu();
    if !headless && !bundled() {
        // An icon is nothing to fail over.
        let _ = rune::set_app_icon(include_bytes!("../assets/icon.icns"));
    }

    let mut spec = spec();
    if !headless {
        spec.setup = Some(|app, wake| {
            let outside = Outside { early: true, ..Outside::default() };
            let place = Whereabouts::find();
            let root = place.as_ref().map(Whereabouts::root);
            let (cache, usage, older) = (Library::cache_root(), Library::usage_root(), Library::from_3x());
            let folders = Folders { cache, usage, place, older, outside };
            app.frame = frame::left();
            app.start(root, folders, wake);
        });
    }
    let mut window = window(spec);
    if !headless && let Some(left) = frame::left() {
        window = window.window_placement(left);
    }
    window
        .on_placement(|app, placement, _| {
            app.frame = frame::now(app.frame, placement);
            false
        })
        // A picture taken without a window waits for all of it.
        .settle_ready(Duration::from_secs(5), |app| !app.is_busy())
        .chrome(Chrome { drag_regions: true, traffic_lights: Some(LIGHTS), ..Chrome::DEFAULT })
        .run();
}

/// How much of the window's top is its title bar, though nothing is drawn there.
const BAR: f32 = 48.0;
/// The strip a page's scroll bar is in. It begins at the very top of the window, where somebody has to get hold of it.
const SCROLLS: f32 = 12.0;
/// Where the Mac's own buttons begin: in the middle of that, and as far in as they are down.
const LIGHTS: (f32, f32) = ((BAR - Chrome::TRAFFIC_LIGHT) / 2.0, (BAR - Chrome::TRAFFIC_LIGHT) / 2.0);

/// The top of the window, or of something that lies over it. It moves the window, and a double click there
/// fills the screen with it, as in every app on a Mac. Buttons in front of it are still buttons, also for VoiceOver,
/// which would find this first if it knew of it.
pub fn bar() -> El {
    bar_between(0.0, 0.0)
}

/// The same, so far from the left and from the right.
fn bar_between(left: f32, right: f32) -> El {
    el().key("title bar")
        .pin(Some(left), Some(0.0), Some(right), None)
        .h(BAR)
        .window_drag()
        .cursor(Cursor::Default)
        .a11y_hidden()
}

/// Whether this is the app to double-click, which has its icon from its folder. A Mac shapes that one itself.
fn bundled() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.parent().is_some_and(|folder| folder.ends_with("Contents/MacOS")))
}

/// How the window is drawn, on a screen or for a picture.
fn window(spec: AppSpec<App>) -> rune::App<App> {
    menus::add(wired(spec.with_init(App::new)))
        // Colours were picked in a browser, which mixes them this way.
        .srgb_blend(true)
        // And it drew letters as they are, where a Mac makes them a little heavier.
        .font_smoothing(FontSmoothing::Off)
        .compositor(backdrop::Room::default())
        // The light under the composer breathes for as long as the window is in front. For the
        // memory of one more picture of the window, only that part of it is drawn each time.
        .retain_large_damage(true)
        .on_open_url(App::follow_link)
}

/// What the window leaves to the app, in tests as well.
fn wired(app: rune::App<App>) -> rune::App<App> {
    menu::ours(ending(app))
}

/// What has to be done before the app is gone: a Mac ends it without another word.
fn ending(app: rune::App<App>) -> rune::App<App> {
    app.on_quit(|app, _| {
        if let Some(placement) = &app.frame {
            frame::leave(placement);
        }
        app.stop();
    })
}

fn spec() -> AppSpec<App> {
    let mut spec = AppSpec::without_init("WackChatter", (1280.0, 860.0), view);
    spec.min_size = Some((760.0, 520.0));
    spec.fonts = fonts::FONTS;
    spec.families = fonts::FAMILIES;
    // Rune draws them only in a build that has them.
    #[cfg(any(debug_assertions, test))]
    {
        spec.scenes = scenes::SCENES;
    }
    spec.poll = Some(|app, _, tx| app.poll(tx));
    spec.on_key = Some(App::key);
    spec
}

fn view(app: &App, cx: &mut Cx<App>) -> El {
    // Before anything asks how large the window is.
    app.enlarge(cx);
    app.note(cx);
    app.look_again();
    app.spelling.begin();
    cx.foreground(app.look.theme.text);
    cx.press_cursor(Cursor::Pointer);
    cx.focus_ring(2.0, 2.0, app.look.theme.accent);
    // The keyboard gets to every button, and a press on one doesn't take the caret from where somebody writes.
    cx.web_focus();
    cx.keyboard_focus_only();
    // Once what had the keyboard is gone nothing has it, or it would be some button far from there.
    cx.no_focus_rescue();
    cx.help_look(popup::help(&app.look.theme));
    let (left, room) = app.margin.room(cx.window_width());
    let page = col().w(room).ml(left).h_full();
    let page = match &app.view.chat {
        Some(chat) => {
            let messages = glides(chat::view(app, chat, cx), &app.margin.messages);
            app.margin.lands(page.child(messages).child(glides(line::view(app, chat, cx), &app.margin.line)))
        }
        None if app.is_in_arena() => page.child(app.marks(Area::Arena, arena::view(app, cx))),
        None if app.is_creating() => page.child(cocreator::view(app, cx)),
        None if app.is_crafting() => page.child(app.marks(Area::Studio, studio::view(app, cx))),
        None => page.child(home::view(app, cx)),
    };
    // Whatever comes and goes before it, it stays the same page, and isn't laid out and faded in anew.
    let page = page.key("page");
    // The island and the margin come before the chat and are painted over it. A screen reader then reads the window
    // from the top, and macOS, which takes the first thing it finds under the pointer, finds the island and not the
    // chat behind it. A menu can't do the same: it is laid out with what it hangs from, so it has to come later.
    let open = matches!(app.popup, Some(popup::Popup::Island(_)));
    let under_island = open.then(|| popup::beneath(app)).flatten();
    let menus = chat::more(app).into_iter().chain(line::over(app, cx)).chain(preset::over(app, cx));
    let size = [cx.window_width(), cx.window_height()];
    let menus = menus.chain(reader::over(app, size[1])).chain(chat::notes::over(app, size));
    let menus = menus
        .chain(cocreator::over(app, size[1]))
        .chain(studio::over(app))
        .chain(characters::over(app))
        .chain(personas::over(app))
        .chain(colors::over(app))
        .chain(arena::over(app));
    let menus = app.marks_all(Area::Sheet, menus.collect());
    // It says how much was found, and so it comes after everything that is looked through.
    let margin = margin::view(app, cx);
    // Whoever looks for something in what is open over the page does that from there.
    let above = if app.looks_through_sheet() { 5 } else { 3 };
    drops::takes(el().w_full().h_full())
        .child(backdrop::view(app, cx).key("backdrop"))
        .children(menu::view(app, cx).into_iter().flatten().map(|part| part.paint_order(7)))
        .children(backdrop::weather(app, false))
        // Whatever stands beside the page has a bar of its own.
        .child(bar_between(left, cx.window_width() - left - room + SCROLLS).paint_order(1))
        .children(ways::view(app))
        .children(arena::ways(app))
        .child(app.margin.lands(island::view(app, cx)).key("island").paint_order(above))
        .children(margin.map(|margin| margin.paint_order(1)))
        .child(page)
        .children(backdrop::weather(app, true))
        .child(backdrop::wash().key("wash"))
        .children(under_island.map(|el| el.key("under the island").paint_order(2)))
        .children(menus.into_iter().map(|menu| menu.paint_order(4)))
        .children(choice::view(app, cx).into_iter().map(|list| list.paint_order(5)))
        .children(drops::view(app).map(|over| over.paint_order(6)))
}
