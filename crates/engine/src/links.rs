//! The links that lead here from elsewhere, which is how TokenTrail opens somebody's card.
//! `docs/tokentrail-integration.md` has their shape.

use url::Url;

/// What such a link begins with.
pub const SCHEME: &str = "wackchatter";
/// Longer than any name of a file can be, or an id.
const LONGEST: usize = 2048;

/// A link to something in a library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// What the library goes by ([`crate::Safe::goes_by`]).
    pub library: String,
    pub to: Destination,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    /// Wherever somebody is.
    Here,
    Chat(String),
    /// Somebody, by the name of their card's file.
    Character(String),
}

impl Link {
    /// Reads one. Anybody can write a link, so it can only ever lead somewhere: whatever else is in
    /// it is left out, and one that is made to look like ours is none.
    pub fn read(link: &str) -> Option<Self> {
        let url = Url::parse(link).ok()?;
        let ours = url.scheme() == SCHEME && url.host_str().is_some_and(|host| host.eq_ignore_ascii_case("open"));
        if !ours || !matches!(url.path(), "" | "/") || !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        let part = |name: &str| {
            let (_, value) = url.query_pairs().find(|(key, _)| key == name)?;
            (!value.is_empty() && value.len() <= LONGEST).then(|| value.into_owned())
        };
        let chat = part("chat").map(Destination::Chat);
        let to = chat.or_else(|| part("character").map(Destination::Character)).unwrap_or(Destination::Here);
        Some(Self { library: part("library")?, to })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(link: &str) -> Option<(String, Destination)> {
        Link::read(link).map(|link| (link.library, link.to))
    }

    #[test]
    fn a_link_leads_to_a_library_and_to_a_chat_or_somebody_in_it() {
        let library = "2026-01-02T03:04:05.678Z".to_owned();
        let begins = "wackchatter://open?library=2026-01-02T03%3A04%3A05.678Z";
        assert_eq!(read(begins), Some((library.clone(), Destination::Here)));
        assert_eq!(read(&format!("{begins}&chat=a+b")), Some((library.clone(), Destination::Chat("a b".into()))));
        let somebody = Destination::Character("A & É.png".into());
        // Spaces are written in two ways.
        for name in ["A%20%26%20%C3%89.png", "A+%26+%C3%89.png"] {
            assert_eq!(read(&format!("{begins}&character={name}")), Some((library.clone(), somebody.clone())));
        }
        let both = format!("{begins}&character=A.png&chat=b");
        assert_eq!(read(&both), Some((library, Destination::Chat("b".into()))), "the chat says more");
    }

    #[test]
    fn nothing_else_is_taken_for_one() {
        for link in [
            "",
            "wackchatter://open",
            "wackchatter://open?library=",
            "wackchatter://delete?library=a",
            "wackchatter://open/../delete?library=a",
            "wackchatter://somebody@open?library=a",
            "tokentrail://open?library=a",
            "file:///etc/passwd?library=a",
        ] {
            assert_eq!(read(link), None, "{link}");
        }
        let long = "x".repeat(LONGEST + 1);
        assert_eq!(read(&format!("wackchatter://open?library={long}")), None);
        assert_eq!(
            read(&format!("wackchatter://open?library=a&path=/etc&chat={long}&do=delete")),
            Some(("a".into(), Destination::Here))
        );
        let twice = read("wackchatter://open?library=a&library=b&chat=c&chat=d");
        assert_eq!(twice, Some(("a".into(), Destination::Chat("c".into()))), "the first one counts");
    }
}
