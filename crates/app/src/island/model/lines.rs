//! The lines of the model picker: what is on offer, and under which headings.
//!
//! Favourites come first and never fold, then the ones picked last, then every connection. One with
//! a lot on offer from many makers has a folded heading for each of them. A search opens and
//! flattens all of it, and offers what was typed as an id: a server may not say what it has.

use std::collections::HashMap;
use std::sync::Arc;

use wackchatter_engine::models::{Market, Offer, Price, Source};
use wackchatter_library::Pick;

/// A list at least this long, most of which say who made them, has a heading for each maker.
const MANY: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Head(Head),
    /// Something to say about a connection instead of its models, or before them.
    Note {
        key: String,
        words: String,
    },
    Model(Choice),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// What the settings remember it by, once somebody folded or unfolded it.
    pub key: String,
    pub title: Arc<str>,
    pub count: usize,
    pub open: bool,
    /// Whether it can be folded at all.
    pub folds: bool,
    /// It is under another one.
    pub inner: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub key: String,
    pub offer: Offer,
    /// What to say under its name.
    pub about: String,
    pub starred: bool,
    /// It is under a maker's heading.
    pub inner: bool,
}

impl Line {
    pub fn key(&self) -> &str {
        match self {
            Self::Head(Head { key, .. }) | Self::Note { key, .. } | Self::Model(Choice { key, .. }) => key,
        }
    }

    pub fn pick(&self) -> Option<&Pick> {
        match self {
            Self::Model(choice) => Some(&choice.offer.pick),
            Self::Head(_) | Self::Note { .. } => None,
        }
    }
}

/// What a connection is called where its models are listed among others.
fn called(source: &Source) -> String {
    let name = &source.connection.name;
    if source.here { format!("{name}, on this Mac") } else { name.clone() }
}

/// Everything there is to pick from, or what matches all the words that were typed.
pub fn lines(market: &Market, typed: &str) -> Vec<Line> {
    let typed = typed.trim();
    let words: Vec<String> = typed.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let searching = !words.is_empty();
    let matches = |offer: &Offer, source: &Source| {
        if !searching {
            return true;
        }
        let all = format!("{} {} {}", offer.name, offer.pick.model, source.connection.name).to_lowercase();
        words.iter().all(|word| all.contains(word))
    };
    let starred = |pick: &Pick| market.favorites.iter().any(|offer| offer.pick == *pick);
    let open = |key: &str, first: bool| searching || market.folds.get(key).copied().unwrap_or(first);
    let mut lines = Vec::new();

    let mut few = |key: &str, title: &str, offers: &[Offer], folds: bool| {
        let found: Vec<Choice> = offers
            .iter()
            .filter_map(|offer| {
                let source = market.source(&offer.pick.connection).filter(|source| matches(offer, source))?;
                let Pick { connection, model } = &offer.pick;
                let mut about = called(source);
                // Two of one name are told apart by their ids.
                if offer.alike {
                    about = format!("{about} · {model}");
                }
                let key = format!("{key} {connection} {model}");
                Some(Choice { key, offer: offer.clone(), about, starred: starred(&offer.pick), inner: false })
            })
            .collect();
        if found.is_empty() {
            return;
        }
        let open = open(key, true) || !folds;
        let folds = folds && !searching;
        let (key, title) = (key.to_owned(), title.into());
        lines.push(Line::Head(Head { key, title, count: found.len(), open, folds, inner: false }));
        lines.extend(found.into_iter().filter(|_| open).map(Line::Model));
    };
    few("favorites", "Favourites", &market.favorites, false);
    few("recent", "Recent", &market.recent, true);

    for source in &market.connections {
        let id = &source.connection.id;
        let offers = source.offers.as_deref().unwrap_or_default();
        let found: Vec<&Offer> = offers.iter().filter(|offer| matches(offer, source)).collect();
        // A search is for seeing what matched, and not what didn't.
        if searching && found.is_empty() {
            continue;
        }
        let key = format!("conn:{id}");
        let title = source.connection.name.as_str().into();
        let is_open = open(&key, true);
        let folds = !searching && !found.is_empty();
        let head = Head { key, title, count: found.len(), open: is_open || !folds, folds, inner: false };
        lines.push(Line::Head(head));
        if !searching && is_open {
            lines.extend(note(source).map(|words| Line::Note { key: format!("note {id}"), words }));
        }
        if !is_open {
            continue;
        }
        let choice = |offer: &Offer, inner| {
            Line::Model(Choice {
                key: format!("{id} {}", offer.pick.model),
                offer: offer.clone(),
                about: if searching { called(source) } else { offer.pick.model.clone() },
                starred: starred(&offer.pick),
                inner,
            })
        };
        match makers(&found).filter(|_| !searching) {
            None => lines.extend(found.into_iter().map(|offer| choice(offer, false))),
            Some(makers) => {
                for Maker { word, title, offers } in makers {
                    let key = format!("vendor:{id}:{word}");
                    let open = open(&key, false);
                    lines.push(Line::Head(Head { key, title, count: offers.len(), open, folds: true, inner: true }));
                    lines.extend(offers.into_iter().filter(|_| open).map(|offer| choice(offer, true)));
                }
            }
        }
    }

    // Anything without a space in it may be a model's id.
    if words.len() == 1 {
        let unlisted = market.connections.iter().filter(|source| {
            let offers = source.offers.as_deref().unwrap_or_default();
            !offers.iter().any(|offer| offer.pick.model == typed)
        });
        let own = unlisted.map(|source| {
            let pick = Pick::new(&*source.connection.id, typed);
            let price = if source.here { Price::Free } else { Price::Unknown };
            let offer =
                Offer { pick, name: typed.into(), alike: false, maker: None, brand: None, context: None, price };
            let about = format!("Use this id · {}", called(source));
            let starred = starred(&offer.pick);
            Choice { key: format!("typed {}", source.connection.id), offer, about, starred, inner: false }
        });
        let own: Vec<Choice> = own.collect();
        if !own.is_empty() {
            let (key, title) = ("typed".into(), "Model id".into());
            lines.push(Line::Head(Head { key, title, count: own.len(), open: true, folds: false, inner: false }));
            lines.extend(own.into_iter().map(Line::Model));
        }
    }
    lines
}

