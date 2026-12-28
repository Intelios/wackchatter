//! What is sent: how much of the request each part takes, and the prompts in their order.

use std::sync::LazyLock;

use rune::{Cursor, Curve, El, TextStyle, Tx, col, el, row, text};
use rune_kit::{Kit, SortableItem, SortableLiftStyle, SortableList, SortableMove};
use wackchatter_engine::Tune;
use wackchatter_engine::inspect::Source;
use wackchatter_story::draft::{Part, Prompt};
use wackchatter_story::random::Random;

use super::{PAGE, PROMPTS, dot, end};
use crate::app::App;
use crate::controls::{QUICK, heading, quiet, small_switch, tag};
use crate::find::Area;
use crate::icons::{self, icon};
use crate::inspect::{grouped, tone};
use crate::margin::Tool;
use crate::popup::shadow;
use crate::theme::{SETTLE, body, mono};

/// Only for how a list behaves. What it looks like is up to its rows.
static KIT: LazyLock<Kit> = LazyLock::new(|| Kit::neutral(true));

impl App {
    /// Every prompt in its order, with one that was just dropped somewhere already there.
    pub(super) fn prompts(&self) -> Vec<Prompt<'_>> {
        let mut prompts: Vec<_> = self.view.bench.draft.prompts().collect();
        if let Some((id, to)) = &self.preset.moved
            && let Some(at) = prompts.iter().position(|prompt| prompt.id == id)
        {
            let prompt = prompts.remove(at);
            prompts.insert(*to.min(&prompts.len()), prompt);
        }
        prompts
    }

    fn add_prompt(&mut self, notes: bool, tx: &mut Tx) {
        let kind = if notes { "documentation" } else { "custom" };
        let id = format!("{kind}-{}", Random::new().uuid());
        self.tune(Tune::Add { id: id.clone(), notes });
        self.turn_prompt(&id);
        tx.focus_when_shown(super::prompt::NAME, false);
    }

    /// The pointer came to a part of the request, or left it.
    fn point_at(&mut self, part: &str, on: bool) {
        if on {
            self.preset.hot = Some(part.to_owned());
        } else if self.preset.hot.as_deref() == Some(part) {
            self.preset.hot = None;
        }
    }
}

/// What a part of the request is, for the colour it has: who you are belongs to the card here.
fn kind(source: Source) -> Source {
    if source == Source::You { Source::Card } else { source }
}

/// How wide each part is in this much room: as wide as its share, and never too thin to be seen.
fn widths(parts: &[usize], room: f32) -> Vec<f32> {
    let mut thin = vec![false; parts.len()];
    loop {
        let left = room - thin.iter().filter(|thin| **thin).count() as f32 * LEAST;
        let total: usize = parts.iter().zip(&thin).filter(|(_, thin)| !**thin).map(|(part, _)| part).sum();
        let share = |part: usize| (part as f32 / total.max(1) as f32 * left).max(0.0);
        // Those that would be too thin get as much as it takes, and the others share what is left.
        let next: Vec<bool> = parts.iter().zip(&thin).map(|(part, thin)| *thin || share(*part) < LEAST).collect();
        if next == thin {
            return parts.iter().zip(&thin).map(|(part, thin)| if *thin { LEAST } else { share(*part) }).collect();
        }
        thin = next;
    }
}

const LEAST: f32 = 3.0;
const APART: f32 = 2.0;

