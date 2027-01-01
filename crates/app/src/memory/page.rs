//! What a summary says, as a page to read. Each part of it can be written over by itself.

use std::sync::Arc;

use rune::{
    Beat, Color, Cursor, Easing, El, Key, KeyEvent, Sequence, Shadow, Span, TextEdit, TextStyle, Tx, col, el, rich,
    row, text, text_input,
};
use wackchatter_engine::Remember;
use wackchatter_engine::memory::{Line, Recollection, Section};
use wackchatter_story::memory::{Bit, Change, with_section};

use super::coverage::{changed, new};
use super::ends;
use crate::app::App;
use crate::controls::{QUICK, hint};
use crate::icons::{self, icon};
use crate::spelling::spelled;
use crate::theme::{LEADING, Theme, body, display};

const FIELD: &str = "memory text";
const LINE: TextStyle = TextStyle { line_height: 13.5 * LEADING, ..body(13.5, 400.0) };

/// A part of it that somebody writes over.
pub struct Writing {
    chat: Arc<str>,
    title: Option<Arc<str>>,
    /// Where it was among the others.
    place: usize,
    edit: TextEdit,
}

impl Writing {
    /// Whether it is this one. The summary may have been written again meanwhile, with its parts in
    /// other places.
    fn is_of(&self, chat: Option<&Arc<str>>, all: &[Section], n: usize) -> bool {
        let there = |n: usize| all.get(n).is_some_and(|section| section.title == self.title);
        let place = if there(self.place) { Some(self.place) } else { (0..all.len()).find(|n| there(*n)) };
        chat == Some(&self.chat) && place == Some(n)
    }
}

impl App {
    fn write_memory(&mut self, place: usize, tx: &mut Tx) {
        let Some(memory) = &self.view.memory else { return };
        let section = memory.versions.first().and_then(|now| now.sections.get(place));
        let (title, body) = section.map(|section| (section.title.clone(), &*section.body)).unwrap_or_default();
        let (chat, edit) = (Arc::clone(&memory.chat), TextEdit::new(body));
        self.memory.writing = Some(Writing { chat, title, place, edit });
        tx.focus_when_shown(FIELD, false);
    }

    /// Has the summary say what was written, unless one is being written right now.
    fn wrote_memory(&mut self, place: usize) {
        let running = self.view.chat.as_ref().is_some_and(|chat| chat.remembering.is_some());
        let (Some(memory), false) = (&self.view.memory, running) else { return };
        let Some(writing) = self.memory.writing.take() else { return };
        let text = memory.versions.first().map_or("", |now| &now.text);
        let text = if text.trim().is_empty() {
            writing.edit.text.to_string()
        } else {
            with_section(text, place, &writing.edit.text)
        };
        self.remember(Remember::Write(text));
    }
}

/// `now` is whether this is the version that counts, which is the only one to write in.
pub fn view(app: &App, shown: &Recollection, now: bool, running: bool) -> El {
    let theme = &app.look.theme;
    let id = app.view.chat.as_ref().map(|chat| &chat.chat);
    let lit = (now && app.memory.changes).then_some(app.memory.glows);
    let writing = app.memory.writing.as_ref().filter(|_| now);
    let part = |(n, section): (usize, &Section)| {
        let writing = writing.filter(|writing| writing.is_of(id, &shown.sections, n));
        let (title, may) = (section.title.as_ref(), now && !running && writing.is_none());
        let head = head(title, n, may, theme);
        let inside = match writing {
            Some(writing) => vec![field(app, writing, n, running)],
            None => blocks(&section.lines, lit, theme),
        };
        col().key(format!("part {n}")).w_full().hover_group().gap(5.0).children(head).children(inside)
    };
    let parts: Vec<El> = shown.sections.iter().enumerate().map(part).collect();
    let parts = if !parts.is_empty() {
        parts
    } else if let Some(writing) = writing.filter(|writing| Some(&writing.chat) == id) {
        vec![field(app, writing, 0, running)]
    } else {
        let none = hint("No memory yet.", theme).py(8.0);
        let write = head(None, 0, now && !running, theme);
        vec![col().key("none").w_full().hover_group().children(write).child(none)]
    };
    col().key("memory says").w_full().gap(16.0).opacity(if running { 0.55 } else { 1.0 }).children(parts)
}

