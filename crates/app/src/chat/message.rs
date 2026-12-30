//! One turn of the conversation, a piece at a time.

use std::cell::Cell;
use std::f32::consts::PI;
use std::sync::Arc;

use rune::{
    Align, Anim, Color, Cursor, Curve, Cycle, Easing, Effect, El, Icon, ScrollSpec, Spring, TextEdit, TextStyle,
    Transition, Tx, Vec2, col, el, oklcha, row, text,
};
use wackchatter_engine::{Act, Ending, HiddenBy, Reasoning, Row};
use wackchatter_story::prompt::Kind;

use super::blocks::{After, Setting};
use super::editor;
use super::menu;
use super::notes;
use super::words::Voice;
use crate::app::App;
use crate::controls::{QUICK, words};
use crate::dates::Dates;
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::island::Marks;
use crate::popup::Popup;
use crate::theme::{GLIDE, SETTLE, Theme, body, display};

/// What somebody is changing about a message.
#[derive(Clone, Copy, Default)]
pub struct Edits<'a> {
    pub words: Option<(&'a App, &'a TextEdit)>,
    pub thoughts: Option<(&'a App, &'a TextEdit)>,
}

/// What a message is drawn with, whichever message it is.
#[derive(Clone, Copy)]
pub struct Sight<'a> {
    pub theme: &'a Theme,
    pub dates: &'a Dates,
    /// How wide the column of messages is.
    pub width: f32,
    /// What somebody looks for in it.
    pub marks: Marks<'a>,
}

/// How this one stands.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stance {
    /// The newest keeps its buttons in view, and is the one that can be written again.
    pub last: bool,
    /// Why nothing more can be asked for just now. Only the newest has buttons that would.
    pub wait: Option<Wait>,
    /// It is still being written.
    pub growing: bool,
    /// Its reasoning is unfolded.
    pub unfolded: bool,
    /// It has something to come in with.
    pub turned: Option<Turn>,
    /// Somebody jumped to it, and it is lit, or was and fades.
    pub lit: Option<bool>,
    /// Another press deletes it.
    pub armed: bool,
    /// Its portrait shows whose card it is, and whether it does so now.
    pub card: Option<bool>,
    /// The same for what the card's creator says about its greetings.
    pub notes: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Wait {
    /// Something is being written.
    Busy,
    /// Something is missing, in words.
    For(Arc<str>),
}

/// Something new in the chat that doesn't just appear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Turn {
    /// Tells one from the next.
    pub count: u32,
    pub way: Way,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    /// Another take, from the side it was on.
    Next,
    Previous,
    /// A reply that is shown once it is finished.
    Whole,
    /// What you have just said.
    Said,
}

impl Turn {
    /// Has something come in this way. Nothing else moves, and what was there before is gone.
    pub fn arrive(self, new: El) -> El {
        const SLIDE: f32 = 18.0;
        let (x, y, seconds, curve) = match self.way {
            Way::Next => (SLIDE, 0.0, 0.42, GLIDE),
            Way::Previous => (-SLIDE, 0.0, 0.42, GLIDE),
            Way::Whole => (0.0, 6.0, 0.5, SETTLE),
            Way::Said => (0.0, 40.0, 0.7, GLIDE),
        };
        let insertion = Effect { offset: Vec2::new(x, y), ..Effect::opacity(0.0) };
        new.key(format!("turn {}", self.count))
            .transition(Transition { insertion, ..Transition::none() })
            .transition_motion(Anim::new(Curve::tween(seconds, curve)), Anim::INSTANT)
            .enter_in_instant()
    }
}

/// Above and below every message.
const AROUND: f32 = 16.0;
/// Beside a portrait.
pub const BESIDE_FACE: f32 = 14.0;
/// What the name and the reasoning leave under them.
pub const UNDER_HEAD: f32 = 3.0;
const UNDER_REASONING: f32 = 8.0;
/// Room in the bubble your messages are in, with its line: beside the words, above and below.
const BUBBLE: [f32; 3] = [17.0, 11.0, 13.0];
const BUBBLE_CORNER: f32 = 18.0;
/// Which part of a message somebody edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Words,
    Thoughts,
}

