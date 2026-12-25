//! The page about somebody: first what is only yours to say about them, then what whoever made them
//! has to say, then their card, folded. It is only for reading: cards are written in the Studio.

use std::cell::Cell;
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

use rune::{
    Beat, Color, Cursor, Curve, Drag, Easing, El, Key, KeyEvent, Phase, Pixels, PixelsWrap, Sequence, TextStyle, Tx,
    col, el, row, text,
};
use wackchatter_engine::{Arrange, CROP, Cut, Fold, Person, Sheet, Text, Update};
use wackchatter_story::markdown::Block;

use crate::app::App;
use crate::chat::{After, Setting, selectable};
use crate::colors;
use crate::controls::{QUICK, back, heading, hint, words};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::theme::{GLIDE, LEADING, SETTLE, Theme, body, mono};

/// How wide everything on it is.
const ACROSS: f32 = 382.0;
/// How tall the strip is that shows where the one in the list is cut.
const STRIP: f32 = 128.0;
const STARS: u8 = 5;

/// What somebody is doing there.
#[derive(Default)]
pub struct Page {
    /// The parts of the card that are unfolded, by name.
    open: Vec<String>,
    /// Which of several greetings is.
    reading: Option<usize>,
    /// How far down the strip is cut while it is dragged, in percent.
    dragged: Option<f64>,
    /// What was chosen last, and the command that says so. It is newer than what the engine has, until
    /// that has heard of it.
    crop: Option<(u64, Option<f64>)>,
    rating: Option<(u64, Option<u8>)>,
    /// How often the stars were changed. The change is seen.
    changed: usize,
}

/// A crop as it is written down: as exact as anybody can drag it, and none for where it is anyway.
fn kept(at: f64) -> Option<f64> {
    Some((at.clamp(0.0, 100.0) * 10.0).round() / 10.0).filter(|at| *at != CROP)
}

/// How large a portrait is when it fills the strip.
fn filling(portrait: &Pixels) -> [f32; 2] {
    let (width, height) = portrait.size();
    let [width, height] = [width, height].map(|dots| dots.max(1) as f32);
    let scale = f32::max(ACROSS / width, STRIP / height);
    [width * scale, height * scale]
}

/// All of somebody's portrait, as wide as the page.
pub fn whole(_: &Person) -> Cut {
    Cut::whole(ACROSS)
}

impl App {
    fn crop_of(&self, who: &Person) -> Option<f64> {
        let newer = self.characters.sheet.crop.filter(|(number, _)| !self.heard(*number));
        newer.map_or(who.crop, |(_, crop)| crop)
    }

    fn rating_of(&self, who: &Person) -> Option<u8> {
        let newer = self.characters.sheet.rating.filter(|(number, _)| !self.heard(*number));
        newer.map_or(who.rating, |(_, rating)| rating)
    }

    /// Cuts the strip of whoever the page is about this far down.
    fn crop(&mut self, at: f64) {
        let Some(who) = self.studied().cloned() else { return };
        let at = kept(at);
        if self.crop_of(&who) != at {
            self.arrange(Arrange::Crop { card: Arc::clone(&who.card), at });
            self.characters.sheet.crop = Some((self.characters.sent, at));
        }
    }

    /// Moves the strip under the pointer. It is only cut there once it is let go.
    fn drag_crop(&mut self, drag: &Drag) {
        let Some(who) = self.studied().cloned() else { return };
        let from = self.crop_of(&who).unwrap_or(CROP);
        let hidden = self.picture(&who, whole(&who)).map_or(0.0, |portrait| filling(&portrait)[1] - STRIP);
        // It follows the pointer, so what is further down comes in when it is dragged up.
        let moved = if hidden > 0.0 { f64::from(drag.dy / hidden) * 100.0 } else { 0.0 };
        let at = (from - moved).clamp(0.0, 100.0);
        self.characters.sheet.dragged = (drag.phase != Phase::Up).then_some(at);
        if drag.phase == Phase::Up && !drag.cancelled() && at != from {
            self.crop(at);
        }
    }

