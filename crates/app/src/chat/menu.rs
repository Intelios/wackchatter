//! What a right click on a message offers: the buttons under it, by name, and what a link or some
//! selected words have to offer themselves.

use std::sync::Arc;

use rune::{El, PointerPress, PopupItem, PopupMenu, SelectionMenuContext, Tx};
use wackchatter_engine::{Act, Row};
use wackchatter_story::prompt::Kind;

use super::Part;
use crate::app::App;

const COPY: &str = "copy message";
const EDIT: &str = "edit";
const REPLY: &str = "reply";
const TAKE: &str = "another";
const CONTINUE: &str = "continue";
const BRANCH: &str = "branch";
const HIDE: &str = "hide";
const DELETE: &str = "delete";

/// Offers it on the message's words, after what the words themselves have to offer.
pub fn on_words(words: El, said: &Row) -> El {
    let (about, picks) = (Arc::clone(&said.id), Arc::clone(&said.id));
    words.selection_menu(
        move |app: &App, _: &SelectionMenuContext, menu| offers(app, &about, menu.separator()),
        move |app: &mut App, picked, _: &SelectionMenuContext, tx| app.do_picked(&picks, picked, tx),
    )
}

/// The same everywhere around them.
pub fn on_the_rest(message: El, said: &Row) -> El {
    let id = Arc::clone(&said.id);
    message.on_secondary_press(move |app: &mut App, at: PointerPress, tx: &mut Tx| {
        let menu = offers(app, &id, PopupMenu::new());
        let id = Arc::clone(&id);
        tx.popup_menu(menu, at, move |app: &mut App, picked, tx| {
            if let Some(picked) = picked {
                app.do_picked(&id, picked, tx);
            }
        });
    })
}

fn offers(app: &App, message: &str, menu: PopupMenu) -> PopupMenu {
    let (Some(chat), Some((at, said))) = (&app.view.chat, app.row(message)) else { return menu };
    let last = at + 1 == chat.rows.len() && chat.live.is_none();
    let writes = chat.blocked.is_none() && chat.remembering.is_none();
    let mut menu = menu.item(PopupItem::new(COPY, "Copy Message")).item(PopupItem::new(EDIT, "Edit"));
    if last {
        menu = menu.separator();
        let again = if said.yours { "Get a Reply" } else { "Regenerate" };
        menu = menu.item(PopupItem::new(REPLY, again).enabled(writes));
        if !said.yours {
            menu = menu
                .item(PopupItem::new(TAKE, "Another Alternative").enabled(writes))
                .item(PopupItem::new(CONTINUE, "Continue").enabled(writes));
        }
    }
    let hide = if said.hidden.is_some() { "Show to the Model" } else { "Hide from the Prompt" };
    let delete = match said.swipes {
        many @ 2.. if !said.yours => format!("Delete All {many} Alternatives"),
        _ => "Delete This Message".into(),
    };
    // There is no way back from it, so it is never where a click could land by accident.
    let delete = PopupMenu::new().item(PopupItem::new(DELETE, delete).destructive(true));
    menu.separator()
        .item(PopupItem::new(BRANCH, "Branch from Here"))
        .item(PopupItem::new(HIDE, hide))
        .separator()
        .submenu("Delete", delete)
}

impl App {
    fn do_picked(&mut self, message: &Arc<str>, picked: &str, tx: &mut Tx) {
        let Some((at, said)) = self.row(message) else { return };
        let (words, hidden) = (Arc::clone(&said.text), said.hidden.is_none());
        let id = Arc::clone(message);
        match picked {
            COPY => self.copy(&words, tx),
            EDIT => self.edit(message, Part::Words, tx),
            REPLY => self.write(Kind::Regenerate),
            TAKE => self.write(Kind::Swipe),
            CONTINUE => self.write(Kind::Continue),
            BRANCH => self.act(Act::Branch(id)),
            HIDE => self.act(Act::Hide { from: at, to: at, hidden }),
            DELETE => self.act(Act::Remove(id)),
            _ => {}
        }
    }
}
