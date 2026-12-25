//! What a card costs, and the few things that are wrong with it. Each leads to where it is.

use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};
use wackchatter_engine::studio::Crafted;
use wackchatter_story::card::work::{Problem, Section};

use crate::app::App;
use crate::controls::scrolls;
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::theme::{Theme, body, display};

pub fn view(open: &Crafted, wide: f32, theme: &Theme) -> El {
    let cost = &open.cost;
    let lore = cost.lore.iter().map(|weight| weight.tokens).max().unwrap_or(0);
    let always = cost.always.iter().map(|weight| weight.tokens).max().unwrap_or(0);
    let most = always.max(lore).max(cost.longest_greeting).max(1);
    let bar =
        |label: &str, tokens: usize, section: Section, quiet: bool| bar(label, tokens, most, section, quiet, theme);

    let wrong = match open.problems.len() {
        0 => None,
        1 => Some("One thing to fix".to_owned()),
        many => Some(format!("{many} things to fix")),
    };
    let wrong = wrong.map(|title| {
        let all = open.problems.iter().enumerate().map(|(n, one)| problem(n, one, theme));
        group("wrong", &title, theme).children(all)
    });
    let big = TextStyle { tracking: -0.8, line_height: 40.0, ..display(40.0, 760.0) };
    let number = text(grouped(cost.total as u64)).font(big).font_features([(*b"tnum", 1)]).color(theme.text).nowrap();
    let words = text("tokens").font(body(12.0, 400.0)).color(theme.faint).nowrap();
    let sent = group("always sent", "Always sent", theme)
        .child(row().items_baseline().gap(6.0).mb(4.0).child(number).child(words))
        .children(cost.always.iter().map(|weight| bar(&weight.label, weight.tokens, weight.section, false)));
    let opening = group("opening", "Opening", theme)
        .child(bar("First message", cost.first_message, Section::Greetings, true))
        .child(bar("Longest greeting", cost.longest_greeting, Section::Greetings, true));
    let fires = (!cost.lore.is_empty()).then(|| {
        let all = cost.lore.iter().map(|weight| bar(&weight.label, weight.tokens, weight.section, true));
        group("lore", "Lore, when it fires", theme).children(all)
    });
    let page = col().key("side").w(wide).h_full().gap(24.0).pt(8.0).pr(20.0).pb(20.0).pl(12.0);
    let page = page.role("complementary").label_static("What the card costs");
    scrolls(page.children(wrong).child(sent).child(opening).children(fires), theme)
}

fn group(key: &'static str, title: &str, theme: &Theme) -> El {
    let font = TextStyle { tracking: 0.92, line_height: 17.25, ..body(11.5, 500.0) };
    col().key(key).w_full().gap(8.0).child(text(title.to_uppercase()).font(font).color(theme.faint).nowrap())
}

/// A part of the card, with how much of the largest one it takes.
fn bar(label: &str, tokens: usize, most: usize, section: Section, quiet: bool, theme: &Theme) -> El {
    let font = TextStyle { line_height: 19.5, ..body(13.0, 400.0) };
    let name = text(label.to_owned()).font(font).color(theme.soft).group_color(theme.text);
    let number = text(grouped(tokens as u64)).font(body(12.0, 400.0)).font_features([(*b"tnum", 1)]);
    let share = tokens as f32 / most as f32;
    let ink = if quiet { theme.muted.alpha(0.55) } else { theme.accent };
    let filled = el().h_full().w_frac(share).radius(2.0).fill(ink);
    col()
        .w_full()
        .gap(4.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label(format!("{label}: {tokens} tokens"))
        .on_press(move |app: &mut App, _: &mut Tx| app.show_section(section))
        .child(
            row()
                .w_full()
                .items_baseline()
                .gap(10.0)
                .child(name.truncate().grow(1.0).min_w(0.0))
                .child(number.color(theme.muted).nowrap()),
        )
        .child(el().w_full().h(4.0).radius(2.0).clip_rounded(2.0).fill(theme.raised).child(filled))
}

fn problem(n: usize, one: &Problem, theme: &Theme) -> El {
    let section = one.section;
    let words = TextStyle { line_height: 19.5, ..body(13.0, 400.0) };
    let words = text(one.text.clone()).font(words).color(theme.text).wrap().wrap_anywhere();
    let at = TextStyle { line_height: 17.25, ..body(11.5, 400.0) };
    let at = text(one.at.clone()).font(at).color(theme.muted).wrap();
    row()
        .key(format!("problem {n}"))
        .w_full()
        .items_start()
        .gap(8.0)
        .px(10.0)
        .py(9.0)
        .radius(12.0)
        .fill(theme.danger_soft)
        .border(1.0, theme.danger_line)
        .cursor(Cursor::Pointer)
        .label(format!("{} {}", one.text, one.at))
        .on_press(move |app: &mut App, _: &mut Tx| app.show_section(section))
        .child(icon(&icons::ALERT, icons::SMALL, theme.danger).mt(2.0))
        .child(col().grow(1.0).min_w(0.0).child(words).child(at))
}
