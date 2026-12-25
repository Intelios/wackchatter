//! A draft going into the library: into what it came from, or as something new.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use rune_image::{ImageLimits, encode_png_rgba8, raster_rgba_contain};
use serde_json::{Value, json};
use wackchatter_library::{self as library, png};
use wackchatter_story::card::Card;
use wackchatter_story::draft::{Clash, Draft, Side};
use wackchatter_story::js;
use wackchatter_story::preset::Preset;

use super::Service;
use crate::cocreator::Kind;
use crate::portrait;

/// The folder new characters are put into, as in 3.x.
pub(super) const DRAFTS: &str = "Drafts";
/// The picture on a card, among what somebody has to choose between.
const FACE: &str = "portrait";
/// How large a portrait is kept, at most.
const HIGHEST: u32 = 1_536;

/// What was saved, and where.
struct Stored {
    file: String,
    /// The draft as it is there now.
    draft: Draft,
    names: BTreeMap<String, String>,
}

impl Service {
    /// Puts a session's draft into the library. What was changed there since stays, and where both
    /// changed the same, somebody has to choose first: that is in the session then, and nothing is
    /// saved. `new` for something of its own, under that name for a preset.
    pub(super) fn put_away(
        &mut self,
        at: usize,
        choices: &HashMap<String, Side>,
        new: Option<&str>,
    ) -> library::Result<Result<(), String>> {
        let kind = self.sittings[at].kind();
        let stored = match kind {
            Kind::Card => self.store_card(at, choices, new.is_some())?,
            Kind::Preset => self.store_preset(at, choices, new)?,
        };
        let Stored { file, draft, names } = match stored {
            Err(why) => return Ok(Err(why)),
            // There is something to choose.
            Ok(None) => return Ok(Ok(())),
            Ok(Some(stored)) => stored,
        };
        let sitting = &mut self.sittings[at];
        sitting.clashes.clear();
        let noted = sitting.note_saved(&file, draft, names);
        match kind {
            Kind::Card => {
                self.sittings[at].forget_face()?;
                let Some(stock) = &mut self.stock else { return Ok(noted) };
                stock.meet_everybody(&self.portraits)?;
                self.fetch_faces();
                for at in 0..self.open.len() {
                    if self.open[at].chat.character == file {
                        self.read_again(at);
                        self.open[at].hear();
                    }
                }
                self.show_people();
            }
            Kind::Preset => {
                self.presets_changed()?;
                self.catch_up()?;
            }
        }
        Ok(noted)
    }

    fn store_card(
        &mut self,
        at: usize,
        choices: &HashMap<String, Side>,
        new: bool,
    ) -> library::Result<Result<Option<Stored>, String>> {
        let Some(stock) = &self.stock else { return Ok(Err("There is no library open.".into())) };
        let library = &stock.shelf.library;
        let sitting = &mut self.sittings[at];
        let (draft, base, names, file, over) = sitting.to_save();
        let face = sitting.face();
        let mut face = match &face {
            Some(path) => {
                Some(std::fs::read(path).map_err(|error| library::Error::File { path: path.clone(), error })?)
            }
            None => None,
        };
        let there = match &file {
            Some(file) => library.character(file)?,
            None => None,
        };
        // What the file calls an entry, by what it is called here.
        let filed: HashMap<&str, &str> = names.iter().map(|(there, here)| (&**here, &**there)).collect();
        let unnamed =
            |draft: &Draft| draft.renamed("entries", "entry", |id| filed.get(id).copied().unwrap_or(id).to_owned());
        let (character, merged) = match there {
            Some(character) if !new => {
                let there = base.named_alike(&Draft::of_card(&character.card), &names);
                let (merged, mut clashes) = draft.merged(&base, &there, choices);
                let theirs = std::fs::read(&character.file.path).ok().map(|bytes| png::fingerprint(&bytes));
                if face.is_some() && over.is_some() && over != theirs {
                    match choices.get(FACE) {
                        Some(Side::Here) => {}
                        Some(Side::There) => face = None,
                        None => clashes.push(Clash {
                            place: FACE.into(),
                            here: json!(sitting.face()),
                            there: json!(character.file.path),
                        }),
                    }
                }
                if !clashes.is_empty() {
                    sitting.clashes = clashes;
                    return Ok(Ok(None));
                }
                let card = unnamed(&merged).onto_card(&character.card);
                (library.save_character(&character, &card, face.as_deref())?, merged)
            }
            None if !new && file.is_some() => {
                sitting.lose_file();
                return Ok(Err("This character isn't in your library any more. You can save it as a new one.".into()));
            }
            // A copy keeps whatever else is on the card it came from, and its picture.
            of => {
                let card = of.as_ref().map_or_else(Card::blank, |character| character.card.clone());
                if let Some(of) = of.filter(|_| face.is_none()) {
                    face = std::fs::read(&of.file.path).ok();
                }
                let mut draft = draft;
                if js::trim(draft.text("name")).is_empty() {
                    draft.insist(&wackchatter_story::draft::Change {
                        place: "name".into(),
                        before: draft.get("name").clone(),
                        after: super::sessions::NAMELESS.into(),
                    });
                }
                let card = unnamed(&draft).onto_card(&card);
                (library.add_character(&card, face.as_deref(), DRAFTS)?, draft)
            }
        };
        // New entries were given a number, in the order they stand.
        let written = Draft::of_card(&character.card);
        let (here, there) = (merged.list("entries"), written.list("entries"));
        let pairs = there.iter().zip(&here).filter(|(there, here)| there != here && here.len() * there.len() > 0);
        let names = pairs.map(|(there, here)| ((*there).to_owned(), (*here).to_owned())).collect();
        Ok(Ok(Some(Stored { file: character.file.avatar, draft: merged, names })))
    }

