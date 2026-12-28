//! Finding words on the page somebody is at. ⌘F gets there from anywhere, and the island is the field for it
//! (`island/find.rs`).
//!
//! What is looked through at a time is an [`Area`]. The chat is the engine's to look through. A card, a draft, a preset,
//! a lorebook, a conversation and what was sent for a reply say all of their texts ([`Text`]), those that aren't on
//! screen too, and somebody is taken to the part they are in. Each does that in a `find.rs` of its own. Of anything
//! else, what is drawn is what there is to look through.
//!
//! All of it happens once for every drawing. [`App::look_again`] goes through the texts before anything is drawn, which
//! is quick because a text that says what it did is not looked through again. [`App::marks`] then goes through what
//! was drawn of an area and marks the places. It reads things of an element that Rune keeps for itself: its key, what
//! it is made of, and what a field says. `El::highlight_texts` leaves fields out, and they are most of what there is to
//! find something in. It doesn't get to rows that are drawn once they are on screen, nor to anything out of a `memo`:
//! the first mark their own, and the second aren't kept while somebody looks for something there.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use rune::{Color, El, TextHighlight, Tx, oklcha};
use wackchatter_engine::Library;
use wackchatter_engine::cocreator::Kind;
use wackchatter_story::find::Haystack;
use wackchatter_story::markdown;

use crate::app::{App, timers};
use crate::margin::Tool;
use crate::popup::Popup;
use crate::studio::Spot;

/// What the mark is called that somebody is at.
pub const HERE: &str = "found";
/// How long something that was opened for it has to get on screen, in seconds.
const PATIENCE: f64 = 1.5;

/// Something that is looked through by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Area {
    #[default]
    Chat,
    /// The card in the Studio.
    Studio,
    /// What a Co-Creator works on, and what was said about it.
    Draft,
    Talk,
    Side,
    Bench,
    Arena,
    Tool(Tool),
    /// What is open over the page.
    Sheet,
}

impl Area {
    /// What it is called where there are several.
    pub fn name(self, app: &App) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Draft if app.is_on_preset() => "Preset",
            Self::Studio | Self::Draft => "Card",
            Self::Talk => "Conversation",
            Self::Side => "Side chat",
            Self::Bench => "Bench",
            Self::Arena => "Arena",
            Self::Tool(tool) => tool.name(),
            Self::Sheet => "Page",
        }
    }

    /// What is asked for in the field.
    pub fn hint(self, app: &App) -> &'static str {
        match self {
            Self::Chat => "Find in this chat",
            Self::Draft if app.is_on_preset() => "Find in this preset",
            Self::Studio | Self::Draft => "Find in this card",
            Self::Talk => "Find in the conversation",
            Self::Side => "Find in the side chat",
            Self::Bench => "Find on the bench",
            Self::Tool(Tool::Preset) => "Find in this preset",
            Self::Tool(Tool::Lorebooks) if app.view.books.open.is_some() => "Find in this lorebook",
            Self::Tool(Tool::Personas) => "Find in this persona",
            Self::Tool(Tool::Inspect) => "Find in what was sent",
            Self::Arena | Self::Tool(_) | Self::Sheet => "Find on this page",
        }
    }
}

/// Where a text is, for whoever is taken there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Spot(Spot),
    /// A word of one of the lists of a card.
    Word(&'static str, String),
    /// Part of an entry of the lorebook that is open.
    Entry(u64, Part),
    /// A place of a session's draft.
    Draft(String),
    /// Something that was said there: its row and its line, and which part of that.
    Said(String, usize, usize),
    /// Part of a prompt of the preset, and one of its settings.
    Prompt(String, Part),
    Setting(&'static str),
    /// A piece of what was sent: of which part, in which of its lines, and from where on.
    Sent(usize, usize, usize),
    /// A piece of all of that as it went off.
    Raw(usize),
}

/// The name of something, what it says, or one of the words that bring it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Name,
    Words,
    Key(usize),
    Secondary,
    Group,
}

