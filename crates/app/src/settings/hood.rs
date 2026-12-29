//! The machinery, and what this is.

use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};
use wackchatter_engine::models::LOGOS;

use super::{Place, found, group, lede};
use crate::app::App;
use crate::controls::{chevron, few, scrolls, setting, small_switch};
use crate::theme::{Theme, body, display, mono};

/// How tokens can be counted, as the settings have it and as people read it.
const COUNTERS: [(&str, &str); 3] = [("auto", "Auto"), ("o200k_base", "o200k"), ("cl100k_base", "cl100k")];

const NEWS: [&str; 6] = [
    "An app of its own, with no server and no browser",
    "A new Home, with everybody you talk to side by side",
    "A whole chat in one scroll, from its first message to its last",
    "Replies go on when you leave a chat, in several at once",
    "Every model’s real context, price and reasoning levels",
    "Rain, snow and the rest are back behind the chat",
];

/// Whoever made these asks for their words to come with them.
const LICENCES: [(&str, &str); 3] = [
    ("Instrument Sans", include_str!("../../assets/fonts/LICENSE-instrument-sans.txt")),
    ("Bricolage Grotesque", include_str!("../../assets/fonts/LICENSE-bricolage-grotesque.txt")),
    ("The makers’ logos, by Lobe Icons", LOGOS),
];

/// What somebody unfolded.
#[derive(Default)]
pub struct Hood {
    news: bool,
    licences: bool,
}

impl App {
    /// For the pictures of it.
    #[cfg(any(debug_assertions, test))]
    pub fn unfold_hood(&mut self) {
        self.settings.hood = Hood { news: true, licences: true };
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let desk = &app.view.desk;
    let counters = COUNTERS.map(|(key, name)| (name, *desk.tokenizer == *key));
    let counters = few("Token counter", counters, theme, |app, n, _| app.set_to("tokenizerEncoding", COUNTERS[n].0));
    let about = "Exact for OpenAI models, an estimate everywhere else";
    let counter = group(app, Place::Counter, "", None).child(setting("Token counter", about, counters, theme));

    let logs = desk.logs;
    let switch = small_switch(logs, theme)
        .label_static("Record usage for TokenTrail")
        .on_press(move |app: &mut App, _: &mut Tx| app.set_to("usageLog", !logs));
    let about = "Every reply’s tokens, kept on this Mac in ~/.wackchatter/usage";
    let usage = group(app, Place::Usage, "", None);
    let usage = usage.child(setting("Record usage for TokenTrail", about, switch, theme));
    col()
        .w_full()
        .gap(20.0)
        .child(lede("The machinery. Rarely touched.", theme))
        .child(col().w_full().gap(8.0).child(counter).child(usage))
        .child(this(app))
}

/// What this is, what it can do since the last one, and whose work is in it.
fn this(app: &App) -> El {
    let theme = &app.look.theme;
    let hood = &app.settings.hood;
    let font = TextStyle { tracking: -0.22, line_height: 33.0, ..display(22.0, 750.0) };
    let name = text(concat!("WackChatter ", env!("CARGO_PKG_VERSION"))).font(font).color(theme.text);
    let font = TextStyle { line_height: 18.75, ..body(12.5, 400.0) };
    let news = hood.news.then(|| {
        let line = move |line: &'static str| {
            let dot = el().w(4.0).h(4.0).mt(7.5).radius(2.0).fill(theme.muted);
            let words = text(line).font(font).color(theme.muted).wrap().shrink().min_w(0.0);
            row().w_full().items_start().gap(9.0).pl(3.0).child(dot).child(words)
        };
        col().key("news").w_full().gap(4.0).children(NEWS.map(line))
    });
    let licences = hood.licences.then(|| {
        let small = TextStyle { line_height: 15.0, ..mono(10.0) };
        let all = LICENCES.into_iter().flat_map(|(whose, words)| {
            // The lines end where they do for a terminal. Here they are as wide as there is room.
            let words = words.split("\n\n").map(|part| {
                let words = part.split_whitespace().filter(|word| !word.starts_with("---"));
                words.collect::<Vec<_>>().join(" ")
            });
            let words = words.map(move |part| text(part).font(small).color(theme.faint).wrap().w_full());
            std::iter::once(text(whose).font(body(12.5, 600.0)).color(theme.soft).mt(6.0)).chain(words)
        });
        let inside = col().w_full().gap(7.0).px(14.0).py(8.0).children(all).selectable(true);
        let page = scrolls(col().w_full().grow(1.0).min_h(0.0), theme).key("licences to read").child(inside);
        col().key("licences").w_full().h(280.0).radius(12.0).clip_rounded(12.0).fill(theme.raised).child(page)
    });
    found(app, Place::Version)
        .gap(12.0)
        .pt(19.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.line)
        .child(name)
        .child(line("What’s new in 4.0", hood.news, theme).on_press(|app: &mut App, _: &mut Tx| {
            app.settings.hood.news = !app.settings.hood.news;
        }))
        .children(news)
        .child(line("Whose work is in it", hood.licences, theme).on_press(|app: &mut App, _: &mut Tx| {
            app.settings.hood.licences = !app.settings.hood.licences;
        }))
        .children(licences)
}

/// Unfolds what is under it.
fn line(name: &'static str, open: bool, theme: &Theme) -> El {
    row()
        .key(name)
        .items_center()
        .gap(6.0)
        .cursor(Cursor::Pointer)
        .hover_group()
        .label_static(name)
        .expanded(open)
        .child(chevron(open, theme.muted))
        .child(text(name).font(body(12.5, 400.0)).color(theme.muted).group_color(theme.text))
}
