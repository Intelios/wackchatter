//! 3.x's icons: one family of strokes on a 24-point grid, in whatever colour the text around them
//! has.

use rune::{Color, El, Icon};

macro_rules! icons {
    ($stroke:literal; $($name:ident: $body:expr;)*) => {
        $(pub static $name: Icon = Icon {
            name: concat!("wc-", stringify!($name)),
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width=""#,
                $stroke,
                r#"">"#,
                $body,
                "</g>",
            ),
        };)*
    };
}

icons! { "1.7";
    HOME: r#"<path d="M4 11 12 4l8 7"/><path d="M6 9.5V20h12V9.5"/>"#;
    UNDO: r#"<path d="M8 5 4 9l4 4"/><path d="M4 9h9.5a5.5 5.5 0 0 1 0 11H10"/>"#;
    REDO: r#"<path d="m16 5 4 4-4 4"/><path d="M20 9h-9.5a5.5 5.5 0 0 0 0 11H14"/>"#;
    LIST: r#"<path d="M9 7h11M9 12h11M9 17h11"/><path d="M4.5 7h.01M4.5 12h.01M4.5 17h.01"/>"#;
    PLAY: r#"<path d="M8 5.5v13l10.5-6.5z"/>"#;
    RETURN: r#"<path d="M19 5.5v5a3 3 0 0 1-3 3H5"/><path d="m9 9.5-4 4 4 4"/>"#;
    STUDIO: r#"<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M4 10h16M10 10v10"/>"#;
    ARENA: r#"<path d="M6 4l6 6 6-6M6 20l6-6 6 6"/><path d="M4 12h16"/>"#;
    STATS: r#"<path d="M5 19V11M10 19V5M15 19v-6M20 19V8"/>"#;
    CHEVRON_DOWN: r#"<path d="m7 10 5 5 5-5"/>"#;
    CHEVRON_UP: r#"<path d="m7 14 5-5 5 5"/>"#;
    CHEVRON_LEFT: r#"<path d="m14 6-6 6 6 6"/>"#;
    CHEVRON_RIGHT: r#"<path d="m10 6 6 6-6 6"/>"#;
    RESTORE: r#"<path d="M4 12a8 8 0 1 0 3-6.2"/><path d="M4 4v4h4"/>"#;
    REWIND: r#"<path d="M11 7 5 12l6 5zM19 7l-6 5 6 5z"/>"#;
    MEMORY: r#"<circle cx="12" cy="12" r="2.5"/><circle cx="5.5" cy="6.5" r="1.8"/><circle cx="18.5" cy="7" r="1.8"/><circle cx="17.5" cy="18" r="1.8"/><circle cx="6" cy="17.5" r="1.8"/><path d="m7 7.8 3.2 2.7M17 8.3l-3.3 2.5M16.3 16.7 13.8 13.8M7.4 16.4l2.8-2.6"/>"#;
    REFRESH: r#"<path d="M19 12a7 7 0 1 1-2.1-5"/><path d="M19 4.5V9h-4.5"/>"#;
    FORWARD: r#"<path d="M5 12h11M12 7l5 5-5 5M20 6v12"/>"#;
    PENCIL: r#"<path d="M5 19h3.5L19 8.5 15.5 5 5 15.5z"/>"#;
    COPY: r#"<rect x="8.5" y="8.5" width="11" height="11" rx="2.2"/><path d="M15.5 8.5V6.7a2.2 2.2 0 0 0-2.2-2.2H6.7a2.2 2.2 0 0 0-2.2 2.2v6.6a2.2 2.2 0 0 0 2.2 2.2h1.8"/>"#;
    TRASH: r#"<path d="M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12"/>"#;
    CUT: r#"<circle cx="7" cy="17.5" r="2.5"/><circle cx="17" cy="17.5" r="2.5"/><path d="M8.4 15.4 16 4.5M15.6 15.4 8 4.5"/>"#;
    PASTE: r#"<path d="M9 6H7.2A2.2 2.2 0 0 0 5 8.2v9.1a2.2 2.2 0 0 0 2.2 2.2h9.6a2.2 2.2 0 0 0 2.2-2.2V8.2A2.2 2.2 0 0 0 16.8 6H15"/><rect x="9" y="4" width="6" height="4" rx="1.4"/><path d="M9 12.5h6M9 16h3.5"/>"#;
    LINK: r#"<path d="M10.2 13.8a3.6 3.6 0 0 0 5.1 0l3-3a3.6 3.6 0 0 0-5.1-5.1l-1 1"/><path d="M13.8 10.2a3.6 3.6 0 0 0-5.1 0l-3 3a3.6 3.6 0 0 0 5.1 5.1l1-1"/>"#;
    LEAVE: r#"<path d="M13.5 5H19v5.5M19 5l-8.5 8.5"/><path d="M17 14v3.3a1.7 1.7 0 0 1-1.7 1.7H6.7A1.7 1.7 0 0 1 5 17.3V8.7A1.7 1.7 0 0 1 6.7 7H10"/>"#;
    MORE: r#"<circle cx="6" cy="12" r="1.3" fill="currentColor"/><circle cx="12" cy="12" r="1.3" fill="currentColor"/><circle cx="18" cy="12" r="1.3" fill="currentColor"/>"#;
    EYE_OFF: r#"<path d="M4 4l16 16"/><path d="M9.9 5.2A9.6 9.6 0 0 1 12 5c5 0 8.5 4.5 9 7-.2 1-1 2.5-2.3 3.9M6.4 6.6C4.4 8 3.3 10.4 3 12c.5 2.5 4 7 9 7 1.6 0 3-.4 4.2-1"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/>"#;
    SPARK: r#"<path d="M12 3.5 13.8 9 19.5 10.5 13.8 12 12 17.5 10.2 12 4.5 10.5 10.2 9z"/><path d="M18.5 16v4M16.5 18h4"/>"#;
    EYE: r#"<path d="M3 12c.5-2.5 4-7 9-7s8.5 4.5 9 7c-.5 2.5-4 7-9 7s-8.5-4.5-9-7z"/><circle cx="12" cy="12" r="3"/>"#;
    BRANCH: r#"<circle cx="7" cy="5.5" r="1.8"/><circle cx="7" cy="18.5" r="1.8"/><circle cx="17" cy="8" r="1.8"/><path d="M7 7.3v9.4M17 9.8c0 4-6 3-9.2 6.8"/>"#;
    ALERT: r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5v5.5M12 16.2v.3"/>"#;
    CLOSE: r#"<path d="M6 6l12 12M18 6 6 18"/>"#;
    PLUS: r#"<path d="M12 5v14M5 12h14"/>"#;
    SEND: r#"<path d="M12 19V5M6 11l6-6 6 6"/>"#;
    STOP: r#"<rect x="6" y="6" width="12" height="12" rx="2.5" fill="currentColor" stroke="none"/>"#;
    MASK: r#"<path d="M4 6c5 1.5 11 1.5 16 0v5c0 5-3.6 8-8 8s-8-3-8-8z"/><path d="M8.5 11.5c.8-.6 1.7-.6 2.5 0M13 11.5c.8-.6 1.7-.6 2.5 0M9.5 15c1.6 1 3.4 1 5 0"/>"#;
    COMPASS: r#"<circle cx="12" cy="12" r="8.5"/><path d="m15.5 8.5-2 5-5 2 2-5z"/>"#;
    GUIDED_SWIPE: r#"<path d="M4 12h10M10 7l5 5-5 5"/><path d="M19 5v14"/>"#;
    PIN: r#"<path d="M9 4h6l-1 5 3 3H7l3-3z"/><path d="M12 12v8"/>"#;
    BOLT: r#"<path d="M13 3 5 14h6l-1 7 8-11h-6z"/>"#;
    BOOK: r#"<path d="M5 4.5h9.5a3 3 0 0 1 3 3V20H8a3 3 0 0 1-3-3z"/><path d="M5 17a3 3 0 0 1 3-3h9.5"/>"#;
    INSPECT: r#"<path d="M4 6h16M4 12h10M4 18h7"/><circle cx="17.5" cy="16.5" r="2.5"/><path d="m19.4 18.4 1.6 1.6"/>"#;
    SEARCH: r#"<circle cx="11" cy="11" r="6"/><path d="m20 20-4.5-4.5"/>"#;
    CHAT: r#"<path d="M5 5.5h14a1.5 1.5 0 0 1 1.5 1.5v8.5a1.5 1.5 0 0 1-1.5 1.5h-8l-4.5 3.5V17H5a1.5 1.5 0 0 1-1.5-1.5V7A1.5 1.5 0 0 1 5 5.5z"/>"#;
    CHIP: r#"<rect x="6.5" y="6.5" width="11" height="11" rx="2"/><path d="M9.5 3.5v3M14.5 3.5v3M9.5 17.5v3M14.5 17.5v3M3.5 9.5h3M3.5 14.5h3M17.5 9.5h3M17.5 14.5h3"/>"#;
    STAR: r#"<path d="m12 4 2.4 5 5.4.6-4 3.7 1.1 5.4L12 16l-4.9 2.7 1.1-5.4-4-3.7 5.4-.6z"/>"#;
    STARRED: r#"<path fill="currentColor" d="m12 4 2.4 5 5.4.6-4 3.7 1.1 5.4L12 16l-4.9 2.7 1.1-5.4-4-3.7 5.4-.6z"/>"#;
    PLUG: r#"<path d="M9 3v5M15 3v5M7 8h10v3a5 5 0 0 1-10 0z"/><path d="M12 16v5"/>"#;
    GEAR: r#"<circle cx="12" cy="12" r="3"/><path d="M12 3v2.2M12 18.8V21M3 12h2.2M18.8 12H21M5.6 5.6l1.6 1.6M16.8 16.8l1.6 1.6M5.6 18.4l1.6-1.6M16.8 7.2l1.6-1.6"/>"#;
    CHECK: r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#;
    LINES: r#"<path d="M5 6h14M5 12h10M5 18h14"/>"#;
    SLIDERS: r#"<path d="M4 7h10M18 7h2M4 12h4M12 12h8M4 17h12"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="17" r="2"/>"#;
    DOWNLOAD: r#"<path d="M12 4v11M7 10l5 5 5-5M5 19h14"/>"#;
    UPLOAD: r#"<path d="M12 20V9M7 14l5-5 5 5M5 5h14"/>"#;
    GRIP: r#"<g fill="currentColor" stroke="none"><circle cx="7.9" cy="5.1" r="1.8"/><circle cx="16.1" cy="5.1" r="1.8"/><circle cx="7.9" cy="12" r="1.8"/><circle cx="16.1" cy="12" r="1.8"/><circle cx="7.9" cy="18.9" r="1.8"/><circle cx="16.1" cy="18.9" r="1.8"/></g>"#;
    PERSONA: r#"<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="10" r="3"/><path d="M6.5 18.2c1.2-2.2 3.2-3.2 5.5-3.2s4.3 1 5.5 3.2"/>"#;
    LAYERS: r#"<path d="m12 4 8 4.2-8 4.3-8-4.3z"/><path d="m4.5 12.3 7.5 4 7.5-4"/><path d="m4.5 16 7.5 4 7.5-4"/>"#;
    SPARKLES: r#"<path d="M9 4l1.5 4.5L15 10l-4.5 1.5L9 16l-1.5-4.5L3 10l4.5-1.5z"/><path d="M17 13l.8 2.2L20 16l-2.2.8L17 19l-.8-2.2L14 16l2.2-.8z"/>"#;
    TICK: r#"<path stroke-width="3.8" stroke-linecap="butt" d="m5.5 12.5 4.2 4.6L18 6.5"/>"#;
    CARD: r#"<rect x="3.5" y="5.5" width="17" height="13" rx="2.5"/><circle cx="9" cy="11" r="2"/><path d="M6 15.5c.6-1.3 1.7-2 3-2s2.4.7 3 2M14 10h4M14 13.5h3"/>"#;
    USERS: r#"<circle cx="9" cy="8" r="3.2"/><path d="M3.5 19c.6-3.2 3-5 5.5-5s4.9 1.8 5.5 5"/><circle cx="17" cy="9" r="2.5"/><path d="M16 14.2c2.3.2 4 1.8 4.5 4.8"/>"#;
}