impl Part {
    /// What is stored of it.
    pub fn of(self, said: &Row) -> Option<&Arc<str>> {
        match self {
            Self::Words => Some(&said.source),
            Self::Thoughts => said.reasoning.as_ref().map(|thoughts| &thoughts.source),
        }
    }
}

/// What a message hidden from the prompt fades to.
const HIDDEN: f32 = 0.4;
const TOOL: f32 = 30.0;
const TOOLS_ABOVE: f32 = 4.0;

/// Draws a piece of a message. The first has the face and the name, and the last the buttons. While
/// somebody edits its words, the first has all there is.
pub fn piece(said: &Arc<Row>, n: usize, stance: &Stance, edits: Edits<'_>, sight: Sight<'_>) -> El {
    let theme = sight.theme;
    let edited = edits.words.is_some();
    if edited && n > 0 {
        return el();
    }
    let (first, last) = (n == 0, edited || n + 1 == said.pieces.len());
    let faded = if said.hidden.is_some() { HIDDEN } else { 1.0 };
    let voice = Voice::new(&said.speaker.colors.speech, said.yours, theme);
    let texts = Cell::new(0);
    let mut setting = Setting::message(theme, &voice, &texts);
    (setting.growing, setting.marks) = (stance.growing, sight.marks);

    let width = sight.width - Size::MEDIUM.across - BESIDE_FACE - if said.yours { 2.0 * BUBBLE[0] } else { 0.0 };
    let blocks = &said.pieces[n];
    let above = if said.reasoning.is_some() { UNDER_REASONING } else { UNDER_HEAD };
    let before = n.checked_sub(1).and_then(|before| said.pieces[before].last());
    let words = match edits.words {
        Some((app, edit)) => vec![editor::view(app, said, Part::Words, edit).mt(above)],
        None => setting.draw(blocks, before.map_or(After::Else(above), After::Block), last, width),
    };
    // A last paragraph keeps the room under it, and the buttons' own disappears into it.
    let after = if last && !edited { blocks.last().map_or(above, |block| setting.after(block)) } else { 0.0 };

    let mut bubble = col().w_full();
    if first {
        bubble = bubble.child(head(said, sight));
        if let Some(thoughts) = &said.reasoning {
            let thoughts = if stance.growing {
                thinking(said, thoughts, sight)
            } else {
                reasoning(said, thoughts, stance, edits.thoughts, sight)
            };
            bubble = bubble.child(thoughts.mt(UNDER_HEAD).opacity(faded));
        }
    }
    let words = words.into_iter().map(|block| block.opacity(faded));
    bubble = match stance.turned.filter(|turn| turn.way != Way::Said) {
        Some(turn) => bubble.child(turn.arrive(col().w_full().children(words))),
        None => bubble.children(words),
    };
    if said.yours {
        bubble = framed(bubble, first, last, if edited { theme.me_line } else { theme.line }, theme);
        if said.hidden.is_some() {
            bubble = bubble.border_dash(3.0, 3.0);
        }
        bubble = bubble.pb(if last { BUBBLE[2] + after } else { 0.0 });
    }

    let mut inside = col().grow(1.0).min_w(0.0).child(bubble);
    if last && !stance.growing && !edited {
        let above = if said.yours { TOOLS_ABOVE } else { TOOLS_ABOVE.max(after) };
        inside = inside.child(tools(said, stance, theme).mt(above));
    }
    let whole = if stance.growing || edited {
        placed(said, first, last, stance, inside, theme)
    } else {
        let inside = menu::on_words(inside, said);
        menu::on_the_rest(placed(said, first, last, stance, inside, theme), said)
    };
    match stance.turned.filter(|turn| turn.way == Way::Said) {
        Some(turn) => col().w_full().child(turn.arrive(whole)),
        None => whole,
    }
}