    /// Gives them this many stars, or none if that is how many they have.
    fn rate(&mut self, stars: u8) {
        let Some(who) = self.studied().cloned() else { return };
        let stars = (self.rating_of(&who) != Some(stars)).then_some(stars);
        self.arrange(Arrange::Rate { card: Arc::clone(&who.card), stars });
        let sheet = &mut self.characters.sheet;
        sheet.rating = Some((self.characters.sent, stars));
        sheet.changed += 1;
    }

    fn unfold_part(&mut self, label: &str) {
        let sheet = &mut self.characters.sheet;
        match sheet.open.iter().position(|open| open == label) {
            Some(at) => _ = sheet.open.remove(at),
            None => sheet.open.push(label.to_owned()),
        }
    }

    fn read_greeting(&mut self, n: usize) {
        let reading = &mut self.characters.sheet.reading;
        *reading = (*reading != Some(n)).then_some(n);
    }
}

pub fn view(app: &App, page: El) -> El {
    let theme = &app.look.theme;
    let page = page.gap(22.0).child(back("All characters", theme, App::list_characters));
    let Some(who) = app.studied() else { return page };
    // What is said about somebody else can still be there for a moment.
    let sheet = app.view.sheet.as_ref().filter(|sheet| sheet.card == who.card);
    let texts = Cell::new(0);
    let notes = match sheet {
        Some(sheet) if !sheet.notes.is_empty() => written(&sheet.notes, 14.0, ACROSS, &texts, theme),
        Some(_) => hint("No notes from the creator.", theme),
        None if app.heard(app.characters.asked) => hint("The card can’t be read.", theme),
        None => hint("Loading…", theme),
    };
    let updates = sheet.filter(|sheet| !sheet.updates.is_empty());
    let updates = updates.map(|sheet| group("Updates", theme).child(updates_of(&sheet.updates, &texts, theme)));
    page.child(yours(app, who).key("yours"))
        .child(group("From the creator", theme).child(notes))
        .children(updates)
        .children(sheet.map(|sheet| card(app, who, sheet)))
        .child(studio(who, theme))
}

/// The way to change what the card says.
fn studio(who: &Person, theme: &Theme) -> El {
    let card = who.card.to_string();
    let label = "Open in Studio";
    let button = row()
        .key("open in studio")
        .h(38.0)
        .items_center()
        .gap(8.0)
        .px(16.0)
        .radius(19.0)
        .fill(theme.accent)
        .hover_brightness(1.08)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .on_press(move |app: &mut App, tx: &mut Tx| app.come_to_studio(Some(card.clone()), tx))
        .child(icon(&icons::STUDIO, icons::SMALL, theme.accent_ink))
        .child(text(label).font(body(13.5, 600.0)).color(theme.accent_ink).nowrap());
    row().key("studio").w_full().child(button)
}

fn group(label: &'static str, theme: &Theme) -> El {
    col().key(label).w_full().gap(12.0).role("group").label_static(label).child(heading(label, None, theme))
}

/// What is written about them, every block as far from the next.
fn written(blocks: &[Block], size: f32, width: f32, texts: &Cell<usize>, theme: &Theme) -> El {
    let drawn = Setting::card(theme, size, 1.65, texts).even(10.0).draw(blocks, After::Else(0.0), true, width);
    col().w_full().selection_group(true).children(drawn)
}

/// How they look in the list, how good they are, and what they colour the room with.
fn yours(app: &App, who: &Arc<Person>) -> El {
    let theme = &app.look.theme;
    let label = |label: &'static str| text(label).font(body(12.5, 400.0)).color(theme.faint).nowrap();
    let rating = row().w_full().items_center().gap(10.0).child(label("Rating").w(70.0)).child(stars(app, who));
    let colors = col().w_full().gap(10.0).child(label("Colour")).children(colors::view(app));
    let off = "Dialogue colours are switched off in Settings, so only the app's tint follows this.";
    let off = (!app.view.desk.coloured).then(|| hint(off, theme).key("switched off"));
    let whole = col().w_full().gap(12.0).role("group").label_static("Yours");
    whole.child(crop(app, who)).child(rating).child(colors).children(off)
}