    fn store_preset(
        &mut self,
        at: usize,
        choices: &HashMap<String, Side>,
        new: Option<&str>,
    ) -> library::Result<Result<Option<Stored>, String>> {
        let Some(stock) = &self.stock else { return Ok(Err("There is no library open.".into())) };
        let library = &stock.shelf.library;
        let sitting = &mut self.sittings[at];
        let (draft, base, names, file, _) = sitting.to_save();
        let there = match &file {
            Some(file) => library.preset_file(file)?,
            None => None,
        };
        if let Some(name) = new {
            let from = there.map_or_else(Preset::default, |(preset, _)| preset);
            let name = if js::trim(name).is_empty() { file.as_deref().unwrap_or("Preset") } else { js::trim(name) };
            let file = library.add_preset(name, &draft.onto_preset(&from))?;
            return Ok(Ok(Some(Stored { file, draft, names })));
        }
        let (Some(file), Some((preset, text))) = (file, there) else {
            sitting.lose_file();
            return Ok(Err("This preset isn't in your library any more. You can save it as a new one.".into()));
        };
        let (merged, clashes) = draft.merged(&base, &Draft::of_preset(&preset), choices);
        if !clashes.is_empty() {
            sitting.clashes = clashes;
            return Ok(Ok(None));
        }
        Ok(match library.save_preset(&file, &merged.onto_preset(&preset), &text)? {
            Some(_) => Ok(Some(Stored { file, draft: merged, names })),
            None => Err("Something else wrote to this preset just now. Save it again.".into()),
        })
    }

    /// Gives the character of a session a picture, cut to the shape of a portrait, or none of its own.
    pub(super) fn set_face(&mut self, at: usize, picture: Option<&Path>) -> Result<(), String> {
        let Some(path) = picture else {
            return self.sittings[at].forget_face().map_err(|error| error.to_string());
        };
        let failed = |why: String| format!("This picture can't be used: {why}.");
        let bytes = std::fs::read(path).map_err(|error| failed(error.to_string()))?;
        let picture = cut(&bytes).map_err(|error| failed(error.0.to_string()))?;
        // Whether the card gets another one meanwhile can only be told by the one it has now.
        let file = self.sittings[at].card_file();
        let card = self.stock.as_ref().zip(file).and_then(|(stock, file)| stock.shelf.library.character(&file).ok()?);
        let over = card.and_then(|card| std::fs::read(&card.file.path).ok()).map(|bytes| png::fingerprint(&bytes));
        self.sittings[at].put_face(&picture, over).map_err(|error| error.to_string())
    }
}

/// The middle of a picture, two wide and three high, as a PNG.
pub(super) fn cut(bytes: &[u8]) -> Result<Vec<u8>, rune_image::ImageError> {
    let [width, height] = portrait::size(bytes)?;
    // What will be left of it, and how much smaller all of it has to be for that to fit.
    let tall = f64::from(height).min(f64::from(width) * 1.5);
    let scale = (f64::from(HIGHEST) / tall).min(1.0);
    let whole = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    let (width, height, dots) = raster_rgba_contain(bytes, whole(width), whole(height), ImageLimits::new())?;
    let across = width.min((f64::from(height) / 1.5).round() as u32).max(1);
    let down = height.min((f64::from(across) * 1.5).round() as u32).max(1);
    let (left, top) = (((width - across) / 2) as usize * 4, ((height - down) / 2) as usize);
    let rows = dots.chunks_exact(width as usize * 4).skip(top).take(down as usize);
    let cut: Vec<u8> = rows.flat_map(|row| &row[left..left + across as usize * 4]).copied().collect();
    encode_png_rgba8(across, down, &cut)
}

/// The value of a place that somebody has to choose, read as a path.
pub(super) fn over(value: Option<&Value>) -> Option<u32> {
    value.and_then(Value::as_u64).and_then(|print| u32::try_from(print).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_portrait_is_two_wide_and_three_high() {
        let picture = |width: u32, height: u32| {
            encode_png_rgba8(width, height, &vec![200; (width * height * 4) as usize]).unwrap()
        };
        let size = |width, height| portrait::size(&cut(&picture(width, height)).unwrap()).unwrap();
        assert_eq!(size(60, 90), [60, 90]);
        assert_eq!(size(300, 90), [60, 90]);
        assert_eq!(size(60, 300), [60, 90]);
        assert_eq!(size(2_000, 3_000), [1_024, 1_536]);
        assert!(cut(b"nothing").is_err());
    }
}