// The family before that one, which 3.x still had in the list of characters and a few other places.
icons! { "1.75";
    NOTES: r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5"/><path d="M12 7.75h.01"/>"#;
    BOX: r#"<path d="M4 8l8-4 8 4v8l-8 4-8-4z"/><path d="M4 8l8 4 8-4M12 12v8"/>"#;
    BRUSH: r#"<path d="M14 4l6 6-8 8H6v-6z"/><path d="M4 20l2-2"/>"#;
    FOLDER: r#"<path d="M3 7.5A1.5 1.5 0 0 1 4.5 6h4l2 2.5h9A1.5 1.5 0 0 1 21 10v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18Z"/>"#;
    UNFOLD: r#"<path d="m9 18 6-6-6-6"/>"#;
    IMPORT: r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 9 5-5 5 5"/><path d="M12 4v12"/>"#;
    EDIT: r#"<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/>"#;
    DOTS: r#"<g fill="currentColor"><circle cx="5" cy="12" r="1.25"/><circle cx="12" cy="12" r="1.25"/><circle cx="19" cy="12" r="1.25"/></g>"#;
    EARNED: r#"<path fill="currentColor" d="M12 3.5 14.8 9l6 .9-4.35 4.2 1 6L12 17.2l-5.45 2.9 1-6L3.2 9.9l6-.9Z"/>"#;
    UNEARNED: r#"<path d="M12 3.5 14.8 9l6 .9-4.35 4.2 1 6L12 17.2l-5.45 2.9 1-6L3.2 9.9l6-.9Z"/>"#;
}

/// On its own.
pub const MEDIUM: f32 = 18.0;
/// Inside a button or beside small text.
pub const SMALL: f32 = 15.0;
/// Beside the smallest.
pub const TINY: f32 = 12.0;

pub fn icon(icon: &'static Icon, size: f32, color: Color) -> El {
    rune::icon(icon, size).color(color)
}