/// How long a message takes to go dark again.
pub const FADES: f32 = 1.2;

/// The light behind a message somebody jumped to.
fn flash(lit: bool, first: bool, last: bool, theme: &Theme) -> El {
    const CORNER: f32 = 14.0;
    let (top, bottom) = (if first { CORNER } else { 0.0 }, if last { CORNER } else { 0.0 });
    let motion = if lit { Anim::INSTANT } else { Anim::new(Curve::tween(FADES, Easing::EASE)) };
    el().key("flash")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .corners([top, top, bottom, bottom])
        .fill(theme.accent_soft)
        .opacity(if lit { 1.0 } else { 0.0 })
        .opacity_motion(motion)
        .inert()
}

/// Puts a piece of a message where it goes: beside its face, or further down where there is none.
pub fn placed(said: &Row, first: bool, last: bool, stance: &Stance, inside: El, theme: &Theme) -> El {
    let flash = stance.lit.map(|lit| flash(lit, first, last, theme));
    let mut whole = row().w_full().items_start().hover_group_shared(&*said.id).children(flash);
    if first {
        let faded = if said.hidden.is_some() { HIDDEN } else { 1.0 };
        let portrait = face(theme, said.speaker.portrait.as_deref(), &said.name, said.yours, Size::MEDIUM);
        let portrait = match stance.card {
            Some(open) => shows_card(said, portrait, open, theme),
            None => portrait,
        };
        whole = whole.pt(AROUND).gap(BESIDE_FACE).child(portrait.opacity(faded));
    } else {
        whole = whole.pl(Size::MEDIUM.across + BESIDE_FACE);
    }
    whole.pb(if last { AROUND } else { 0.0 }).child(inside)
}

/// What a portrait is called that shows the card at a glance.
pub fn face_of(message: &str) -> String {
    format!("face {message}")
}

/// Has a portrait show the card of whoever it is.
fn shows_card(said: &Row, portrait: El, open: bool, theme: &Theme) -> El {
    const RING: f32 = 2.0;
    let across = Size::MEDIUM.across;
    let around = Some(-RING);
    let ring = el().pin(around, around, around, around).radius(across / 2.0 + RING).border(RING, theme.accent_line);
    let ring = if open { ring } else { ring.group_opacity(0.0, 1.0).group_motion(Anim::INSTANT, Anim::INSTANT) };
    let grows = Anim::new(Curve::tween(0.25, GLIDE));
    let id = Arc::clone(&said.id);
    let card = format!("{}'s card", said.name);
    el().key(face_of(&said.id))
        .size(across, across)
        .radius(across / 2.0)
        .hover_group()
        .hover_scale(1.06)
        .hover_motion(grows, grows)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .label(card.clone())
        .help(card)
        .expanded(open)
        .on_press(move |app: &mut App, tx: &mut Tx| app.glance_at(&id, tx))
        .child(portrait)
        .child(ring.inert())
}

/// The bubble around your words. One that is cut into pieces is open where they meet.
fn framed(bubble: El, first: bool, last: bool, around: Color, theme: &Theme) -> El {
    let (top, bottom) = (if first { BUBBLE_CORNER } else { 0.0 }, if last { BUBBLE_CORNER } else { 0.0 });
    let line = |drawn: bool| if drawn { 1.0 } else { 0.0 };
    bubble
        .px(BUBBLE[0])
        .pt(if first { BUBBLE[1] } else { 0.0 })
        .corners([top, top, bottom, bottom])
        .fill(theme.raised)
        .border_sides([line(first), 1.0, line(last), 1.0], around)
}

