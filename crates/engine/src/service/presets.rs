//! What becomes of the presets: which is in use, what is changed of it, and what that would take.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use wackchatter_library::{self as library, Error, Job};
use wackchatter_story::draft::Part;
use wackchatter_story::js;
use wackchatter_story::preset::{Effort, Preset};

use super::chats::Stocked;
use super::{Library, Service};
use crate::bench::{Bench, Weight, Working};
use crate::cast::{Cast, Wanted};

/// Something to do with the preset in use, or with which one that is.
///
/// Nothing is written down until somebody says [`Tune::Save`]. Whatever isn't saved counts for the
/// next reply all the same.
#[derive(Clone, Debug, PartialEq)]
pub enum Tune {
    /// Use another one.
    Pick(String),
    /// Have this at one of the preset's places, such as `temperature` or `prompt/main/content`.
    /// `null` is nothing.
    Put {
        place: String,
        value: Value,
    },
    /// Add a prompt under this id, or `notes` for people.
    Add {
        id: String,
        notes: bool,
    },
    /// Have a prompt stand at this place in the list, counted without itself.
    Move {
        prompt: String,
        to: usize,
    },
    /// Take a prompt out.
    Drop(String),
    /// Put one thing back as it was saved.
    Back(Part),
    /// Put everything back.
    Revert,
    Save,
    Rename(String),
    /// Make another one like it, with whatever isn't saved in this one.
    Duplicate,
    /// Take one from a file, and use it.
    Import(PathBuf),
    /// Write it to a file, as SillyTavern would.
    Export(PathBuf),
    /// Delete the one in use.
    Delete,
    /// Work out what the next request would take, for as long as somebody looks.
    Weigh(bool),
}

/// The bench, as far as only this thread needs to know.
#[derive(Default)]
pub(super) struct Scales {
    pub names: Arc<[String]>,
    said: Option<Arc<str>>,
    /// Somebody looks.
    out: bool,
    /// Something was done since it was last weighed.
    pub stale: bool,
    weight: Option<Arc<Weight>>,
}

/// What a file that somebody picked is called, without its ending.
pub(super) fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// The preset in a file and what it is called, if there is one in it.
pub(super) fn read_preset(path: &Path) -> library::Result<Option<(String, Preset)>> {
    let text = std::fs::read_to_string(path).map_err(|error| Error::File { path: path.to_owned(), error })?;
    Ok(js::parse(&text).ok().and_then(Preset::import).map(|preset| (stem(path), preset)))
}

impl Stocked {
    /// How hard the preset in use has models think. One that can't be read says nothing about it.
    pub fn effort(&self) -> Effort {
        self.shelf.working.as_ref().map_or(Effort::Auto, |working| working.preset().effort())
    }
}

impl Service {
    /// Sees which presets there are when a library is opened. There is always one to write with.
    pub(super) fn unpack_presets(&mut self) -> library::Result<()> {
        self.scales = Scales { out: self.scales.out, ..Scales::default() };
        let Some(stock) = &mut self.stock else { return Ok(()) };
        let library = &stock.shelf.library;
        let mut names = library.presets()?;
        if names.is_empty() {
            names.push(library.add_preset("Default", &Preset::default())?);
        }
        let first = names[0].clone();
        self.scales.names = names.into();
        if let Some(working) = &mut stock.shelf.working {
            // What wasn't saved the last time is still not saved, and still there.
            working.resume(&library.unsaved()?);
        } else if stock.shelf.settings.preset().is_none_or(|id| !self.scales.names.iter().any(|name| name == id)) {
            // The one that was in use is gone, or none ever was.
            self.use_preset(&first)?;
        }
        self.show_bench();
        Ok(())
    }