/// What there is to say about a connection beside its models.
fn note(source: &Source) -> Option<String> {
    let listed = source.offers.as_ref().is_some_and(|offers| !offers.is_empty());
    match &source.failed {
        Some(why) if listed => Some(format!("Could not list models: {why} These are from the last time.")),
        Some(why) => Some(format!("Could not list models: {why}")),
        None if listed => None,
        None if source.offers.is_none() => Some("Loading models…".into()),
        None => Some("This endpoint lists no models. Type a model id above.".into()),
    }
}

struct Maker<'a> {
    /// The name in small letters, which the settings know it by.
    word: String,
    title: Arc<str>,
    offers: Vec<&'a Offer>,
}

/// A long list by who made what. One maker can be under several ids, and be written in several ways:
/// the way most have it is the one that is shown.
fn makers<'a>(offers: &[&'a Offer]) -> Option<Vec<Maker<'a>>> {
    let known = offers.iter().filter(|offer| offer.pick.model.trim_start_matches('~').find('/') > Some(0)).count();
    if offers.len() < MANY || known * 5 < offers.len() * 4 {
        return None;
    }
    let mut spelled: HashMap<String, HashMap<&str, usize>> = HashMap::new();
    let mut makers: Vec<Maker<'a>> = Vec::new();
    for offer in offers {
        let title = offer.maker.as_deref().unwrap_or("Other");
        let word = title.to_lowercase();
        *spelled.entry(word.clone()).or_default().entry(title).or_default() += 1;
        match makers.iter_mut().find(|maker| maker.word == word) {
            Some(maker) => maker.offers.push(offer),
            None => makers.push(Maker { word, title: title.into(), offers: vec![offer] }),
        }
    }
    for maker in &mut makers {
        let most = spelled[&maker.word].iter().max_by_key(|(title, count)| (**count, std::cmp::Reverse(**title)));
        if let Some((title, _)) = most {
            maker.title = (*title).into();
        }
    }
    makers.sort_by(|one, other| (one.word == "other", &one.word).cmp(&(other.word == "other", &other.word)));
    Some(makers)
}

/// How much a model holds, as people say it.
pub fn tokens(count: u64) -> String {
    // The round ones are round in twos as often as in tens.
    let step = if !count.is_multiple_of(1000) && count.is_multiple_of(1024) { 1024.0 } else { 1000.0 };
    let thousands = count as f64 / step;
    if thousands >= 999.5 {
        let millions = (thousands / step * 10.0).round() / 10.0;
        return format!("{millions}M");
    }
    if count < 1000 { count.to_string() } else { format!("{}k", thousands.round()) }
}

