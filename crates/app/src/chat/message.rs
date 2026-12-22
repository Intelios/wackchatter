//! One turn of the conversation, a piece at a time.

use std::cell::Cell;
use std::f32::consts::PI;
use std::sync::Arc;

use rune::{
    Align, Anim, Color, Cursor, Curve, Easing, Effect, El, Icon, ScrollSpec, Spring, TextStyle, Transition, Tx, Vec2,
    col, oklcha, row, text,
};
use wackchatter_engine::{Ending, HiddenBy, Reasoning, Row};

use super::blocks::{After, Setting};
use super::words::Voice;
use crate::app::App;
use crate::dates::Dates;
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::theme::{Theme, body, display};

/// What a message is drawn with, whichever message it is.
#[derive(Clone, Copy)]
pub struct Sight<'a> {
    pub theme: &'a Theme,
    pub dates: &'a Dates,
    /// How wide the column of messages is.
    pub width: f32,
}

/// How this one stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stance {
    /// The newest keeps its buttons in view.
    pub last: bool,
    /// Its reasoning is unfolded.
    pub unfolded: bool,
    /// It has just shown another take.
    pub turned: Option<Turn>,
}

/// A change from one take of a message to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Turn {
    /// Tells one from the next.
    pub count: u32,
    pub way: Way,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    Next,
    Previous,
}

impl Turn {
    /// The new words slide in from the side they were on. Nothing else moves, and the old ones are
    /// gone.
    fn arrive(self, words: El) -> El {
        const SLIDE: f32 = 18.0;
        const ARRIVE: Anim = Anim::new(Curve::tween(0.42, Easing::cubic(0.32, 0.72, 0.0, 1.0)));
        let from = if self.way == Way::Next { SLIDE } else { -SLIDE };
        let insertion = Effect { offset: Vec2::new(from, 0.0), ..Effect::opacity(0.0) };
        words
            .key(format!("turn {}", self.count))
            .transition(Transition { insertion, ..Transition::none() })
            .transition_motion(ARRIVE, Anim::INSTANT)
            .enter_in_instant()
    }
}

/// Above and below every message.
const AROUND: f32 = 16.0;
/// Beside a portrait.
const BESIDE_FACE: f32 = 14.0;
/// What the name and the reasoning leave under them.
const UNDER_HEAD: f32 = 3.0;
const UNDER_REASONING: f32 = 8.0;
/// Room in the bubble your messages are in, with its line: beside the words, above and below.
const BUBBLE: [f32; 3] = [17.0, 11.0, 13.0];
const BUBBLE_CORNER: f32 = 18.0;
/// What a message hidden from the prompt fades to.
const HIDDEN: f32 = 0.4;
/// Things that turn up under the pointer.
const QUICK: Anim = Anim::new(Curve::tween(0.2, Easing::EASE));
const TOOL: f32 = 30.0;
const TOOLS_ABOVE: f32 = 4.0;

/// Draws a piece of a message. The first has the face and the name, and the last the buttons.
pub fn piece(said: &Arc<Row>, n: usize, stance: Stance, sight: Sight<'_>) -> El {
    let theme = sight.theme;
    let (first, last) = (n == 0, n + 1 == said.pieces.len());
    let faded = if said.hidden.is_some() { HIDDEN } else { 1.0 };
    let voice = Voice::new(&said.speaker.colors.speech, said.yours, theme);
    let texts = Cell::new(0);
    let setting = Setting::message(theme, &voice, &texts);

    let beside = Size::MEDIUM.across + BESIDE_FACE;
    let width = sight.width - beside - if said.yours { 2.0 * BUBBLE[0] } else { 0.0 };
    let blocks = &said.pieces[n];
    let above = if said.reasoning.is_some() { UNDER_REASONING } else { UNDER_HEAD };
    let before = n.checked_sub(1).and_then(|before| said.pieces[before].last());
    let words = setting.draw(blocks, before.map_or(After::Else(above), After::Block), last, width);
    // A last paragraph keeps the room under it, and the buttons' own disappears into it.
    let after = if last { blocks.last().map_or(above, |block| setting.after(block)) } else { 0.0 };

    let mut bubble = col().w_full();
    if first {
        bubble = bubble.child(head(said, sight));
        if let Some(thoughts) = &said.reasoning {
            let thoughts = reasoning(said, thoughts, stance.unfolded, sight);
            bubble = bubble.child(thoughts.mt(UNDER_HEAD).opacity(faded));
        }
    }
    let words = words.into_iter().map(|block| block.opacity(faded));
    bubble = match stance.turned {
        Some(turn) => bubble.child(turn.arrive(col().w_full().children(words))),
        None => bubble.children(words),
    };
    if said.yours {
        bubble = framed(bubble, first, last, theme);
        if said.hidden.is_some() {
            bubble = bubble.border_dash(3.0, 3.0);
        }
        bubble = bubble.pb(if last { BUBBLE[2] + after } else { 0.0 });
    }

    let mut inside = col().grow(1.0).min_w(0.0).child(bubble);
    if last {
        let above = if said.yours { TOOLS_ABOVE } else { TOOLS_ABOVE.max(after) };
        inside = inside.child(tools(said, stance, theme).mt(above));
    }
    let mut whole = row().w_full().items_start().hover_group_shared(&*said.id);
    if first {
        let portrait = face(theme, said.speaker.portrait.as_deref(), &said.name, said.yours, Size::MEDIUM);
        whole = whole.pt(AROUND).gap(BESIDE_FACE).child(portrait.opacity(faded));
    } else {
        whole = whole.pl(beside);
    }
    whole.pb(if last { AROUND } else { 0.0 }).child(inside)
}