/// Something an area says.
pub struct Text<'a> {
    pub place: Place,
    /// The element it is in, while it is on the page.
    pub key: Option<String>,
    pub says: Cow<'a, str>,
    /// It is drawn as Markdown, and looked through the way it reads.
    pub marked: bool,
}

impl<'a> Text<'a> {
    pub fn new(place: Place, key: Option<String>, says: impl Into<Cow<'a, str>>) -> Self {
        Self { place, key, says: says.into(), marked: false }
    }

    pub fn marked(self) -> Self {
        Self { marked: true, ..self }
    }
}

/// What scrolls, and the row in it, where rows are only drawn once they are on screen.
pub type Way = Option<(String, String)>;

/// A text, and where in it the words are: in which of the texts it is drawn as, and where in that.
struct Source {
    place: Place,
    says: String,
    marked: bool,
    /// What it is drawn as, to look for one word after another in. Reading a long conversation for every letter
    /// that is typed would take longer than a frame has.
    drawn: Vec<Haystack>,
    hits: Vec<(usize, Range<usize>)>,
    /// How many there are in all the texts before it.
    before: usize,
}

impl Source {
    fn new(text: Text<'_>) -> Self {
        let Text { place, says, marked, .. } = text;
        Self { place, says: says.into_owned(), marked, drawn: Vec::new(), hits: Vec::new(), before: 0 }
    }

    /// Whether this is what it was read from.
    fn is(&self, text: &Text<'_>) -> bool {
        self.marked == text.marked && self.place == text.place && self.says == *text.says
    }

    fn look_for(&mut self, words: &str) {
        if self.drawn.is_empty() && !words.is_empty() {
            self.drawn = if self.marked {
                markdown::texts(&markdown::read(&self.says)).into_iter().map(Haystack::new).collect()
            } else {
                vec![Haystack::new(&self.says)]
            };
        }
        let drawn = self.drawn.iter().enumerate();
        self.hits = drawn.flat_map(|(n, says)| says.find(words).into_iter().map(move |at| (n, at))).collect();
    }

    /// The hit at this place in it, or the next one after that.
    fn at(&self, text: usize, from: usize) -> usize {
        self.before + self.hits.partition_point(|(n, range)| (*n, range.start) < (text, from))
    }
}

/// Whether somebody still has to be taken to what they are at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Goes {
    #[default]
    Nowhere,
    There,
    /// It was opened, and is about to be drawn. Nobody waits for longer than until then.
    Waits(f64),
}

/// What was found in an area.
#[derive(Default)]
pub struct Looks {
    of: Option<Area>,
    words: String,
    /// The area says its texts. Without that, what is drawn is counted as it is.
    says: bool,
    sources: Vec<Source>,
    /// The elements the texts are in that are on the page.
    keys: HashMap<String, usize>,
    many: usize,
    /// Which of them somebody is at, and where that is: the place, the text in it, and how far in.
    at: usize,
    here: Option<(Place, usize, usize)>,
    /// Somebody has gone on to another one by themselves. Until then, each word begins where the last one did.
    stepped: bool,
    goes: Goes,
    /// The mark of that one was drawn.
    drawn: bool,
    /// Something else is marked than there was a moment ago.
    stale: bool,
}

impl Looks {
    /// Which one somebody is at, and how many there are.
    pub fn so_far(&self) -> Option<(usize, usize)> {
        (self.of.is_some() && !self.words.is_empty()).then_some((self.at, self.many))
    }

    /// Takes somebody to the one they are at.
    pub fn go(&mut self) {
        if self.many > 0 {
            (self.stepped, self.goes) = (true, Goes::There);
        }
    }

    /// Goes on to the next one, or back.
    pub fn step(&mut self, down: bool) {
        if self.many > 0 {
            self.at = (self.at.min(self.many - 1) + if down { 1 } else { self.many - 1 }) % self.many;
            self.here = self.place_of(self.at);
            self.go();
        }
    }

    fn source_of(&self, at: usize) -> Option<(&Source, usize)> {
        // Those without any begin at the same one as the next that has some.
        let after = self.sources.partition_point(|source| source.before <= at);
        let source = &self.sources[after.checked_sub(1)?];
        let n = at - source.before;
        (n < source.hits.len()).then_some((source, n))
    }

