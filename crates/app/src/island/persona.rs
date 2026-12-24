//! The island opened on who you are.

use rune::{El, Tx};
use wackchatter_engine::{Act, Command, Somebody, by_use};

use super::options::{face_of, feet, foot, head, hovers, list, note, option, pill, sign, tick};
use super::pane;
use crate::app::App;
use crate::icons;
use crate::margin::Tool;

impl App {
    /// The persona you are here: the chat's, or whichever the next one begins with.
    pub fn somebody(&self) -> Option<&Somebody> {
        let desk = &self.view.desk;
        let id = match &self.view.chat {
            Some(chat) => chat.you.as_deref(),
            // One that was deleted may still be written down.
            None => desk.persona.as_deref(),
        }?;
        desk.personas.iter().find(|one| *one.id == *id)
    }

    pub fn you(&self) -> Option<&str> {
        self.somebody().map(|you| &*you.id)
    }

    /// Writes as somebody from here on, in this chat and in whatever comes after it.
    pub fn play_as(&self, persona: Option<String>) {
        match &self.view.chat {
            Some(_) => self.act(Act::PlayAs(persona)),
            None => self.send(Command::PlayAs(persona)),
        }
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let (desk, you) = (&app.view.desk, app.you());
    let pick = |option: El, id: Option<String>, here: bool| {
        let pick = move |app: &mut App, _: &mut Tx| {
            app.popup = None;
            // Being who you are already would only write the chat down again.
            if !here {
                app.play_as(id.clone());
            }
        };
        hovers(option).checked(here).on_press(pick)
    };
    let personas = by_use(&desk.personas, &desk.recent).into_iter().map(|one| {
        let (here, title) = (you == Some(&*one.id), one.title());
        let option = option(face_of(&one.who, true, theme), &title, &one.intro, here.then(|| tick(theme)), theme);
        pick(option.key(format!("persona {}", one.id)).label(title), Some(one.id.to_string()), here)
    });
    let nobody = option(sign(&icons::CLOSE, theme), "No persona", "", you.is_none().then(|| tick(theme)), theme);
    let nobody = pick(nobody.key("persona").label_static("No persona"), None, you.is_none());
    let manage = pill(&icons::PERSONA, "Manage personas", theme).on_press(|app: &mut App, tx: &mut Tx| {
        app.popup = None;
        app.open_tool(Some(Tool::Personas), tx);
    });
    pane(440.0)
        .child(head("You are", Some(note("Each chat remembers who you were", theme)), theme))
        .child(list(300.0).children(personas).child(nobody))
        .child(feet([foot("Variants and editing live in Personas.", theme), manage]))
}