/// How long the next request is, and what of.
pub fn context(app: &App, width: f32) -> El {
    let theme = &app.look.theme;
    let whole = col().key("context").w_full().gap(7.0);
    let bar = row().w_full().h(12.0).gap(APART).fill(theme.raised).clip_rounded(6.0);
    let small = |words: &str| text(words).font(mono(10.0)).color(theme.faint).nowrap();
    let Some(weight) = &app.view.bench.weight else {
        return whole.child(row().h(16.5).items_baseline().child(small("Counting…"))).child(bar);
    };
    let total = text(grouped(weight.total as u64)).font(mono(11.0)).color(theme.text).nowrap();
    let limit = match weight.window {
        _ if !weight.chat => "Open a chat to count the card and history".to_owned(),
        Some(window) => format!("limit {}", grouped(window)),
        // Nobody knows, and nothing is held back for it.
        None => String::new(),
    };
    let sent = row().items_baseline().gap(5.0).child(total).child(small("tokens sent"));
    let top = row().w_full().items_baseline().justify_between().gap(10.0).child(sent).child(small(&limit));

    let hot = app.preset.hot.as_deref();
    let tokens: Vec<usize> = weight.shares.iter().map(|share| share.tokens).collect();
    let widths = widths(&tokens, width - APART * tokens.len().saturating_sub(1) as f32);
    let parts = weight.shares.iter().zip(widths).map(|(share, width)| {
        let part = share.prompt.as_ref().unwrap_or(&share.name).clone();
        let lit = hot.is_none_or(|hot| *hot == part);
        el().key(format!("part {part}"))
            .h(12.0)
            .animated_width(width, Curve::tween(0.5, SETTLE))
            .fill(tone(kind(share.source), theme))
            .opacity(if lit { 1.0 } else { 0.35 })
            .opacity_motion(QUICK)
            .help(format!("{} · {} tokens", share.name, grouped(share.tokens as u64)))
            .on_hover_change(move |app: &mut App, on, _: &mut Tx| app.point_at(&part, on))
    });
    let kinds = [
        (Source::Preset, "Your prompts"),
        (Source::Card, "Card & persona"),
        (Source::Lore, "Lore"),
        (Source::Memory, "Memory"),
        (Source::History, "Chat history"),
    ];
    let there = |source: Source| weight.shares.iter().any(|share| kind(share.source) == source);
    let kinds = kinds.into_iter().filter(|(source, _)| there(*source)).map(|(source, name)| {
        let swatch = el().w(8.0).h(8.0).radius(3.0).fill(tone(source, theme));
        let name = text(name).font(body(11.5, 400.0)).color(theme.faint).nowrap();
        row().items_center().gap(5.0).child(swatch).child(name)
    });
    let kinds: Vec<El> = kinds.collect();
    let kinds = (!kinds.is_empty()).then(|| row().w_full().flex_wrap().gaps(4.0, 12.0).children(kinds));
    whole.child(top).child(bar.children(parts)).children(kinds)
}

/// The list, and what can be put into it.
pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let prompts = app.prompts();
    let sent = prompts.iter().filter(|prompt| !prompt.is_notes());
    let on = sent.clone().filter(|prompt| prompt.on).count();
    let items = prompts.iter().map(|prompt| {
        let (whole, parts) = one(app, prompt, false);
        let grip = el()
            .w(14.0)
            .h(24.0)
            .center()
            .cursor(Cursor::Grab)
            .role("button")
            .label(format!("Move {}", prompt.name))
            .child(icon(&icons::GRIP, 14.0, theme.faint).group_opacity(0.0, 0.8).group_motion(QUICK, QUICK));
        let accent = theme.accent;
        SortableItem::with_handle(prompt.id, prompt.name, move |handle| {
            whole.child(handle.bind(grip).focus_ring(2.0, 2.0, accent)).children(parts)
        })
    });
    let list = SortableList::new(PROMPTS)
        .label("What’s sent")
        .gap(1.0)
        .items(items)
        .scroll_viewport_key(PAGE)
        .clamp_drag_to_viewport(true)
        .lift_style(SortableLiftStyle::flat_with(1.0))
        .state(&app.preset.sorting, |app: &mut App| &mut app.preset.sorting)
        .on_move_tx(|app: &mut App, moved: SortableMove, _: &mut Tx| {
            // It stays where it was dropped, before the engine has heard of it.
            app.preset.moved = Some((moved.item_id.clone(), moved.to_index));
            app.tune(Tune::Move { prompt: moved.item_id, to: moved.to_index });
        })
        .build(&KIT);
    let add = |name: &'static str, notes: bool| {
        quiet(&icons::PLUS, name, theme.muted, theme)
            .on_press(move |app: &mut App, tx: &mut Tx| app.add_prompt(notes, tx))
    };
    let notes = add("Documentation", true).help("Notes for you and the Preset Co-Creator. Never sent.");
    col()
        .key("what is sent")
        .w_full()
        .gap(8.0)
        .child(heading("What’s sent", Some(format!("{on} of {} on", sent.count())), theme))
        .child(list)
        .child(row().w_full().flex_wrap().gap(6.0).child(add("Prompt", false)).child(notes))
}

/// Their names, beside one that is open.
pub fn rail(app: &App, place: El) -> El {
    let rows = app.prompts().into_iter().map(|prompt| {
        let (whole, parts) = one(app, &prompt, true);
        whole.key(format!("prompt {}", prompt.id)).children(parts)
    });
    place.label_static("What’s sent").gap(1.0).children(rows)
}