    fn place_of(&self, at: usize) -> Option<(Place, usize, usize)> {
        let (source, n) = self.source_of(at)?;
        let (text, range) = &source.hits[n];
        Some((source.place.clone(), *text, range.start))
    }

    /// Takes in what the area says now.
    fn take(&mut self, area: Area, words: &str, texts: Vec<Text<'_>>) {
        let same = self.of == Some(area) && self.words == words;
        if !same && !self.stepped {
            self.here = None;
        }
        let mut before = std::mem::take(&mut self.sources).into_iter();
        self.keys.clear();
        self.many = 0;
        for text in texts {
            if let Some(key) = &text.key {
                self.keys.insert(key.clone(), self.sources.len());
            }
            let known = before.next().filter(|known| known.is(&text));
            let is_new = known.is_none();
            let mut source = known.unwrap_or_else(|| Source::new(text));
            if is_new || !same {
                source.look_for(words);
            }
            source.before = self.many;
            self.many += source.hits.len();
            self.sources.push(source);
        }
        self.at = match &self.here {
            Some((place, text, from)) => {
                let source = self.sources.iter().find(|source| source.place == *place);
                source.map_or(self.at, |source| source.at(*text, *from)).min(self.many.saturating_sub(1))
            }
            None => self.first(area),
        };
        self.here = self.place_of(self.at).or_else(|| self.here.take());
        if !same {
            self.goes = if self.many > 0 { Goes::There } else { Goes::Nowhere };
        }
        (self.of, self.says) = (Some(area), true);
        words.clone_into(&mut self.words);
    }

    /// Where to begin: at the first one that is on the page, or else the first there is.
    fn first(&self, area: Area) -> usize {
        if area == Area::Talk {
            // What was said last is what is on screen, and most people look for what was said before.
            return self.many.saturating_sub(1);
        }
        let shown = |n: &usize| !self.sources[*n].hits.is_empty();
        self.keys.values().copied().filter(shown).min().map_or(0, |n| self.sources[n].before)
    }

    /// The same for an area where only what is drawn counts.
    fn take_what_is_drawn(&mut self, area: Area, words: &str) {
        if self.of != Some(area) || self.says || self.words != words {
            (self.at, self.here) = (0, None);
            self.goes = if words.is_empty() { Goes::Nowhere } else { Goes::There };
        }
        if words.is_empty() {
            self.many = 0;
        }
        self.sources.clear();
        self.keys.clear();
        (self.of, self.says) = (Some(area), false);
        words.clone_into(&mut self.words);
    }
}

/// What a place is marked with: the one somebody is at, the letters in it, and the others.
#[derive(Clone, Copy)]
struct Ink {
    here: Color,
    letters: Color,
    others: Color,
}

/// Goes through what is drawn, and marks it.
struct Pen<'a> {
    looks: &'a mut Looks,
    ink: Ink,
    /// How many were drawn so far, where only those count.
    seen: usize,
}

