//! What is offered while somebody types: macros after `{{`, and in the composer the commands after a
//! slash. Return and Tab take the one that is lit, the arrows go from one to the next, and Escape
//! closes the list until something else is typed.

use rune::{
    Align, Anim, Cursor, Curve, Easing, Effect, El, Key, KeyEvent, ScrollSpec, Side, TextEdit, TextStyle, Transition,
    Tx, Vec2, col, row, text,
};
use wackchatter_story::commands::{Suggestions, suggest};
use wackchatter_story::macros::catalog::{Unfinished, finish, unfinished};

use crate::app::App;
use crate::popup::shadow;
use crate::theme::{GLIDE, Theme, body, mono};

/// The list one field has, open or not.
#[derive(Clone, Debug, Default)]
pub struct Offers {
    /// Which of them is lit.
    lit: usize,
    /// Nobody wants to see these now.
    macros_shut: bool,
    commands_shut: bool,
}

/// What there is to pick from.
#[derive(Debug)]
pub enum Offer {
    Macros(Unfinished),
    /// All of them can be read, and only taken while the name isn't finished.
    Commands(Suggestions),
}

impl Offer {
    /// How many can be taken.
    fn count(&self) -> usize {
        match self {
            Self::Macros(unfinished) => unfinished.entries.len(),
            Self::Commands(commands) if commands.unfinished => commands.helps.len(),
            Self::Commands(_) => 0,
        }
    }
}

impl Offers {
    /// What is offered for this text, if anything is. Only the composer has commands.
    pub fn open(&self, edit: &TextEdit, commands: bool) -> Option<Offer> {
        if !self.macros_shut
            && let Some(unfinished) = unfinished(&edit.text, edit.range().0)
            && !unfinished.entries.is_empty()
        {
            return Some(Offer::Macros(unfinished));
        }
        let commands = suggest(&edit.text).filter(|_| commands && !self.commands_shut)?;
        (!commands.helps.is_empty()).then_some(Offer::Commands(commands))
    }

    /// Something was typed.
    pub fn typed(&mut self) {
        *self = Self::default();
    }

    /// The caret went elsewhere.
    pub fn moved(&mut self) {
        (self.macros_shut, self.lit) = (false, 0);
    }

    /// Something else was put in the field. Nobody is in the middle of a macro there, but if it is a
    /// command, how it goes is worth knowing.
    pub fn replaced(&mut self) {
        *self = Self { macros_shut: true, ..Self::default() };
    }

    pub fn shut(&mut self) {
        (self.macros_shut, self.commands_shut) = (true, true);
    }

    /// What a key does to the list, and whether it did anything.
    pub fn key(&mut self, edit: &mut TextEdit, commands: bool, event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(offer) = self.open(edit, commands) else { return false };
        let count = offer.count();
        let lit = self.lit.min(count.saturating_sub(1));
        match event.key {
            Key::Escape => {
                match offer {
                    Offer::Macros(_) => self.macros_shut = true,
                    Offer::Commands(_) => self.commands_shut = true,
                }
                self.lit = 0;
            }
            _ if count == 0 => return false,
            Key::Enter | Key::Tab if !event.mods.shift => self.take(edit, offer, lit),
            Key::Down => self.light((lit + 1) % count, tx),
            Key::Up => self.light((lit + count - 1) % count, tx),
            _ => return false,
        }
        true
    }

    fn light(&mut self, lit: usize, tx: &mut Tx) {
        self.lit = lit;
        tx.scroll_into_view(name(lit));
    }

    /// Puts one of them into the text.
    fn take(&mut self, edit: &mut TextEdit, offer: Offer, n: usize) {
        match offer {
            Offer::Macros(Unfinished { range, entries }) => {
                let Some(entry) = entries.get(n) else { return };
                let (text, caret) = finish(&edit.text, range.clone(), entry);
                // Only what is new is put in, so that undoing takes only that away.
                let kept = edit.text.len() - range.end;
                edit.set_selection(range.start, range.end);
                edit.insert(&text[range.start..text.len() - kept]);
                edit.set_caret(caret);
            }
            Offer::Commands(commands) => {
                let Some(help) = commands.helps.get(n) else { return };
                edit.set_selection(0, edit.text.len());
                edit.insert(&format!("/{} ", help.name));
            }
        }
        self.typed();
    }

    /// Takes the one somebody pressed.
    pub fn press(&mut self, edit: &mut TextEdit, commands: bool, n: usize) {
        if let Some(offer) = self.open(edit, commands).filter(|offer| n < offer.count()) {
            self.take(edit, offer, n);
        }
    }