/// Dollars for a million tokens, as short as they can be said.
pub fn dollars(amount: f64) -> String {
    if amount > 0.0 && amount < 0.0005 {
        return "<$0.001".into();
    }
    // Cents, unless there are fewer than ten of them.
    let places = if amount < 0.0995 { 3 } else { 2 };
    let said = format!("{amount:.places$}");
    let short = said.trim_end_matches('0');
    let whole = said.split('.').next().unwrap_or(&said);
    // "$0.60" is a price, and "$0.6" is a number.
    let cents = short.len().saturating_sub(whole.len() + 1);
    match cents {
        0 => format!("${whole}"),
        1 => format!("${short}0"),
        _ => format!("${short}"),
    }
}

#[cfg(test)]
mod tests {
    use wackchatter_library::Connection;

    use super::*;

    fn offer(on: &str, model: &str, name: &str) -> Offer {
        let maker = name.split_once(": ").map(|(maker, _)| maker.into());
        Offer {
            pick: Pick::new(on, model),
            name: name.into(),
            alike: false,
            maker,
            brand: None,
            context: None,
            price: Price::Unknown,
        }
    }

    fn source(id: &str, name: &str, offers: Option<Vec<Offer>>) -> Arc<Source> {
        let connection = Connection { id: id.into(), name: name.into(), ..Connection::default() };
        Arc::new(Source { connection, offers: offers.map(Into::into), here: id == "local", ..Source::default() })
    }

    fn market(connections: Vec<Arc<Source>>) -> Market {
        Market { connections, ..Market::default() }
    }

    fn two() -> Market {
        let or = vec![
            offer("or", "anthropic/claude-sonnet", "Anthropic: Claude Sonnet"),
            offer("or", "openai/gpt-x", "OpenAI: GPT X"),
        ];
        market(vec![source("or", "OpenRouter", Some(or)), source("local", "Local", Some(Vec::new()))])
    }

    /// Forty models of two makers, and one on this computer.
    fn many() -> Market {
        let or = (0..MANY).map(|n| {
            let (id, maker) = if n % 2 == 1 { ("openai", "OpenAI") } else { ("anthropic", "Anthropic") };
            offer("or", &format!("{id}/m{n}"), &format!("{maker}: Model {n}"))
        });
        let local = vec![offer("local", "llama", "llama")];
        market(vec![source("or", "OpenRouter", Some(or.collect())), source("local", "Local", Some(local))])
    }

    /// The lines as somebody would read them: "> Heading 2" when it is open, "+ Heading 2" when it isn't.
    fn read(market: &Market, typed: &str) -> Vec<String> {
        let lines = lines(market, typed);
        let keys: std::collections::HashSet<&str> = lines.iter().map(Line::key).collect();
        assert_eq!(keys.len(), lines.len(), "every line is called something else");
        let read = lines.iter().map(|line| match line {
            Line::Head(Head { title, count, open, inner, .. }) => {
                format!("{}{} {title} {count}", if *inner { "  " } else { "" }, if *open { '>' } else { '+' })
            }
            Line::Note { words, .. } => words.clone(),
            Line::Model(choice) => format!("{} ({})", choice.offer.name, choice.about),
        });
        read.collect()
    }

    fn heads(market: &Market, typed: &str) -> Vec<String> {
        read(market, typed).into_iter().filter(|line| line.contains(['>', '+'])).collect()
    }

    #[test]
    fn the_last_ones_come_first_and_then_every_connection() {
        let mut market = two();
        let gone = offer("gone", "x", "x");
        market.recent = vec![gone, market.connections[0].offers.as_ref().unwrap()[1].clone()];
        assert_eq!(
            read(&market, ""),
            [
                "> Recent 1",
                "OpenAI: GPT X (OpenRouter)",
                "> OpenRouter 2",
                "Anthropic: Claude Sonnet (anthropic/claude-sonnet)",
                "OpenAI: GPT X (openai/gpt-x)",
                "> Local 0",
                "This endpoint lists no models. Type a model id above.",
            ]
        );
    }

    #[test]
    fn favourites_never_fold_and_two_of_a_name_say_which_they_are() {
        let mut market = two();
        let mut star = market.connections[0].offers.as_ref().unwrap()[1].clone();
        star.alike = true;
        (market.recent, market.favorites) = (vec![star.clone()], vec![star.clone()]);
        market.folds = [("favorites".to_owned(), false), ("recent".to_owned(), false)].into();
        let read = read(&market, "");
        assert_eq!(read[..3], ["> Favourites 1", "OpenAI: GPT X (OpenRouter · openai/gpt-x)", "+ Recent 1"]);
        let stars: Vec<bool> = lines(&market, "")
            .iter()
            .filter_map(|line| if let Line::Model(choice) = line { Some(choice.starred) } else { None })
            .collect();
        assert_eq!(stars, [true, false, true], "it has its star everywhere");
    }

