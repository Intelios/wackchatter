//! What the island is made of once it is opened: headings, things to pick from, and small print.

use rune::{Anim, Cursor, El, Icon, ScrollSpec, Shadow, TextEdit, TextStyle, col, el, oklcha, row, text, text_input};
use wackchatter_engine::Speaker;

use super::over;
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::theme::{Theme, body};

/// What comes next, and what else there is to say about it.
pub fn head(title: &str, more: Option<El>, theme: &Theme) -> El {
    let font = TextStyle { tracking: 0.92, ..body(11.5, 600.0) };
    let title = text(title.to_uppercase()).font(font).color(theme.faint).truncate().shrink();
    row().w_full().min_w(0.0).items_center().justify_between().gap(12.0).pt(4.0).px(6.0).child(title).children(more)
}

/// Beside a heading.
pub fn note(words: impl Into<String>, theme: &Theme) -> El {
    text(words.into()).font(body(11.5, 400.0)).color(theme.faint).nowrap()
}

/// Under everything else.
pub fn foot(words: impl Into<String>, theme: &Theme) -> El {
    text(words.into()).font(body(12.0, 400.0)).color(theme.faint).wrap().shrink().min_w(0.0)
}

pub fn feet(children: impl IntoIterator<Item = El>) -> El {
    row().w_full().items_center().justify_between().gap(8.0).pt(2.0).px(4.0).children(children)
}

/// What is typed to look for something. What comes of it is up to whoever has it.
pub fn field(edit: &TextEdit, key: &'static str, label: &'static str, hint: &'static str, theme: &Theme) -> El {
    text_input(edit, TextStyle { line_height: 22.5, ..body(15.0, 400.0) })
        .key(key)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .label_static(label)
}

/// The box around it.
pub fn seek(field: El, end: Option<El>, theme: &Theme) -> El {
    row()
        .w_full()
        .h(44.0)
        .items_center()
        .gap(10.0)
        .px(13.0)
        .radius(14.0)
        .fill(oklcha(1.0, 0.0, 0.0, 0.05))
        .border(1.0, oklcha(1.0, 0.0, 0.0, 0.06))
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .child(icon(&icons::SEARCH, icons::MEDIUM, theme.muted))
        .child(field)
        .children(end)
}

/// Things to pick from, as many as there are.
pub fn list(tallest: f32) -> El {
    col().key("list").w_full().max_h(tallest).gap(2.0).scroll(ScrollSpec { stick_bottom: false })
}

/// One of them. What is over it, and what comes of pressing it, is up to whoever lists it.
pub fn option(sign: El, title: &str, about: &str, end: Option<El>, theme: &Theme) -> El {
    let title = text(title).font(TextStyle { line_height: 16.9, ..body(13.5, 500.0) }).color(theme.text).truncate();
    let about = (!about.is_empty())
        .then(|| text(about).font(TextStyle { line_height: 14.4, ..body(11.5, 400.0) }).color(theme.muted).truncate());
    row()
        .w_full()
        .items_center()
        .gap(11.0)
        .px(10.0)
        .py(8.0)
        .radius(12.0)
        .cursor(Cursor::Pointer)
        .child(sign)
        .child(col().grow(1.0).min_w(0.0).child(title).children(about))
        .children(end)
}

/// Lights it up under the pointer.
pub fn hovers(option: El) -> El {
    option.hover_fill(over()).hover_motion(Anim::INSTANT, Anim::INSTANT)
}

/// Before one that has no face.
pub fn sign(sign: &'static Icon, theme: &Theme) -> El {
    el().w(30.0).h(30.0).center().radius(9.0).fill(oklcha(1.0, 0.0, 0.0, 0.05)).child(icon(
        sign,
        icons::SMALL,
        theme.muted,
    ))
}

pub fn face_of(who: &Speaker, yours: bool, theme: &Theme) -> El {
    face(theme, who.portrait.as_deref(), &who.name, yours, Size::SMALL)
}

/// At the end of the one that is picked already.
pub fn tick(theme: &Theme) -> El {
    icon(&icons::CHECK, icons::SMALL, theme.accent)
}

/// At the end, in the smallest print.
pub fn end(words: impl Into<String>, theme: &Theme) -> El {
    text(words.into()).font(body(11.0, 400.0)).color(theme.faint).nowrap()
}

/// A pill to press, which takes the character's colour under the pointer.
pub fn pill(sign: &'static Icon, label: &str, theme: &Theme) -> El {
    round(theme)
        .hover_group()
        .hover_border(theme.accent_line)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .child(icon(sign, icons::SMALL, theme.soft).group_color(theme.accent))
        .child(text(label).font(body(12.5, 400.0)).color(theme.soft).group_color(theme.accent).nowrap())
        .label(label)
}

/// The same once it has been pressed, when another press does something for good.
pub fn armed_pill(sign: &'static Icon, label: &str, theme: &Theme) -> El {
    let label_ = text(label).font(body(12.5, 400.0)).color(theme.text).nowrap();
    armed(round(theme), theme).child(icon(sign, icons::SMALL, theme.text)).child(label_).label(label)
}

fn round(theme: &Theme) -> El {
    const TALL: f32 = 32.0;
    row()
        .h(TALL)
        .items_center()
        .gap(6.0)
        .px(13.0)
        .radius(TALL / 2.0)
        .border(1.0, theme.line_strong)
        .cursor(Cursor::Pointer)
}

/// Red, for what asks once more before it is done.
pub fn armed(button: El, theme: &Theme) -> El {
    let line = Shadow { spread: 2.0, color: theme.danger, inset: true, ..Shadow::default() };
    button.fill(theme.danger_soft).border(1.0, theme.danger).box_shadow(line)
}

/// So many of something, in words.
pub fn count(many: usize, of: &str) -> String {
    let number = many.to_string();
    let mut grouped = String::new();
    for (n, digit) in number.chars().enumerate() {
        if n > 0 && (number.len() - n).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{grouped} {of}{}", if many == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::count;

    #[test]
    fn a_large_number_is_easy_to_read() {
        assert_eq!(count(1, "message"), "1 message");
        assert_eq!(count(0, "message"), "0 messages");
        assert_eq!(count(600, "message"), "600 messages");
        assert_eq!(count(10_000, "message"), "10,000 messages");
        assert_eq!(count(1_234_567, "message"), "1,234,567 messages");
    }
}