/// A prompt as a row, and what is in it. The list puts something to hold it by before that.
fn one(app: &App, prompt: &Prompt<'_>, rail: bool) -> (El, Vec<El>) {
    let theme = &app.look.theme;
    let (bench, state) = (&app.view.bench, &app.preset);
    let weight = bench.weight.as_ref();
    let tokens = weight.and_then(|weight| weight.prompts.get(prompt.id)).copied().unwrap_or(0);
    let share = weight.and_then(|weight| weight.shares.iter().find(|share| share.prompt.as_deref() == Some(prompt.id)));
    let (open, notes) = (state.open.as_deref() == Some(prompt.id), prompt.is_notes());
    let hot = state.hot.as_deref() == Some(prompt.id);

    let changed = bench.changes.has(prompt.id).then(|| dot(prompt.name, Part::Prompt(prompt.id.into()), theme));
    let (id, on) = (prompt.id.to_owned(), prompt.on);
    let switch = small_switch(on, theme).label(format!("Send {}", prompt.name));
    let switch = if notes {
        switch.disabled(true).opacity(0.35).cursor(Cursor::Default).help("Documentation is never sent.")
    } else {
        switch.on_press(move |app: &mut App, _: &mut Tx| app.put(format!("prompt/{id}/on"), !on))
    };
    let faded = if on { 1.0 } else { 0.45 };
    let font = if rail { body(13.0, 500.0) } else { body(13.5, 500.0) };
    let name = text(prompt.name).font(font).color(theme.text).truncate().shrink().min_w(0.0);
    let name = name.text_highlights(app.marks_in(Area::Tool(Tool::Preset), prompt.name));
    let role = (prompt.role != "system" && !notes).then(|| prompt.role.to_owned());
    let tags = [
        prompt.is_filled().then(|| ("marker".to_owned(), theme.faint)),
        notes.then(|| ("documentation".to_owned(), tone(Source::Card, theme))),
        prompt.depth.filter(|_| !notes).map(|depth| (format!("@{depth}"), theme.faint)),
        role.map(|role| (role, theme.faint)),
    ];
    let tags = tags.into_iter().flatten().filter(|_| !rail).map(|(words, ink)| tag(words, ink, theme));
    let id = prompt.id.to_owned();
    let main = row()
        .key("name")
        .grow(1.0)
        .min_w(0.0)
        .items_baseline()
        .gap(7.0)
        .py(4.0)
        .opacity(faded)
        .opacity_motion(QUICK)
        .cursor(Cursor::Pointer)
        .label(prompt.name)
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| app.turn_prompt(&id))
        .child(name)
        .children(tags);
    let count = (!rail).then(|| {
        let count = match tokens {
            _ if notes => "–".to_owned(),
            0 => String::new(),
            tokens => grouped(tokens as u64),
        };
        let font = TextStyle { line_height: 15.0, ..mono(10.0) };
        let count = text(count).font(font).font_features([(*b"tnum", 1)]).color(theme.faint).nowrap();
        end(count).min_w(40.0).opacity(faded).opacity_motion(QUICK)
    });
    let strip = el().w(4.0).h(22.0).radius(2.0);
    let strip = match share {
        Some(share) => strip.fill(tone(kind(share.source), theme)),
        None => strip,
    };

    let part = prompt.id.to_owned();
    let whole = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .pt(4.0)
        .pr(8.0)
        .pb(4.0)
        .pl(if rail { 6.0 } else { 2.0 })
        .radius(12.0)
        .hover_group()
        .on_hover_change(move |app: &mut App, on, _: &mut Tx| app.point_at(&part, on));
    let whole = if state.sorting.dragging_id() == Some(prompt.id) {
        whole.fill(theme.solid).box_shadow(shadow())
    } else if open {
        whole.fill(theme.accent_soft).border(1.0, theme.accent_line)
    } else {
        whole.fill(if hot { theme.hover } else { rune::Color::TRANSPARENT })
    };
    (whole, changed.into_iter().chain([switch, main]).chain(count).chain([strip]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_never_too_thin_to_be_seen() {
        assert_eq!(widths(&[100, 300], 80.0), [20.0, 60.0]);
        assert_eq!(widths(&[1, 1, 998], 106.0), [3.0, 3.0, 100.0]);
        assert_eq!(widths(&[], 100.0), [0.0; 0]);
        // One that only gets too thin once others have taken what they need.
        let all = widths(&[1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 40, 1000], 100.0);
        assert!(all.iter().all(|width| *width >= LEAST) && (all.iter().sum::<f32>() - 100.0).abs() < 0.01, "{all:?}");
    }
}