    #[test]
    fn a_search_wants_every_word_and_the_connection_counts() {
        let market = two();
        assert_eq!(
            read(&market, " Sonnet  open "),
            ["> OpenRouter 1", "Anthropic: Claude Sonnet (OpenRouter)"],
            "and nothing with a space in it is an id"
        );
        assert_eq!(read(&market, "nothing like it"), [""; 0]);
    }

    #[test]
    fn what_was_typed_may_be_an_id() {
        let market = two();
        assert_eq!(
            read(&market, "my-model"),
            ["> Model id 2", "my-model (Use this id · OpenRouter)", "my-model (Use this id · Local, on this Mac)"]
        );
        let exact = read(&market, "openai/gpt-x");
        assert_eq!(exact[2..], ["> Model id 1", "openai/gpt-x (Use this id · Local, on this Mac)"]);
    }

    #[test]
    fn a_connection_says_why_it_has_nothing() {
        let mut failed = Source::clone(&source("local", "Local", None));
        failed.failed = Some("It is asleep.".into());
        let mut known = Source::clone(&source("b", "B", Some(vec![offer("b", "x", "x")])));
        known.failed = Some("It is asleep.".into());
        let market = market(vec![source("or", "OpenRouter", None), Arc::new(failed), Arc::new(known)]);
        assert_eq!(
            read(&market, ""),
            [
                "> OpenRouter 0",
                "Loading models…",
                "> Local 0",
                "Could not list models: It is asleep.",
                "> B 1",
                "Could not list models: It is asleep. These are from the last time.",
                "x (x)",
            ]
        );
        assert_eq!(read(&market, "nothing here"), [""; 0]);
    }

    #[test]
    fn a_long_list_is_folded_by_who_made_what() {
        let mut market = many();
        let half = MANY / 2;
        let folded = ["> OpenRouter 40", "  + Anthropic 20", "  + OpenAI 20", "> Local 1"];
        assert_eq!((heads(&market, ""), half), (folded.map(str::to_owned).to_vec(), 20));
        market.folds = [("conn:local".to_owned(), false), ("vendor:or:openai".to_owned(), true)].into();
        let read = read(&market, "");
        assert_eq!(read[..4], [folded[0], folded[1], "  > OpenAI 20", "OpenAI: Model 1 (openai/m1)"]);
        assert_eq!(read[read.len() - 1], "+ Local 1");
        // A search is for finding things, so it opens everything.
        market.folds = [("conn:or".to_owned(), false)].into();
        assert_eq!(heads(&market, "model 39"), ["> OpenRouter 1"]);
    }

    #[test]
    fn one_maker_under_several_ids_is_one_group() {
        let mut offers: Vec<Offer> =
            (0..MANY).map(|n| offer("or", &format!("meta-llama/m{n}"), &format!("Meta: Llama {n}"))).collect();
        for (id, name, maker) in [
            ("meta/muse", "Meta: Muse", "Meta"),
            ("~anthropic/claude-latest", "Anthropic: Claude Latest", "Anthropic"),
            ("anthropic/claude", "Anthropic: Claude", "Anthropic"),
            ("qwen/q1", "Qwen: Q1", "Qwen"),
            // Without its maker's name, the server's id has one.
            ("qwen/q2", "q2", "qwen"),
            ("qwen/q3", "Qwen: Q3", "Qwen"),
        ] {
            offers.push(Offer { maker: Some(maker.into()), ..offer("or", id, name) });
        }
        offers.push(offer("or", "auto", "Auto"));
        let market = market(vec![source("or", "OpenRouter", Some(offers))]);
        let heads = heads(&market, "");
        assert_eq!(heads[1..], ["  + Anthropic 2", "  + Meta 41", "  + Qwen 3", "  + Other 1"]);
    }

    #[test]
    fn numbers_are_as_short_as_people_say_them() {
        let all = [900, 32_768, 128_000, 131_072, 200_000, 400_000, 1_000_000, 1_048_576, 2_000_000, 1_050_000];
        assert_eq!(all.map(tokens), ["900", "32k", "128k", "128k", "200k", "400k", "1M", "1M", "2M", "1.1M"]);
        let all = [0.0, 4.0, 20.0, 0.6, 0.15, 0.075, 0.000_1, 0.1, 1.25, 0.0998, 0.02, 2.996];
        let said = ["$0", "$4", "$20", "$0.60", "$0.15", "$0.075", "<$0.001", "$0.10", "$1.25", "$0.10", "$0.02", "$3"];
        assert_eq!(all.map(dollars), said);
    }
}