impl Pen<'_> {
    fn mark(&mut self, range: Range<usize>, here: bool) -> TextHighlight {
        if here {
            self.looks.drawn = true;
            TextHighlight::new(range, self.ink.here).color(self.ink.letters).key(HERE)
        } else {
            TextHighlight::new(range, self.ink.others)
        }
    }

    /// `inside` is the text this element is in.
    fn goes_over(&mut self, el: &mut El, inside: Option<usize>) {
        if el.cold.has_memo() {
            return;
        }
        let own = el.key.as_deref().and_then(|key| self.looks.keys.get(key).copied());
        let inside = own.or(inside);
        let marks = match (&el.cold.input, &el.text) {
            // Nobody finds out what a password has in it.
            (Some(input), _) if input.secure => Vec::new(),
            (Some(input), _) => self.places(&input.edit.text, inside, None),
            (None, Some(text)) if text.redacted || text.cold.live.is_some() => Vec::new(),
            (None, Some(text)) => self.places(text.content_str(), inside, el.key.as_deref()),
            (None, None) => Vec::new(),
        };
        if !marks.is_empty() {
            *el = std::mem::replace(el, rune::el()).text_highlights(marks);
        }
        for child in &mut el.children {
            self.goes_over(child, inside);
        }
    }

    /// The marks in something that is drawn.
    fn places(&mut self, says: &str, inside: Option<usize>, key: Option<&str>) -> Vec<TextHighlight> {
        if !self.looks.says {
            let mut marks = Vec::new();
            for range in Haystack::new(says).find(&self.looks.words) {
                marks.push(self.mark(range, self.seen == self.looks.at));
                self.seen += 1;
            }
            return marks;
        }
        let Some(source) = inside.map(|n| &self.looks.sources[n]) else { return Vec::new() };
        // The texts of something in Markdown have their number in their name. Anything else beside a text, such as
        // what it is called, says something else than the text does.
        let n = if source.marked { key.and_then(|key| key.get(1..)?.parse().ok()) } else { Some(0) };
        let Some(n) = n.filter(|_| source.marked || source.says == says) else { return Vec::new() };
        let mine = source.hits.iter().enumerate().filter(|(_, (text, range))| *text == n && range.end <= says.len());
        let mine: Vec<_> =
            mine.map(|(hit, (_, range))| (range.clone(), source.before + hit == self.looks.at)).collect();
        mine.into_iter().map(|(range, here)| self.mark(range, here)).collect()
    }
}

impl App {
    /// Whether a preset is what a Co-Creator works on.
    fn is_on_preset(&self) -> bool {
        self.session().is_some_and(|session| session.kind == Kind::Preset)
    }

    /// Everything on screen that can be looked through, what somebody most likely means first.
    pub fn areas(&self) -> Vec<Area> {
        // Something that is open over the page, with a lot to read or to write in it.
        let sheet = match self.popup {
            Some(Popup::Guides | Popup::EditCommands | Popup::Notes(_)) => self.view.chat.is_some(),
            Some(Popup::Instructions | Popup::Setup | Popup::EditCreatorCommands) => self.is_creating(),
            _ => false,
        };
        if sheet {
            return vec![Area::Sheet];
        }
        let mut areas = if self.view.chat.is_some() {
            vec![Area::Chat]
        } else if self.is_in_arena() {
            vec![Area::Arena]
        } else if self.is_creating() {
            self.session_areas()
        } else if self.is_crafting() && self.crafted().is_some() {
            vec![Area::Studio]
        } else {
            Vec::new()
        };
        areas.extend(self.margin.tool.map(Area::Tool));
        areas
    }

