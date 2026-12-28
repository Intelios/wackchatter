//! The menu bar: what is in every Mac app, and the few things here that have a key of their own.

use rune::{MenuItem, Shortcut, Tx};
use wackchatter_engine::Command;
use wackchatter_engine::cocreator::Kind;

use crate::app::App;
use crate::margin::Tool;

/// Adds them to what Rune has there by itself.
pub fn add(app: rune::App<App>) -> rune::App<App> {
    items().into_iter().fold(app, rune::App::menu_item)
}

fn items() -> Vec<MenuItem<App>> {
    fn item(name: &str, key: &str, does: fn(&mut App, &mut Tx)) -> MenuItem<App> {
        let item = MenuItem::new(name, does).id(name);
        match key.parse::<Shortcut>() {
            Ok(key) => item.key_equivalent(key),
            Err(_) => item,
        }
    }
    vec![
        item("Settings…", "cmd+comma", |app, tx| app.open_tool(Some(Tool::Settings), tx)),
        item("New Chat", "cmd+n", App::new_chat).menu("File"),
        item("Save", "cmd+s", |app, _| app.save_what_is_open()).menu("File"),
        item("Home", "cmd+shift+h", App::go_home).menu("File"),
        item("Search Everything…", "cmd+k", |app, tx| app.turn_search(tx)).menu("File"),
        MenuItem::separator().menu("File"),
        item("Character Co-Creator", "", |app, tx| app.list_sessions(Some(Kind::Card), tx)).menu("File"),
        item("Preset Co-Creator", "", |app, tx| app.list_sessions(Some(Kind::Preset), tx)).menu("File"),
        item("Studio", "", |app, tx| app.come_to_studio(None, tx)).menu("File"),
        item("Arena", "", App::come_to_arena).menu("File"),
        MenuItem::separator().menu("File"),
        item("Import Chat…", "", App::import_here).menu("File"),
        item("Export Chat…", "", App::export_here).menu("File"),
        MenuItem::separator().menu("File"),
        item("Back Up Library…", "", |app, tx| app.make_backup(tx)).menu("File"),
        MenuItem::separator().menu("Edit"),
        item("Find in Chat…", "cmd+f", App::find_in_chat).menu("Edit"),
        item("Find Next", "cmd+g", |app, tx| app.find_next(true, tx)).menu("Edit"),
        item("Find Previous", "cmd+shift+g", |app, tx| app.find_next(false, tx)).menu("Edit"),
        item("Actual Size", "cmd+0", |app, tx| app.zoom_by(0, tx)).menu("View"),
        item("Zoom In", "cmd+plus", |app, tx| app.zoom_by(1, tx)).menu("View"),
        item("Zoom Out", "cmd+minus", |app, tx| app.zoom_by(-1, tx)).menu("View"),
    ]
}

impl App {
    /// Starts over with whoever is on screen, or asks with whom.
    fn new_chat(&mut self, tx: &mut Tx) {
        match &self.view.chat {
            Some(chat) => {
                let card = chat.card.to_string();
                self.popup = None;
                self.send(Command::NewChat(card));
            }
            None => self.search(tx),
        }
    }
}