/// The strip the list has of them, at its full size, to be dragged to where it should be cut.
fn crop(app: &App, who: &Arc<Person>) -> El {
    let theme = &app.look.theme;
    let own = app.crop_of(who);
    let dragged = app.characters.sheet.dragged;
    let at = dragged.or(own).unwrap_or(CROP);
    let portrait = app.picture(who, whole(who)).map(|portrait| {
        let [width, height] = filling(&portrait);
        let place = [(ACROSS - width) / 2.0, (STRIP - height) * at as f32 / 100.0, width, height];
        let all = el().key("portrait").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(16.0).inert();
        all.pixels_wrap(&portrait, place, PixelsWrap::Extend)
    });
    let bars = (0..3).map(|_| el().w(14.0).h(2.0).radius(1.0).fill(theme.soft));
    let grip = col().gap(3.0).px(6.0).py(7.0).radius(8.0).fill(theme.character.at(0.1, 0.01, 0.7)).children(bars);
    let grip = row().key("grip").pin(None, Some(0.0), Some(10.0), Some(0.0)).items_center().inert().child(grip);
    let strip = el()
        .key("strip")
        .w_full()
        .h(STRIP)
        .radius(16.0)
        .fill(theme.character.at(0.13, 0.02, 1.0))
        .border(1.0, theme.line)
        .cursor(if dragged.is_some() { Cursor::Grabbing } else { Cursor::Grab })
        .role("slider")
        .label(format!("Where {}'s strip is cut", who.who.name))
        .range_value(at.round(), 0.0, 100.0)
        .a11y_value(format!("{}% down the portrait", at.round()))
        .focusable(true)
        .on_drag(|app: &mut App, drag: &mut Drag, _: &mut Tx| app.drag_crop(drag))
        .on_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let step = if event.mods.shift { 10.0 } else { 2.0 };
            let step = match event.key {
                Key::Up => -step,
                Key::Down => step,
                _ => return false,
            };
            if let Some(at) = app.studied().map(|who| app.crop_of(who).unwrap_or(CROP)) {
                app.crop(at + step);
            }
            true
        })
        .children(portrait)
        .child(grip);
    let small = TextStyle { line_height: 10.5 * LEADING, ..mono(10.5) };
    let reset = own.map(|_| {
        let reset = words("Reset", small, theme.muted).key("reset");
        reset.on_press(|app: &mut App, _: &mut Tx| app.crop(CROP))
    });
    let note = text("Drag to move the crop").font(small).color(theme.faint).nowrap();
    col().w_full().gap(6.0).child(strip).child(row().items_center().gap(10.0).child(note).children(reset))
}