pub fn head(said: &Row, Sight { theme, dates, .. }: Sight<'_>) -> El {
    let small = body(12.0, 400.0);
    let name = text(said.name.as_str()).font(display(15.0, 650.0));
    // In a row of its own, so that all of it sits as the date does.
    let mut about = row().items_center().gap(10.0).min_w(0.0);
    let on_hover = |words: El| words.font(small).color(theme.faint).group_opacity(0.0, 1.0).group_motion(QUICK, QUICK);
    if let Some(sent) = said.sent
        && let (Some(short), Some(full)) = (dates.short(sent), dates.full(sent))
    {
        about = about.child(on_hover(text(short)).help(full));
    }
    if let Some(model) = &said.model {
        let help = match said.provider {
            Some(provider) => format!("{provider} · {model}"),
            None => model.clone(),
        };
        about = about.child(on_hover(text(model.as_str())).shrink().truncate().help(help));
    }
    let flag = |words: &'static str, color: Color, help: &'static str| text(words).font(small).color(color).help(help);
    if let Some(by) = said.hidden {
        let why = match by {
            HiddenBy::Summary => "Hidden because the summary covers it. Reveal it to send it again.",
            HiddenBy::Memory => "Hidden by a memory. Deleting or revealing that memory brings it back.",
            HiddenBy::Hand => "Hidden from the prompt by hand, shown here",
        };
        about = about.child(
            row().items_center().gap(5.0).child(icon(&icons::EYE_OFF, icons::TINY, theme.faint)).child(flag(
                "Hidden from the prompt",
                theme.faint,
                why,
            )),
        );
    }
    match said.ending {
        Some(Ending::CutShort) => {
            about = about.child(flag("Stopped early", theme.accent, "Generation stopped early"));
        }
        Some(Ending::Filtered) => {
            about = about.child(flag(
                "Filtered",
                theme.accent,
                "The provider's safety filter stopped this reply mid-sentence. \
                 The tokens spent were billed; continuing will not get past it.",
            ));
        }
        None => {}
    }
    let name = name.color(if said.yours { theme.me } else { theme.accent });
    row().w_full().items_baseline().gap(10.0).min_h(24.0).child(name).child(about)
}

/// 64 of the font's zeros, at 13.5 points: the widest thoughts get.
const WIDEST: f32 = 575.42;

/// How many words of thoughts there are.
fn count(thoughts: &Reasoning) -> String {
    if thoughts.words == 1 { "1 word".into() } else { format!("{} words", thoughts.words) }
}

/// The model's thoughts: one line, unfolded when it is asked for.
fn reasoning(
    said: &Row,
    thoughts: &Reasoning,
    stance: &Stance,
    edit: Option<(&App, &TextEdit)>,
    Sight { theme, width, .. }: Sight<'_>,
) -> El {
    const TALLEST: f32 = 320.0;
    const BAR: f32 = 2.0;
    let unfolded = stance.unfolded;
    let id = Arc::clone(&said.id);
    let fold = gist()
        .key("fold")
        .hover_group()
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, _: &mut Tx| app.unfold(&id))
        .child(icon(&icons::SPARK, icons::SMALL, theme.faint).group_color(theme.soft))
        .child(text("Reasoning").font(body(12.5, 600.0)).color(theme.faint).group_color(theme.soft))
        .child(text(count(thoughts)).font(body(12.5, 400.0)).color(theme.faint).group_color(theme.soft))
        .child(
            icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint)
                .group_color(theme.soft)
                .rotate(if unfolded { PI } else { 0.0 })
                .rotate_motion(Spring::new(0.35, 0.0)),
        );
    let mut block = col().w_full().child(fold);
    if let Some((app, edit)) = edit.filter(|_| unfolded) {
        return block.child(editor::view(app, said, Part::Thoughts, edit).mt(6.0));
    }
    if unfolded {
        let voice = Voice::new(&said.speaker.colors.speech, said.yours, theme).flat();
        let texts = Cell::new(0);
        let setting = Setting::reasoning(theme, &voice, &texts);
        let blocks: Vec<_> = thoughts.pieces.iter().flatten().cloned().collect();
        let widest = WIDEST.min(width - Size::MEDIUM.across - BESIDE_FACE);
        let [left, right] = [BAR + 16.0, 6.0];
        let after = blocks.last().map_or(0.0, |block| setting.after(block));
        let written = setting.draw(&blocks, After::Else(0.0), true, widest - left - right);
        let id = Arc::clone(&said.id);
        let edit = words("Edit reasoning", TextStyle { line_height: 20.0, ..body(12.5, 600.0) }, theme.muted)
            .on_press(move |app: &mut App, tx: &mut Tx| app.edit(&id, Part::Thoughts, tx));
        block = block.child(
            col()
                .key("thoughts")
                .w_full()
                .max_w(WIDEST)
                .pt(4.0)
                .pb(2.0)
                .gap(6.0)
                .child(
                    col()
                        .key("scroll")
                        .w_full()
                        .max_h(TALLEST)
                        .scroll(ScrollSpec { stick_bottom: false })
                        .border_sides([0.0, 0.0, 0.0, BAR], theme.accent_line)
                        .child(col().w_full().pl(left).pr(right).pt(2.0).pb(2.0 + after).children(written)),
                )
                .child(row().child(edit)),
        );
    }
    block
}