    /// The field to find something with that a page has of its own.
    fn own_search(&self, area: Area) -> Option<&'static str> {
        match area {
            Area::Tool(Tool::Characters) => self.characters.search_field(),
            Area::Tool(Tool::Personas) => self.personas.search_field(),
            Area::Tool(Tool::Card) => Some(crate::reader::FIND),
            _ => None,
        }
    }

    /// Whether somebody looks for something right now, in something that is still there.
    pub fn is_finding(&self) -> bool {
        let find = &self.island.find;
        find.open && self.areas().contains(&find.area) && self.own_search(find.area).is_none()
    }

    /// The area somebody means, by where the caret and the pointer are.
    fn area_meant(&self, areas: &[Area], tx: &Tx) -> Option<Area> {
        let writes = tx.focused_path().is_some_and(|path| path.split('/').any(|part| part == "margin"));
        let beside = areas.iter().copied().find(|area| matches!(area, Area::Tool(_)));
        if let Some(beside) = beside.filter(|_| writes || self.margin.pointed) {
            return Some(beside);
        }
        // Whoever looked through the conversation before does it again, if it is on screen.
        let shown = |area: &Area| Some(*area) != beside && self.is_on_screen(*area);
        let last = Some(self.island.find.area).filter(|last| areas.contains(last) && shown(last));
        last.or_else(|| areas.iter().copied().find(shown)).or(areas.first().copied())
    }

    /// Opens it from wherever somebody is. Once it is open, it is there to look for something else.
    pub fn find(&mut self, tx: &mut Tx) {
        if let Some(Popup::Glance(_)) = self.popup {
            return tx.focus_when_shown(crate::reader::FIND_AT_A_GLANCE, false);
        }
        let area = if self.is_finding() { Some(self.island.find.area) } else { self.area_meant(&self.areas(), tx) };
        let own = match area {
            Some(area) => self.own_search(area),
            None if self.is_crafting() => Some(crate::studio::SEARCH),
            None => None,
        };
        if let Some(field) = own {
            self.leave_find();
            self.popup = None;
            return tx.focus_when_shown(field, false);
        }
        match area {
            Some(area) => self.find_in(area, tx),
            // At home there is nothing to look through but everything.
            None if matches!(self.view.library, Library::Open(_)) => self.search(tx),
            None => {}
        }
    }

    /// Goes through the texts of the area before it is drawn.
    pub fn look_again(&self) {
        let find = &self.island.find;
        if !find.open {
            return;
        }
        if !self.is_finding() {
            // The next poll puts it away.
            return self.wake();
        }
        if find.area == Area::Chat {
            return;
        }
        let words = &*find.edit.text;
        let mut texts = Vec::new();
        let says = self.say_texts(find.area, &mut texts);
        let mut looks = find.looks.borrow_mut();
        if says {
            looks.take(find.area, words, texts);
        } else {
            looks.take_what_is_drawn(find.area, words);
        }
        if find.begins {
            looks.goes = Goes::Nowhere;
        } else if looks.goes == Goes::There {
            self.wake();
        }
    }

    /// Everything the area says, in the order it has. False if only what is drawn of it counts.
    fn say_texts<'a>(&'a self, area: Area, texts: &mut Vec<Text<'a>>) -> bool {
        match area {
            Area::Studio => self.say_card(texts),
            Area::Draft => self.say_draft(texts),
            Area::Talk => self.say_talk(texts),
            Area::Tool(Tool::Preset) => self.say_preset(texts),
            Area::Tool(Tool::Lorebooks) => self.say_book(texts),
            Area::Tool(Tool::Inspect) => self.inspect.say(texts),
            _ => false,
        }
    }

    /// Whether this is what somebody looks through. Nothing of it can be kept from the last drawing then.
    pub fn looks_through(&self, area: Area) -> bool {
        let find = &self.island.find;
        find.open && find.area == area && !find.edit.text.is_empty()
    }

    pub fn looks_through_sheet(&self) -> bool {
        self.is_finding() && self.island.find.area == Area::Sheet
    }

    /// Another whenever something else is marked in this area.
    pub fn find_stamp(&self, area: Area) -> Option<(String, usize)> {
        self.looks_through(area).then(|| {
            let looks = self.island.find.looks.borrow();
            (looks.words.clone(), looks.at)
        })
    }

    /// Marks what was found in what was drawn of an area.
    pub fn marks(&self, area: Area, el: El) -> El {
        self.marks_all(area, vec![el]).remove(0)
    }

    /// The same for an area that is several things. It is counted from the first to the last of them.
    pub fn marks_all(&self, area: Area, mut all: Vec<El>) -> Vec<El> {
        if !self.looks_through(area) {
            return all;
        }
        let mut looks = self.island.find.looks.borrow_mut();
        let mut pen = Pen { looks: &mut looks, ink: self.found_ink(area), seen: 0 };
        for el in &mut all {
            pen.goes_over(el, None);
        }
        let seen = pen.seen;
        if !looks.says && looks.many != seen {
            looks.many = seen;
            looks.at = looks.at.min(seen.saturating_sub(1));
            looks.stale = true;
            self.wake();
        }
        all
    }

    /// Marks what was found in the name of something that isn't open, such as a row in a list.
    pub fn marks_in(&self, area: Area, says: &str) -> Vec<TextHighlight> {
        if !self.looks_through(area) {
            return Vec::new();
        }
        let ink = self.found_ink(area).others;
        let found = Haystack::new(says).find(&self.island.find.edit.text);
        found.into_iter().map(|range| TextHighlight::new(range, ink)).collect()
    }

    /// The page's colour, or another one where that already says what a Co-Creator did.
    fn found_ink(&self, area: Area) -> Ink {
        let theme = &self.look.theme;
        match area {
            Area::Draft | Area::Talk | Area::Side | Area::Bench => Ink {
                here: oklcha(0.82, 0.16, 68.0, 1.0),
                letters: oklcha(0.2, 0.05, 68.0, 1.0),
                others: oklcha(0.82, 0.16, 68.0, 0.38),
            },
            _ => Ink { here: theme.accent, letters: theme.accent_ink, others: theme.accent_line },
        }
    }

    /// Takes somebody to the one they are at: opens what it is in, and scrolls there once it is on the page. Says
    /// whether anything has to be drawn.
    pub fn follow_looks(&mut self, tx: &mut Tx) -> bool {
        if self.island.find.open && !self.is_finding() {
            self.leave_find();
            return true;
        }
        let area = self.island.find.area;
        let looks = self.island.find.looks.get_mut();
        let stale = std::mem::take(&mut looks.stale);
        let mut changed = stale;
        match looks.goes {
            Goes::Nowhere => return changed,
            Goes::There => {
                changed = true;
                let here = looks.source_of(looks.at).map(|(source, _)| source.place.clone());
                (looks.goes, looks.drawn) = (Goes::Waits(tx.clock() + PATIENCE), false);
                self.bring_area(area);
                if let Some((scope, row)) = here.and_then(|place| self.show_found(area, &place, tx)) {
                    tx.scroll_center_highlight_unless_visible_in(scope, row, HERE);
                    self.island.find.looks.get_mut().goes = Goes::Nowhere;
                    return true;
                }
            }
            Goes::Waits(_) if looks.drawn => {
                looks.goes = Goes::Nowhere;
                match area {
                    // It scrolls by itself, wherever it is.
                    Area::Sheet => tx.scroll_center(HERE),
                    Area::Tool(_) => tx.scroll_center_unless_visible_in("margin", HERE),
                    _ => tx.scroll_center_unless_visible_in("page", HERE),
                }
                return true;
            }
            Goes::Waits(until) if tx.clock() < until => {}
            Goes::Waits(_) => looks.goes = Goes::Nowhere,
        }
        // What was opened may take the engine a moment.
        tx.wake_after_key(timers::FIND, Duration::from_millis(16));
        changed
    }

    /// Opens whatever a text is in.
    fn show_found(&mut self, area: Area, place: &Place, tx: &mut Tx) -> Way {
        match place {
            Place::Spot(spot) => self.show_spot(*spot),
            Place::Word(list, _) if area == Area::Draft => self.show_in_draft(list, tx),
            Place::Word(list, _) => self.show_spot(Spot::Adding(list)),
            Place::Entry(uid, part) => self.show_entry(*uid, *part),
            Place::Draft(place) => self.show_in_draft(place, tx),
            Place::Said(row, line, _) => return self.show_said(row, *line),
            Place::Prompt(id, _) => self.show_prompt(id),
            Place::Setting(key) => self.show_preset_setting(key),
            Place::Sent(block, line, from) => return self.inspect.show(*block, *line, *from),
            Place::Raw(piece) => return self.inspect.show_piece(*piece),
        }
        None
    }

    /// Leaves somebody at what they found: in its field, with the words selected. False if it isn't in one.
    pub fn stay_at_found(&mut self, tx: &mut Tx) -> bool {
        let looks = self.island.find.looks.get_mut();
        let found = looks.source_of(looks.at).filter(|_| looks.goes == Goes::Nowhere);
        let Some((source, n)) = found else { return false };
        let (place, range) = (source.place.clone(), source.hits[n].1.clone());
        let field = match &place {
            Place::Spot(spot) => self.studio.field(*spot),
            Place::Draft(place) => self.cocreator.field(place),
            Place::Prompt(_, part) => self.preset.field(*part),
            Place::Entry(_, part) => self.lorebooks.field(*part),
            _ => None,
        };
        let Some((edit, key)) = field.filter(|(edit, _)| edit.text.get(range.clone()).is_some()) else { return false };
        edit.set_selection(range.start, range.end);
        tx.focus_when_shown(key, false);
        true
    }
}