    /// The list, beside the field with this key and as wide as that: over the composer, which has no
    /// room under it, and under any other. `take` is told which one was pressed.
    pub fn view(
        &self,
        offer: &Offer,
        field: &str,
        [width, tall]: [f32; 2],
        theme: &Theme,
        take: impl Fn(&mut App, usize, &mut Tx) + Clone + 'static,
    ) -> El {
        let (side, gap) = if field == super::PLACE { (Side::Top, 8.0) } else { (Side::Bottom, 4.0) };
        let (count, lit) = (offer.count(), self.lit);
        let lit = |n: usize| n == lit.min(count.saturating_sub(1)) && count > 0;
        let choice = |n: usize| {
            let take = take.clone();
            let choice = row().w_full().key(name(n)).role("option").checked(lit(n));
            choice.cursor(Cursor::Pointer).on_press(move |app: &mut App, tx: &mut Tx| take(app, n, tx))
        };
        // A press on it leaves the caret where it is.
        let list =
            col().key("offers").role("listbox").keeps_text_selection().scroll(ScrollSpec { stick_bottom: false });
        match offer {
            Offer::Macros(unfinished) => {
                let choices = unfinished.entries.iter().enumerate().map(|(n, entry)| {
                    choice(n)
                        .items_baseline()
                        .gap(8.0)
                        .px(12.0)
                        .py(8.0)
                        .radius(4.0)
                        .fill(if lit(n) { theme.accent_soft } else { rune::Color::TRANSPARENT })
                        .hover_fill(if lit(n) { theme.accent_soft } else { theme.hover })
                        .hover_motion(Anim::INSTANT, Anim::INSTANT)
                        .child(text(entry.usage).font(mono(13.0)).color(theme.accent).nowrap())
                        .child(
                            text(entry.about)
                                .font(body(13.0, 400.0))
                                .color(theme.muted)
                                .truncate()
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .child(text(entry.group.name()).font(body(11.0, 400.0)).color(theme.faint).nowrap())
                });
                list.label_static("Macros")
                    .w(width)
                    .max_h(f32::min(0.4 * tall, 420.0))
                    .padding(5.0)
                    .radius(8.0)
                    .fill(theme.solid)
                    .border(1.0, theme.line)
                    .box_shadow(shadow())
                    .children(choices)
                    .anchored_fit(field, side, Align::Start, gap)
                    .transition(Transition { insertion: Effect::opacity(0.0), ..Transition::none() })
                    .transition_motion(Anim::new(Curve::tween(0.26, GLIDE)), Anim::INSTANT)
            }
            Offer::Commands(commands) => {
                let width = width.min(460.0);
                let choices = commands.helps.iter().enumerate().map(|(n, help)| {
                    let usage = TextStyle { line_height: 17.25, ..mono(11.5) };
                    let about = col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(help.about).font(body(13.0, 400.0)).color(theme.soft).wrap())
                        .child(text(help.usage).font(usage).color(theme.faint).wrap());
                    choice(n)
                        .gap(12.0)
                        .px(10.0)
                        .py(8.0)
                        .radius(12.0)
                        .fill(if lit(n) { theme.hover } else { rune::Color::TRANSPARENT })
                        .hover_fill(theme.hover)
                        .hover_motion(Anim::INSTANT, Anim::INSTANT)
                        .child(text(format!("/{}", help.name)).font(mono(13.0)).color(theme.accent).nowrap())
                        .child(about)
                });
                let from = Effect { offset: Vec2::new(0.0, 6.0), scale: 0.92, ..Effect::opacity(0.0) };
                list.label_static("Slash commands")
                    .w(width)
                    .max_h(320.0)
                    .gap(2.0)
                    .padding(7.0)
                    .radius(18.0)
                    .fill(theme.solid)
                    .border(1.0, theme.line_strong)
                    .box_shadow(shadow())
                    .children(choices)
                    .anchored_fit(field, Side::Top, Align::Start, 14.0)
                    .origin(20.0 / width, 1.0)
                    .transition(Transition { insertion: from, ..Transition::none() })
                    .transition_motion(
                        Anim::new(Curve::tween(0.35, GLIDE)),
                        Anim::new(Curve::tween(0.0, Easing::LINEAR)),
                    )
            }
        }
    }
}

/// What one of them is called on the page.
fn name(n: usize) -> String {
    format!("offer {n}")
}

#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;

    fn typed(text: &str) -> (Offers, TextEdit) {
        let mut edit = TextEdit::new(text);
        edit.set_caret(text.len());
        (Offers::default(), edit)
    }

    fn press(offers: &mut Offers, edit: &mut TextEdit, key: Key) -> bool {
        offers.key(edit, true, &KeyEvent { key, mods: Mods::default() }, &mut Tx::default())
    }

    #[test]
    fn a_command_is_finished_and_then_only_explained() {
        let (mut offers, mut edit) = typed("/r");
        // rename, reload, roll
        assert!(press(&mut offers, &mut edit, Key::Up), "round to the last");
        assert!(press(&mut offers, &mut edit, Key::Enter));
        assert_eq!(&*edit.text, "/roll ");
        assert!(matches!(offers.open(&edit, true), Some(Offer::Commands(commands)) if commands.helps.len() == 1));
        // Return is for sending it now, and the arrows are the caret's.
        assert!(!press(&mut offers, &mut edit, Key::Enter));
        assert!(!press(&mut offers, &mut edit, Key::Up));
        assert!(press(&mut offers, &mut edit, Key::Escape));
        assert!(offers.open(&edit, true).is_none());
        offers.typed();
        assert!(offers.open(&edit, true).is_some());
        assert!(offers.open(&edit, false).is_none(), "other fields have no commands");
    }

    #[test]
    fn a_macro_is_put_where_the_caret_is_and_comes_before_commands() {
        let (mut offers, mut edit) = typed("/impersonate as {{cha");
        assert!(matches!(offers.open(&edit, true), Some(Offer::Macros(_))));
        assert!(press(&mut offers, &mut edit, Key::Escape));
        assert!(matches!(offers.open(&edit, true), Some(Offer::Commands(_))), "one press closes one list");
        offers.moved();
        assert!(press(&mut offers, &mut edit, Key::Tab));
        assert_eq!(&*edit.text, "/impersonate as {{char}}");
        assert_eq!(edit.range(), (edit.text.len(), edit.text.len()));
        offers.shut();
        assert!(offers.open(&edit, true).is_none());
    }
}
