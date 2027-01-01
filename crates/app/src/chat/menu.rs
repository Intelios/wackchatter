//! What a right click on a message offers: the buttons under it, and what a link or some selected words have to offer
//! themselves.

use std::sync::Arc;

use rune::{El, PointerPress, PopupItem, PopupMenu, SelectionMenuContext, Tx};
use wackchatter_engine::{Act, Row};
use wackchatter_story::prompt::Kind;

use super::Part;
use crate::app::App;
use crate::menu::{COPY, COPY_ALL, quick};

const EDIT: &str = "edit";
const REPLY: &str = "reply";
const TAKE: &str = "another";
const CONTINUE: &str = "continue";
const BRANCH: &str = "branch";
/// The same button, whichever of them it is.
const HIDE: [&str; 2] = ["hide", "show"];
const DELETE: &str = "delete";

/// Offers it on the message's words, after what a link among them has to offer.
pub fn on_words(words: El, said: &Row) -> El {
    let (about, picks) = (Arc::clone(&said.id), Arc::clone(&said.id));
    words.selection_menu(
        move |app: &App, words: &SelectionMenuContext, menu| {
            app.menu.is_about(!words.text().is_empty());
            let link = ["open-link", "copy-link"].into_iter().filter_map(|id| menu.find(id).cloned());
            offers(app, &about, PopupMenu::new().items(link))
        },
        move |app: &mut App, picked, _: &SelectionMenuContext, tx| app.do_picked(&picks, picked, tx),
    )
}

/// The same everywhere around them.
pub fn on_the_rest(message: El, said: &Row) -> El {
    let id = Arc::clone(&said.id);
    message.on_secondary_press(move |app: &mut App, at: PointerPress, tx: &mut Tx| {
        let words = app.selected_in(&id, tx);
        app.menu.is_about(words.is_some());
        let menu = offers(app, &id, PopupMenu::new());
        let id = Arc::clone(&id);
        tx.popup_menu(menu, at, move |app: &mut App, picked, tx| match (picked, words) {
            (Some(COPY), Some(words)) => tx.copy(words),
            (Some(picked), _) => app.do_picked(&id, picked, tx),
            (None, _) => {}
        });
    })
}

/// What is done most goes in the strip, where Copy and Edit are always first.
fn offers(app: &App, message: &str, menu: PopupMenu) -> PopupMenu {
    let (Some(chat), Some((at, said))) = (&app.view.chat, app.row(message)) else { return menu };
    let last = at + 1 == chat.rows.len() && chat.live.is_none();
    let writes = chat.blocked.is_none() && chat.remembering.is_none();
    let hidden = usize::from(said.hidden.is_some());
    let menu = menu.separator().item(quick(COPY, "Copy")).item(quick(EDIT, "Edit"));
    let all = PopupItem::new(COPY_ALL, "Copy message");
    let hide = PopupItem::new(HIDE[hidden], ["Hide from the prompt", "Show to the model"][hidden]);
    let branch = PopupItem::new(BRANCH, "Branch from here");
    let menu = match (last, said.yours) {
        (true, false) => menu
            .item(quick(REPLY, "Redo").enabled(writes))
            .item(quick(CONTINUE, "Continue").enabled(writes))
            .separator()
            .item(all)
            .item(PopupItem::new(TAKE, "Another alternative").enabled(writes))
            .items([branch, hide]),
        (true, true) => {
            let menu = menu.item(quick(REPLY, "Reply").enabled(writes)).item(quick(BRANCH, "Branch"));
            menu.separator().items([all, hide])
        }
        (false, _) => {
            let menu = menu.item(quick(BRANCH, "Branch")).item(quick(HIDE[hidden], ["Hide", "Show"][hidden]));
            menu.separator().item(all)
        }
    };
    let delete = match said.swipes {
        many @ 2.. if !said.yours => format!("Delete all {many} alternatives"),
        _ => "Delete message".into(),
    };
    menu.separator().item(PopupItem::new(DELETE, delete).destructive(true))
}

impl App {
    /// The words somebody selected, if any of them are in this message.
    fn selected_in(&self, message: &str, tx: &Tx) -> Option<String> {
        let selected = tx.virtual_document_selection()?;
        let mut rows = selected.start().row_index()..=selected.end().row_index();
        rows.find(|row| self.plan.at(*row).is_some_and(|(said, _)| *said.id == *message))?;
        tx.text_selection().map(|words| words.text().to_owned()).filter(|words| !words.is_empty())
    }

    /// Opens it at this message, as a right click here does.
    #[cfg(any(debug_assertions, test))]
    pub fn show_message_menu(&mut self, message: &str, at: [f32; 2]) {
        self.menu.is_about(false);
        let offers = offers(self, message, PopupMenu::new());
        self.menu.show(at, offers);
    }

    fn do_picked(&mut self, message: &Arc<str>, picked: &str, tx: &mut Tx) {
        let Some((at, said)) = self.row(message) else { return };
        let (words, hidden) = (Arc::clone(&said.text), said.hidden.is_none());
        let id = Arc::clone(message);
        match picked {
            COPY_ALL => self.copy(&words, tx),
            EDIT => self.edit(message, Part::Words, tx),
            REPLY => self.write(Kind::Regenerate),
            TAKE => self.write(Kind::Swipe),
            CONTINUE => self.write(Kind::Continue),
            BRANCH => self.act(Act::Branch(id)),
            _ if HIDE.contains(&picked) => self.act(Act::Hide { from: at, to: at, hidden }),
            DELETE => self.act(Act::Remove(id)),
            _ => {}
        }
    }
}
