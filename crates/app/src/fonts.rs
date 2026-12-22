//! The faces the app is set in. Both come with it, so it looks the same on every Mac.

/// Instrument Sans for everything, Bricolage Grotesque for names and titles.
pub static FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/instrument-sans-latin-wght-normal.woff2"),
    include_bytes!("../assets/fonts/instrument-sans-latin-ext-wght-normal.woff2"),
    include_bytes!("../assets/fonts/bricolage-grotesque-latin-opsz-normal.woff2"),
    include_bytes!("../assets/fonts/bricolage-grotesque-latin-ext-opsz-normal.woff2"),
    include_bytes!("../assets/fonts/bricolage-grotesque-vietnamese-opsz-normal.woff2"),
];

/// Text, and code.
pub const FAMILIES: (&str, &str) = ("Instrument Sans", "ui-monospace");