/// The line that says there are thoughts.
fn gist() -> El {
    /// The line it is on is a little taller than it is.
    const UNDER: f32 = 1.13;
    row().w_fit().items_center().gap(7.0).py(3.0).mb(UNDER)
}

/// Thoughts as they come: the last few lines of them, until there are words to read.
fn thinking(said: &Row, thoughts: &Reasoning, Sight { theme, .. }: Sight<'_>) -> El {
    const QUIET: TextStyle = TextStyle { line_height: 21.6, ..TextStyle::new(13.5, 400.0) };
    const TALLEST: f32 = 66.15;
    let label = body(12.5, 600.0);
    let still = !said.text.is_empty();
    let line = gist()
        .child(icon(&icons::SPARK, icons::SMALL, theme.faint))
        .child(if still { text("Reasoning").font(label).color(theme.faint) } else { glimmer("Thinking", label, theme) })
        .child(text(count(thoughts)).font(body(12.5, 400.0)).color(theme.faint));
    let block = col().w_full().child(line);
    if still {
        return block;
    }
    let newest = text(newest(&thoughts.text)).font(QUIET).color(theme.faint).wrap().wrap_anywhere().w_full();
    let window = col().w_full().max_w(WIDEST).max_h(TALLEST).pt(4.0).pb(2.0).justify_end().clip_y();
    block.child(window.mask_fade_y(0.45, 0.0).child(newest))
}

/// The end of some thoughts, and enough of it to fill the lines there are. All of a long one would
/// be laid out again with every word that comes.
pub fn newest(thoughts: &str) -> &str {
    const LINES: usize = 4;
    const ENOUGH: usize = 600;
    let thoughts = thoughts.trim();
    let breaks = thoughts.rmatch_indices('\n').enumerate();
    let start =
        breaks.skip_while(|(n, (at, _))| n + 1 < LINES && thoughts.len() - at < ENOUGH).map(|(_, (at, _))| at + 1);
    start.take(1).next().map_or(thoughts, |start| &thoughts[start..])
}

/// A word that a light keeps running through.
pub fn glimmer(word: &'static str, font: TextStyle, theme: &Theme) -> El {
    const LIGHT: &[(f32, f32)] = &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)];
    let letters = word.chars().count() as f32;
    row().label_static(word).children(word.chars().enumerate().map(|(n, letter)| {
        // The light is twice as wide as the word.
        let phase = (n as f32 + 0.5) / letters / 2.0;
        let light = Cycle { period: 1.4, phase, stops: LIGHT, still: 0.0, fps: Cycle::DISPLAY_RATE };
        let letter = || text(letter.to_string()).font(font);
        el().child(letter().color(theme.faint)).child(letter().color(theme.accent).absolute(0.0, 0.0).cycle(light))
    }))
}