/// The bubble around your words. One that is cut into pieces is open where they meet.
fn framed(bubble: El, first: bool, last: bool, theme: &Theme) -> El {
    let (top, bottom) = (if first { BUBBLE_CORNER } else { 0.0 }, if last { BUBBLE_CORNER } else { 0.0 });
    let line = |drawn: bool| if drawn { 1.0 } else { 0.0 };
    bubble
        .px(BUBBLE[0])
        .pt(if first { BUBBLE[1] } else { 0.0 })
        .corners([top, top, bottom, bottom])
        .fill(theme.raised)
        .border_sides([line(first), 1.0, line(last), 1.0], theme.line)
}

fn head(said: &Row, Sight { theme, dates, .. }: Sight<'_>) -> El {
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

/// The model's thoughts: one line, unfolded when it is asked for.
fn reasoning(said: &Row, thoughts: &Reasoning, unfolded: bool, Sight { theme, width, .. }: Sight<'_>) -> El {
    /// 64 of the font's zeros, at 13.5 points.
    const WIDEST: f32 = 575.42;
    const TALLEST: f32 = 320.0;
    const BAR: f32 = 2.0;
    /// The line it is on is a little taller than it is.
    const UNDER: f32 = 1.13;
    let quiet = |weight: f32| body(12.5, weight);
    let words_in = if thoughts.words == 1 { "1 word".into() } else { format!("{} words", thoughts.words) };
    let id = Arc::clone(&said.id);
    let fold = row()
        .key("fold")
        .w_fit()
        .items_center()
        .gap(7.0)
        .py(3.0)
        .mb(UNDER)
        .hover_group()
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, _: &mut Tx| app.unfold(&id))
        .child(icon(&icons::SPARK, icons::SMALL, theme.faint).group_color(theme.soft))
        .child(text("Reasoning").font(quiet(600.0)).color(theme.faint).group_color(theme.soft))
        .child(text(words_in).font(quiet(400.0)).color(theme.faint).group_color(theme.soft))
        .child(
            icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint)
                .group_color(theme.soft)
                .rotate(if unfolded { PI } else { 0.0 })
                .rotate_motion(Spring::new(0.35, 0.0)),
        );
    let mut block = col().w_full().child(fold);
    if unfolded {
        let voice = Voice::new(&said.speaker.colors.speech, said.yours, theme).flat();
        let texts = Cell::new(0);
        let setting = Setting::reasoning(theme, &voice, &texts);
        let blocks: Vec<_> = thoughts.pieces.iter().flatten().cloned().collect();
        let widest = WIDEST.min(width - Size::MEDIUM.across - BESIDE_FACE);
        let [left, right] = [BAR + 16.0, 6.0];
        let after = blocks.last().map_or(0.0, |block| setting.after(block));
        let written = setting.draw(&blocks, After::Else(0.0), true, widest - left - right);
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
                .child(text("Edit reasoning").font(TextStyle { line_height: 20.0, ..quiet(600.0) }).color(theme.muted)),
        );
    }
    block
}

/// The buttons under a message.
fn tools(said: &Row, stance: Stance, theme: &Theme) -> El {
    let mut tools = row().items_center().gap(2.0).min_h(TOOL).ml(-6.0);
    if !stance.last {
        tools = tools.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK);
    }
    if stance.last && said.yours {
        tools = tools.child(ask(theme));
    }
    if stance.last && !said.yours {
        tools = tools.child(takes(said, theme)).child(tool(&icons::REFRESH, "Regenerate", theme)).child(tool(
            &icons::FORWARD,
            "Continue",
            theme,
        ));
    }
    let words = Arc::clone(&said.text);
    tools
        .child(tool(&icons::PENCIL, "Edit", theme))
        .child(tool(&icons::COPY, "Copy", theme).on_press(move |_: &mut App, tx: &mut Tx| tx.copy(&*words)))
        .child(tool(&icons::TRASH, "Delete", theme))
        .child(tool(&icons::MORE, "More: branch, hide", theme))
}

fn tool(sign: &'static Icon, label: &'static str, theme: &Theme) -> El {
    row()
        .size(TOOL, TOOL)
        .center()
        .radius(9.0)
        .hover_fill(theme.hover)
        .hover_group()
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .help(label)
        .child(icon(sign, icons::SMALL, theme.faint).group_color(theme.text))
}

/// Which take is showing, and the way to the others.
fn takes(said: &Row, theme: &Theme) -> El {
    let to = |take: usize| {
        let (message, from) = (Arc::clone(&said.id), said.swipe);
        move |app: &mut App, _: &mut Tx| app.turn(&message, from, take)
    };
    let mut before = tool(&icons::CHEVRON_LEFT, "Previous alternative", theme);
    before = if said.swipe == 0 { before.opacity(0.0).inert() } else { before.on_press(to(said.swipe - 1)) };
    let mut after = tool(&icons::CHEVRON_RIGHT, "Next alternative", theme);
    if said.swipe + 1 < said.swipes {
        after = after.on_press(to(said.swipe + 1));
    }
    let count = TextStyle { features: "'tnum' 1", ..body(12.0, 400.0) };
    row()
        .items_center()
        .mr(6.0)
        .px(2.0)
        .radius(10.0)
        .fill(oklcha(1.0, 0.0, 0.0, 0.04))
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

fn ask(theme: &Theme) -> El {
    row()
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
        .child(text("Get a reply").font(body(13.0, 600.0)).color(theme.me))
}