/// Five stars. Pressing how many there are takes them away.
fn stars(app: &App, who: &Person) -> El {
    /// One that lights up jumps, and one that goes out sinks in.
    const LIGHTS: &[Beat] = &[
        Beat::new(0.0).scale(0.55).rotate(-PI / 10.0),
        Beat::new(0.252).scale(1.28).rotate(PI / 30.0).easing(GLIDE),
        Beat::new(0.42).easing(GLIDE),
    ];
    const FADES: &[Beat] = &[Beat::new(0.0).scale(0.8), Beat::new(0.25).easing(Easing::EASE)];
    /// Each a little after the one before it.
    const APART: f64 = 0.045;
    let theme = &app.look.theme;
    let rating = app.rating_of(who);
    let changed = app.characters.sheet.changed;
    let stars = (1..=STARS).map(|star| {
        let on = rating.is_some_and(|rating| star <= rating);
        let (sign, color) =
            if on { (&icons::EARNED, Color::srgb(0xe0_b5_3c)) } else { (&icons::UNEARNED, Color::srgb(0x3a_3a_40)) };
        // Another one for every change, and that is what has it move.
        let sign = icon(sign, 18.0, color).key(format!("{changed}")).instant_changes();
        let sign = match (changed, on) {
            (0, _) => sign,
            (_, true) => sign.sequence(Sequence::new(LIGHTS).delay(APART * f64::from(star - 1))),
            (_, false) => sign.sequence(Sequence::new(FADES)),
        };
        el().key(format!("star {star}"))
            .size(28.0, 28.0)
            .center()
            .radius(8.0)
            .hover_fill(theme.hover)
            .hover_scale(1.12)
            .hover_motion(rune::Anim::new(Curve::tween(0.2, GLIDE)), rune::Anim::new(Curve::tween(0.2, GLIDE)))
            .cursor(Cursor::Pointer)
            .checked(on)
            .label(if star == 1 { "1 star".to_owned() } else { format!("{star} stars") })
            .on_press(move |app: &mut App, _: &mut Tx| app.rate(star))
            .child(sign)
    });
    let said = rating.map_or_else(|| "Unrated".to_owned(), |rating| format!("{rating} of {STARS}"));
    let said = text(said).font(body(12.0, 400.0)).color(theme.faint).nowrap().ml(8.0);
    row().items_center().gap(2.0).children(stars).child(said)
}

/// What came with each version, along a line. The newest is lit.
fn updates_of(updates: &[Update], texts: &Cell<usize>, theme: &Theme) -> El {
    /// Where the texts begin, and where the dots are from there.
    const IN: f32 = 25.0;
    const DOT: [f32; 2] = [-24.5, 4.0];
    let line = el().pin(Some(5.0), Some(7.0), None, Some(7.0)).w(1.0).fill(theme.line);
    let updates = updates.iter().enumerate().map(|(n, update)| {
        let dot = el().absolute(DOT[0], DOT[1]).size(9.0, 9.0).radius(4.5);
        let dot = if n == 0 { dot.fill(theme.accent) } else { dot.fill(theme.background).border(1.5, theme.faint) };
        let font = TextStyle { line_height: 11.0 * LEADING, ..mono(11.0) };
        let label =
            (!update.label.is_empty()).then(|| text(update.label.as_str()).font(font).color(theme.muted).wrap());
        let text = written(&update.text, 13.5, ACROSS - IN, texts, theme);
        col().w_full().gap(6.0).child(dot).children(label).child(text)
    });
    col().w_full().pl(IN).gap(16.0).child(line).children(updates)
}

/// The card's own texts, and what else there is to know about it.
fn card(app: &App, who: &Person, sheet: &Sheet) -> El {
    let theme = &app.look.theme;
    let folds = sheet.folds.iter().map(|part| fold(app, part));
    let facts = &who.facts;
    let book = match sheet.entries {
        0 => "No lorebook".to_owned(),
        1 => "Lorebook · 1 entry".to_owned(),
        entries => format!("Lorebook · {entries} entries"),
    };
    let tags = (!facts.tags.is_empty()).then(|| facts.tags.join(" · "));
    let version = (!facts.version.is_empty()).then(|| format!("v{}", facts.version));
    let creator = (!facts.creator.is_empty()).then(|| format!("by {}", facts.creator));
    let small = TextStyle { line_height: 10.5 * LEADING, ..mono(10.5) };
    let facts = [tags, Some(book), version, creator].into_iter().flatten();
    let facts = facts.map(|fact| text(fact).font(small).color(theme.faint).wrap().shrink().min_w(0.0));
    group("The card", theme)
        .child(col().w_full().children(folds))
        .child(row().w_full().flex_wrap().gaps(6.0, 16.0).children(facts))
}