    pub(super) fn tune(&mut self, tune: Tune) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        let saved = stock.shelf.working.as_ref().is_none_or(Working::is_saved);
        match tune {
            Tune::Put { place, value } => self.rework(|draft, _| {
                if let Some(change) = draft.changing(place, value) {
                    draft.make(&change);
                }
            }),
            Tune::Add { id, notes } => self.rework(|draft, _| draft.add_prompt(&id, notes)),
            Tune::Move { prompt, to } => self.rework(|draft, _| draft.move_prompt(&prompt, to)),
            Tune::Drop(prompt) => self.rework(|draft, _| draft.drop_prompt(&prompt)),
            Tune::Back(part) => self.rework(|draft, saved| draft.put_back(saved, &part)),
            Tune::Weigh(out) => {
                self.scales.out = out;
                if out {
                    self.catch_up()?;
                }
            }
            Tune::Revert => {
                let Some(working) = &mut stock.shelf.working else { return Ok(()) };
                working.revert(&stock.shelf.library)?;
                self.scales.said = None;
                self.reworked();
            }
            Tune::Save => {
                let Some(working) = &mut stock.shelf.working else { return Ok(()) };
                let done = working.save(&stock.shelf.library)?;
                self.scales.said = done.then(|| "Saved".into());
                self.reworked();
                if !done {
                    self.refuse(
                        "This preset was changed on the disk by something else. That is in it now as well, underneath \
                         your changes. Look it over, then save it again.",
                    );
                }
            }
            Tune::Duplicate => {
                let Some(working) = &stock.shelf.working else { return Ok(()) };
                let name = stock.shelf.library.add_preset(&format!("{} (copy)", working.id), working.preset())?;
                self.took_in(name, "Duplicated")?;
            }
            Tune::Export(path) => {
                let Some(working) = &stock.shelf.working else { return Ok(()) };
                std::fs::write(&path, working.preset().to_json()).map_err(|error| Error::File { path, error })?;
                self.scales.said = Some("Exported".into());
                self.show_bench();
            }
            // Nothing of the below is offered while something isn't saved.
            Tune::Pick(_) | Tune::Rename(_) | Tune::Import(_) | Tune::Delete if !saved => {
                self.refuse("Save or revert your changes to the preset first.");
            }
            Tune::Pick(id) => {
                self.scales.said = None;
                self.use_preset(&id)?;
            }
            Tune::Rename(name) => {
                let Some(working) = &stock.shelf.working else { return Ok(()) };
                if !js::trim(&name).is_empty() {
                    let was = working.id.clone();
                    let name = stock.shelf.library.rename_preset(&was, &name)?;
                    self.scales.names = stock.shelf.library.presets()?.into();
                    self.preset_gone(&was, Some(&name));
                    self.use_preset(&name)?;
                    self.preset_moved(&was, &name)?;
                }
            }
            Tune::Import(path) => {
                let Some((name, preset)) = read_preset(&path)? else {
                    self.refuse(&format!("There is no chat preset in {}.", stem(&path)));
                    return Ok(());
                };
                let name = stock.shelf.library.add_preset(&name, &preset)?;
                self.took_in(name, "Imported")?;
            }
            Tune::Delete => {
                let Some(working) = &stock.shelf.working else { return Ok(()) };
                if self.scales.names.len() < 2 {
                    self.refuse("The last preset can't be deleted. Duplicate or import another first.");
                    return Ok(());
                }
                let was = working.id.clone();
                stock.shelf.library.remove_preset(&was)?;
                let names = stock.shelf.library.presets()?;
                let first = names.first().cloned().unwrap_or_default();
                self.scales.names = names.into();
                self.scales.said = None;
                self.preset_gone(&was, None);
                self.use_preset(&first)?;
            }
        }
        Ok(())
    }

    /// Whatever goes by a preset of its own is told what that is called now, or that it is gone.
    fn preset_gone(&mut self, from: &str, to: Option<&str>) {
        self.sittings.iter_mut().for_each(|sitting| sitting.forget_examples());
        if let Some(stock) = &mut self.stock
            && stock.shelf.settings.follow_preset(from, to)
        {
            stock.settled = false;
            self.later();
        }
    }

    /// Uses a preset that has just come into the library.
    fn took_in(&mut self, name: String, how: &str) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        self.scales.names = stock.shelf.library.presets()?.into();
        self.scales.said = Some(format!("{how} as “{name}”").into());
        self.use_preset(&name)
    }

    /// There are others now, or something else is in one.
    pub(super) fn presets_changed(&mut self) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        self.scales.names = stock.shelf.library.presets()?.into();
        self.show_bench();
        Ok(())
    }

    /// Has every chat written with this preset from here on.
    fn use_preset(&mut self, id: &str) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        // One that can't be read is in use all the same: the chats say what is wrong with it.
        let read = Working::read(&stock.shelf.library, id);
        stock.shelf.working = read.unwrap_or_default();
        stock.unsaved = true;
        self.set("presetId", |_| id.into());
        for at in 0..self.open.len() {
            self.read_again(at);
        }
        self.later();
        self.show_desk();
        self.show();
        self.show_bench();
        Ok(())
    }

    /// Changes the preset in use, without writing it down.
    fn rework(&mut self, change: impl FnOnce(&mut wackchatter_story::draft::Draft, &wackchatter_story::draft::Draft)) {
        let Some(working) = self.stock.as_mut().and_then(|stock| stock.shelf.working.as_mut()) else { return };
        if working.change(change) {
            self.scales.said = None;
            self.reworked();
        }
    }

    /// Shows the preset as it is now, and has what isn't saved of it kept for another day.
    fn reworked(&mut self) {
        let Some(stock) = &mut self.stock else { return };
        stock.unsaved = true;
        let effort = stock.effort();
        self.later();
        let shown = |view: &super::View| view.desk.model.as_ref().map(|model| model.preset.0);
        if self.shared.look(shown).is_some_and(|shown| shown != effort) {
            self.show_desk();
        }
        self.show_bench();
    }

    /// Takes in what something else has written to the preset's file.
    pub(super) fn catch_up(&mut self) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        let Some(working) = &mut stock.shelf.working else { return Ok(()) };
        match working.catch_up(&stock.shelf.library) {
            Ok(false) => {}
            Ok(true) => self.reworked(),
            // Whatever isn't saved is nowhere but here.
            Err(why) if !working.is_saved() => return Err(why),
            Err(_) => {
                stock.shelf.working = None;
                self.reworked();
            }
        }
        Ok(())
    }

    /// Works out what the next request would take, if somebody looks. Whatever anybody does can make
    /// it another one, and it takes no longer than to find out whether it did.
    pub(super) fn weigh(&mut self) {
        if !self.scales.out || !std::mem::take(&mut self.scales.stale) {
            return;
        }
        let model = self.model_for(Job::Chat).ok();
        let counter = self.counter(model.as_ref().map_or("", |model| model.id()));
        let window = model.as_ref().and_then(|model| model.context());
        let Some(stock) = &self.stock else { return };
        let Some(working) = &stock.shelf.working else { return };
        let open = self.current.as_ref().and_then(|id| self.open.iter().find(|open| open.chat.id == *id));
        let weight = open.and_then(|open| {
            let cast = Cast::read(&open.chat, &stock.shelf);
            let id = model.as_ref().map_or("", |model| model.id());
            let (_, fitted) = cast.fit(&open.chat, &Wanted::default(), &stock.shelf, (id, window), &counter)?;
            let names = cast.names(&open.chat, working.preset());
            Some(Weight::of(working.draft(), &open.chat, &fitted, &names, window, &counter))
        });
        let weight = weight.unwrap_or_else(|| Weight::alone(working.draft(), window, &counter));
        if self.scales.weight.as_deref() != Some(&weight) {
            self.scales.weight = Some(Arc::new(weight));
            self.show_bench();
        }
    }

    /// Shows the bench as it is now.
    pub(super) fn show_bench(&self) {
        let working = self.stock.as_ref().and_then(|stock| stock.shelf.working.as_ref());
        let bench = Bench {
            names: Arc::clone(&self.scales.names),
            name: working.map(|working| working.id.as_str().into()),
            draft: working.map(|working| Arc::clone(working.draft())).unwrap_or_default(),
            changes: working.map(Working::changes).unwrap_or_default(),
            said: self.scales.said.clone(),
            weight: self.scales.weight.clone(),
        };
        self.shared.show(|view| {
            if matches!(view.library, Library::Open(_)) {
                view.bench = Arc::new(bench);
            }
        });
    }
}