/// What a part is about, and the way to write in it.
fn head(title: Option<&Arc<str>>, n: usize, may: bool, theme: &Theme) -> Option<El> {
    const TALL: f32 = 26.0;
    let label = title.map_or_else(|| "Edit the memory".to_owned(), |title| format!("Edit {title}"));
    let pencil = may.then(|| {
        el().key("edit")
            .w(TALL)
            .h(TALL)
            .center()
            .radius(TALL / 2.0)
            .group_opacity(0.0, 1.0)
            .group_motion(QUICK, QUICK)
            .hover_group()
            .hover_fill(theme.hover)
            .cursor(Cursor::Pointer)
            .help(label.clone())
            .label(label)
            .on_press(move |app: &mut App, tx: &mut Tx| app.write_memory(n, tx))
            .child(icon(&icons::PENCIL, icons::TINY, theme.faint).group_color(theme.text))
    });
    let Some(title) = title else {
        // It takes no room of its own.
        let pencil = pencil?.pin(None, Some(0.0), Some(0.0), None).paint_order(1);
        return Some(pencil);
    };
    let font = TextStyle { tracking: -0.08, line_height: 20.8, ..display(16.0, 700.0) };
    let title = text(&**title).font(font).color(theme.text).wrap().grow(1.0).min_w(0.0).shrink();
    Some(row().key("title").w_full().min_h(TALL).items_center().gap(8.0).child(title.selectable(true)).children(pencil))
}

/// Its lines, those of a list closer together.
fn blocks(lines: &[Line], lit: Option<u32>, theme: &Theme) -> Vec<El> {
    let mut blocks = Vec::new();
    for lines in lines.chunk_by(|one, next| one.item && next.item) {
        let all = lines.iter().map(|line| words(line, lit, theme));
        let list = lines[0].item;
        let block = col().w_full().gap(3.0);
        blocks.push(if list { block.pl(16.0).children(all) } else { block.children(all) });
    }
    blocks
}

fn words(line: &Line, lit: Option<u32>, theme: &Theme) -> El {
    const GLOWS: &[Beat] = &[Beat::new(0.0), Beat::new(1.6).opacity(0.0).easing(Easing::EASE_OUT)];
    let span = |(range, bit): &(std::ops::Range<usize>, Bit)| {
        let span = Span::new(range.start, range.end);
        match bit {
            Bit::Strong => span.weight(600.0).color(theme.text),
            Bit::Slanted => span.italic(),
        }
    };
    let said = rich(&*line.text, line.bits.iter().map(span).collect()).font(LINE).color(theme.soft);
    let behind = |fill: Color| el().pin(Some(-6.0), Some(0.0), Some(-6.0), Some(0.0)).radius(6.0).fill(fill).inert();
    let ink = match line.change {
        Some(Change::New) => Some(new(0.13)),
        Some(Change::Changed) => Some(changed(0.16)),
        None => None,
    };
    let ink = ink.filter(|_| lit.is_some());
    let glow = lit.filter(|glows| ink.is_some() && *glows > 0).map(|glows| {
        let light = Shadow { blur: 18.0, color: theme.accent_line, ..Shadow::default() };
        behind(theme.accent_soft)
            .key(format!("glow {glows}"))
            .box_shadow(light)
            .opacity(0.0)
            .sequence(Sequence::new(GLOWS))
    });
    let dot = line.item.then(|| el().absolute(-14.0, 7.6).w(5.0).h(5.0).radius(2.5).fill(theme.faint).inert());
    el().w_full()
        .children(ink.map(|ink| behind(ink).key("changed")))
        .children(glow)
        .children(dot)
        .child(said.key("says").wrap().w_full().min_w(0.0).selectable(true))
}

fn field(app: &App, writing: &Writing, n: usize, running: bool) -> El {
    let theme = &app.look.theme;
    let name = writing.title.as_deref().unwrap_or("Memory").to_owned();
    let field = text_input(&writing.edit, TextStyle { line_height: 20.15, ..body(13.0, 400.0) })
        .key(FIELD)
        .w_full()
        .min_w(0.0)
        .min_h(90.0)
        .px(12.0)
        .py(10.0)
        .wrap_anywhere()
        .radius(12.0)
        .fill(theme.raised)
        .border(1.0, theme.accent_line)
        .no_focus_ring()
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .return_inserts_newline(true)
        .label(name)
        .on_submit(move |app: &mut App, _: &mut Tx| app.wrote_memory(n))
        .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let leave = event.key == Key::Escape;
            if leave {
                app.memory.writing = None;
            }
            leave
        });
    let field = spelled(
        field,
        app,
        FIELD,
        &writing.edit,
        |app| app.memory.writing.as_mut().map(|writing| &mut writing.edit),
        |_, _| {},
    );
    let done = move |app: &mut App, _: &mut Tx| app.wrote_memory(n);
    let ends = ends(theme, running, |app, _| app.memory.writing = None, done);
    col().key("writing").w_full().gap(5.0).child(field).child(ends)
}
