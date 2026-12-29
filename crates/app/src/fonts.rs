//! The faces the app is set in. Both come with it, so it looks the same on every Mac.

/// Instrument Sans for everything, Bricolage Grotesque for names and titles. The first has italics of
/// its own, where 3.x leaned its upright letters over.
pub static FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/instrument-sans-latin-wght-normal.woff2"),
    include_bytes!("../assets/fonts/instrument-sans-latin-ext-wght-normal.woff2"),
    include_bytes!("../assets/fonts/instrument-sans-latin-wght-italic.woff2"),
    include_bytes!("../assets/fonts/instrument-sans-latin-ext-wght-italic.woff2"),
    include_bytes!("../assets/fonts/bricolage-grotesque-latin-opsz-normal.woff2"),
    include_bytes!("../assets/fonts/bricolage-grotesque-latin-ext-opsz-normal.woff2"),
    include_bytes!("../assets/fonts/bricolage-grotesque-vietnamese-opsz-normal.woff2"),
];

/// Text, and code. Chromium has always found Menlo for 3.3's list of code faces, on every Mac.
pub const FAMILIES: (&str, &str) = ("Instrument Sans", "Menlo");