/// One of them, with how much of a request it takes.
fn fold(app: &App, part: &Fold) -> El {
    let theme = &app.look.theme;
    let open = app.characters.sheet.open.contains(&part.label);
    let tokens = TextStyle { line_height: 10.0 * LEADING, ..mono(10.0) };
    let tokens = text(format!("{} tokens", grouped(part.tokens as u64))).font(tokens).color(theme.faint).nowrap();
    let label = text(part.label.as_str()).font(TextStyle { line_height: 13.5 * LEADING, ..body(13.5, 400.0) });
    let label = label.color(theme.soft).group_color(theme.text).truncate().grow(1.0).min_w(0.0);
    let name = part.label.clone();
    let head = row()
        .key(format!("part {}", part.label))
        .w_full()
        .items_center()
        .gap(8.0)
        .px(2.0)
        .pt(9.0)
        .pb(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label(part.label.clone())
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| app.unfold_part(&name))
        .child(label)
        .child(tokens)
        .child(chevron(open, theme));
    let inside = open.then(|| match &part.texts[..] {
        [one] => reads(&one.text, theme).key("text").pt(10.0).px(2.0).pb(14.0),
        several => {
            let several = several.iter().enumerate().map(|(n, text)| greeting(app, n, text));
            col().key("greetings").w_full().children(several)
        }
    });
    col().key(part.label.clone()).w_full().child(head).children(inside)
}

fn chevron(open: bool, theme: &Theme) -> El {
    let turn = if open { 0.0 } else { -FRAC_PI_2 };
    let sign = icon(&icons::CHEVRON_DOWN, icons::TINY, theme.faint).rotate(turn);
    sign.rotate_motion(rune::Anim::new(Curve::tween(0.2, SETTLE)))
}

/// A card's text as it was typed.
fn reads(written: &Arc<str>, theme: &Theme) -> El {
    let font = TextStyle { line_height: 21.6, ..body(13.5, 400.0) };
    let written = text(&**written).font(font).color(theme.muted).wrap().wrap_anywhere();
    col().w_full().child(selectable(written, theme).w_full())
}

/// One of several ways to begin. How it goes on is only seen once somebody wants to know.
fn greeting(app: &App, n: usize, one: &Text) -> El {
    let theme = &app.look.theme;
    let open = app.characters.sheet.reading == Some(n);
    let line = |size: f32| TextStyle { line_height: size * 1.42, ..body(size, 400.0) };
    let small = |leading: f32| TextStyle { line_height: 9.5 * leading, ..mono(9.5) };
    let number = text(format!("{:02}", n + 1)).font(small(1.4)).font_features([(*b"tnum", 1)]).nowrap().w(22.0).mt(2.0);
    let number = number.color(if open { theme.accent } else { theme.faint });
    let about = if open {
        col().child(text(format!("Opening {}", n + 1)).font(line(13.5)).color(theme.text).nowrap())
    } else {
        let [first, second] = &one.begins;
        let second = (!second.is_empty())
            .then(|| text(second.as_str()).font(line(12.0)).color(theme.faint).w_full().truncate().mt(3.0));
        col().child(text(first.as_str()).font(line(13.5)).color(theme.soft).w_full().truncate()).children(second)
    };
    let tokens =
        text(grouped(one.tokens as u64)).font(small(LEADING)).font_features([(*b"tnum", 1)]).color(theme.faint);
    let head = row()
        .key(format!("opening {n}"))
        .w_full()
        .items_start()
        .gap(8.0)
        .pt(9.0)
        .pr(4.0)
        .pb(9.0)
        .pl(2.0)
        .cursor(Cursor::Pointer)
        .label(format!("Opening {}", n + 1))
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| app.read_greeting(n))
        .child(number)
        .child(about.grow(1.0).min_w(0.0))
        .child(tokens.nowrap().mt(2.0))
        .child(chevron(open, theme).mt(3.0));
    let head = if open {
        let edge = el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(2.0).fill(theme.accent);
        head.fill(theme.accent_soft).child(edge)
    } else {
        head.hover_fill(theme.hover).hover_motion(QUICK, QUICK)
    };
    let inside = open.then(|| reads(&one.text, theme).key("text").pt(1.0).pr(8.0).pb(18.0).pl(30.0));
    let below = [0.0, 0.0, 1.0, 0.0];
    col().w_full().pb(1.0).border_sides(below, theme.line).child(head).children(inside)
}