/// The buttons under a message.
fn tools(said: &Row, stance: &Stance, theme: &Theme) -> El {
    let mut tools = row().items_center().gap(2.0).min_h(TOOL).ml(-6.0);
    if !stance.last {
        tools = tools.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK);
    }
    if stance.last && said.yours {
        tools = tools.child(ask(stance.wait.as_ref(), theme));
    }
    if stance.last && !said.yours {
        let write = |sign, label, kind| {
            let tool = tool(sign, label, theme);
            unless(stance.wait.as_ref(), tool, move |app, _| app.write(kind))
        };
        tools = tools
            .child(takes(said, stance, theme))
            .child(write(&icons::REFRESH, "Regenerate", Kind::Regenerate))
            .child(write(&icons::FORWARD, "Continue", Kind::Continue));
    }
    let (id, words) = (Arc::clone(&said.id), Arc::clone(&said.text));
    let edit = tool(&icons::PENCIL, "Edit", theme);
    let copy = tool(&icons::COPY, "Copy", theme);
    let more = Arc::clone(&said.id);
    tools
        .child(edit.on_press(move |app: &mut App, tx: &mut Tx| app.edit(&id, Part::Words, tx)))
        .child(copy.on_press(move |app: &mut App, tx: &mut Tx| app.copy(&words, tx)))
        .child(delete(said, stance, theme))
        .child(
            tool(&icons::MORE, "More: branch, hide", theme)
                .key(more_of(&said.id))
                .on_press(move |app: &mut App, _: &mut Tx| app.popup = Some(Popup::More(Arc::clone(&more)))),
        )
}

/// What the button that has more to do with a message is called.
pub fn more_of(message: &str) -> String {
    format!("more {message}")
}

fn tool(sign: &'static Icon, label: &'static str, theme: &Theme) -> El {
    plate(label, theme).w(TOOL).child(icon(sign, icons::SMALL, theme.faint).group_color(theme.text))
}

/// A button with nothing on it yet.
fn plate(label: &'static str, theme: &Theme) -> El {
    row()
        // They come and go, and none is to be taken for another.
        .key(label)
        .h(TOOL)
        .center()
        .radius(9.0)
        .hover_fill(theme.hover)
        .hover_group()
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        // Somebody may be in the middle of a sentence.
        .preserve_focus_on_press(true)
        .label_static(label)
        .help(label)
}

/// A button that does this, unless there is something to wait for. Then it says what.
fn unless(wait: Option<&Wait>, button: El, act: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    match wait {
        None => button.on_press(act),
        Some(wait) => {
            let button = button.disabled(true).opacity(0.35).hover_fill(Color::TRANSPARENT).cursor(Cursor::Default);
            if let Wait::For(why) = wait { button.help(&**why) } else { button }
        }
    }
}

/// One press asks, and the next one does it.
fn delete(said: &Row, stance: &Stance, theme: &Theme) -> El {
    let id = Arc::clone(&said.id);
    if stance.last && stance.wait == Some(Wait::Busy) {
        let why = Wait::For("Wait for the current reply to finish.".into());
        return unless(Some(&why), tool(&icons::TRASH, "Delete", theme), |_, _| {});
    }
    if !stance.armed {
        let arm = move |app: &mut App, _: &mut Tx| app.armed = Some(Arc::clone(&id));
        return tool(&icons::TRASH, "Delete", theme).key("delete").on_press(arm);
    }
    let what = match said.swipes {
        2.. if !said.yours => format!("Click again to delete. Removes all {} alternatives.", said.swipes),
        _ => "Click again to delete. This can\u{2019}t be undone.".into(),
    };
    let disarm = |app: &mut App, on_it: bool, _: &mut Tx| {
        if !on_it {
            app.armed = None;
        }
    };
    plate("Click again to delete", theme)
        .key("delete")
        .px(10.0)
        .fill(theme.danger_soft)
        .border(1.0, theme.danger)
        .help(what)
        .on_hover_change(disarm)
        .on_focus_change(disarm)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.armed = None;
            app.act(Act::Remove(Arc::clone(&id)));
        })
        .child(text("Delete?").font(body(12.0, 600.0)).color(theme.text))
}

/// Which take is showing, and the way to the others.
fn takes(said: &Row, stance: &Stance, theme: &Theme) -> El {
    let to = |take: usize| {
        let (message, from) = (Arc::clone(&said.id), said.swipe);
        move |app: &mut App, _: &mut Tx| app.turn(&message, from, take)
    };
    // Those that are there can be read without a model.
    let busy = stance.wait.as_ref().filter(|wait| **wait == Wait::Busy);
    let before = tool(&icons::CHEVRON_LEFT, "Previous alternative", theme);
    let before = match said.swipe.checked_sub(1) {
        Some(before_it) => unless(busy, before, to(before_it)),
        None => before.opacity(0.0).inert(),
    };
    let after = if said.swipe + 1 < said.swipes {
        unless(busy, tool(&icons::CHEVRON_RIGHT, "Next alternative", theme), to(said.swipe + 1))
    } else {
        let after = tool(&icons::CHEVRON_RIGHT, "Generate another alternative", theme);
        unless(stance.wait.as_ref(), after, |app, _| app.write(Kind::Swipe))
    };
    let count = TextStyle { features: "'tnum' 1", ..body(12.0, 400.0) };
    let notes = stance.notes.map(|open| {
        let id = Arc::clone(&said.id);
        let ink = if open { theme.text } else { theme.faint };
        plate("Creator notes", theme)
            .key(notes::button_of(&said.id))
            .w(25.0)
            .h(25.0)
            .hover_fill(Color::TRANSPARENT)
            .expanded(open)
            .on_press(move |app: &mut App, tx: &mut Tx| app.turn_notes(&id, tx))
            .child(icon(&icons::NOTES, icons::SMALL, ink).group_color(theme.text))
    });
    row()
        .key("takes")
        .items_center()
        .mr(6.0)
        .px(2.0)
        .radius(10.0)
        .fill(oklcha(1.0, 0.0, 0.0, 0.04))
        .children(notes)
        .child(before)
        .child(
            text(format!("{}/{}", said.swipe + 1, said.swipes))
                .font(count)
                .color(theme.muted)
                .min_w(34.0)
                .align(Align::Center),
        )
        .child(after)
}

fn ask(wait: Option<&Wait>, theme: &Theme) -> El {
    let ask = row()
        .key("ask")
        .h(TOOL)
        .items_center()
        .gap(6.0)
        .pl(10.0)
        .pr(12.0)
        .mr(6.0)
        .radius(TOOL / 2.0)
        .border(1.0, theme.me_line)
        .hover_fill(theme.me_soft)
        .cursor(Cursor::Pointer)
        .help("Generate a reply to this message")
        .child(icon(&icons::REFRESH, icons::SMALL, theme.me))
        .child(text("Get a reply").font(body(13.0, 600.0)).color(theme.me));
    unless(wait, ask, |app, _| app.write(Kind::Regenerate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_end_of_long_thoughts_is_laid_out() {
        assert_eq!(newest(" One\nTwo\n"), "One\nTwo");
        assert_eq!(newest("1\n2\n3\n4\n5\n6"), "3\n4\n5\n6");
        // The last line is long enough, but nobody sees where it starts.
        let long = "word ".repeat(200);
        assert_eq!(newest(&format!("1\n2\n{long}")), long.trim());
        assert_eq!(newest(&long), long.trim());
    }
}
