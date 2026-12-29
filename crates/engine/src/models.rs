//! Every model there is to pick from, and what is known about each.
//!
//! A connection is asked which models it has. Most say little beside an id, so the rest comes from
//! WackCore's list: the name, how much it holds, and what that very provider charges for it.

pub mod sample;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use wackchatter_library::{Connection, Job, Kind, Pick};
use wackcore::catalog::{Catalog, Listing, Match};
use wackcore::logos;
/// The licence of the logos, which has to come with them.
pub use wackcore::logos::LICENSE as LOGOS;
pub use wackcore::logos::{Brand, Ground};
use wackcore::providers::Offer as Listed;
use wackcore::providers::url::is_local_url;

/// The connections, and every model there is to pick from on them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Market {
    /// In the order they were made.
    pub connections: Vec<Arc<Source>>,
    /// The starred ones, in the order that was done. Never one whose connection is gone.
    pub favorites: Vec<Offer>,
    /// The ones picked last, the last one first.
    pub recent: Vec<Offer>,
    /// Which one is picked for what. A job without one may still follow the chat's.
    pub picks: Vec<(Job, Pick)>,
    /// Which groups somebody folded or unfolded, by the group's name.
    pub folds: HashMap<String, bool>,
    /// What is known about models is being fetched again.
    pub learning: bool,
    /// Why that didn't work.
    pub ignorant: Option<Arc<str>>,
    /// Everybody who runs models and says where, by name.
    pub vendors: Arc<[Vendor]>,
    /// The servers on this computer, once somebody looked for them.
    pub nearby: Vec<Server>,
}

impl Market {
    /// The model picked for this very job.
    pub fn pick(&self, job: Job) -> Option<&Pick> {
        self.picks.iter().find(|(of, _)| *of == job).map(|(_, pick)| pick)
    }

    /// The connection with this id.
    pub fn source(&self, connection: &str) -> Option<&Arc<Source>> {
        self.connections.iter().find(|source| source.connection.id == connection)
    }
}

/// A connection, and what is on offer there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    pub connection: Connection,
    /// The logo of whoever runs it, for one that makes models of its own.
    pub brand: Option<Brand>,
    /// The last letters of its key, when it has one. Nothing of a short one.
    pub key: Option<Arc<str>>,
    /// It has no key, and nobody answers there without one.
    pub needs_key: bool,
    /// What its models are picked for, models that follow the chat's included.
    pub jobs: Vec<Job>,
    /// It is being asked what it has.
    pub asking: bool,
    /// What it had when it last answered. `None` until it did.
    pub offers: Option<Arc<[Offer]>>,
    /// How long the last answer took, when there was one since the app was started.
    pub took: Option<Duration>,
    /// Why there was none.
    pub failed: Option<Arc<str>>,
}

/// A model on offer.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub pick: Pick,
    /// What people call it, or its id where nobody knows.
    pub name: Arc<str>,
    /// Another one on the same connection has that name too.
    pub alike: bool,
    /// Whoever made it, in the server's words.
    pub maker: Option<Arc<str>>,
    /// Their logo.
    pub brand: Option<Brand>,
    /// The most it can hold, in tokens.
    pub context: Option<u64>,
    pub price: Price,
    /// It can't call tools, so as a Co-Creator it could only talk. Many of those people write stories with can't.
    pub no_tools: bool,
}

/// What a model costs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Price {
    /// Nobody says, or a subscription pays for it.
    #[default]
    Unknown,
    Free,
    /// US dollars for a million tokens it reads and a million it writes.
    Of {
        read: f64,
        written: f64,
    },
}

/// Somebody who runs models, to make a connection to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vendor {
    /// What WackCore's list has them under.
    pub id: Arc<str>,
    pub name: Arc<str>,
    /// Their logo, if they make models of their own.
    pub brand: Option<Brand>,
    pub address: Arc<str>,
    pub kind: Kind,
    /// How many models of theirs are known.
    pub models: usize,
}

/// A server for models on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub name: Arc<str>,
    pub address: Arc<str>,
    pub running: Running,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Running {
    /// Nobody knows yet.
    #[default]
    Asking,
    No,
    /// With this many models.
    Yes(usize),
}

/// The logo of whoever runs a server.
pub(crate) fn brand_at(name: &str, address: &str) -> Option<Brand> {
    logos::resolve("", None, name, address)
}

/// How a server at this address wants to be spoken to.
pub fn kind_at(address: &str) -> Kind {
    let host = address.split_once("://").map_or(address, |(_, rest)| rest);
    let (host, path) = host.split_once('/').unwrap_or((host, ""));
    match host {
        "openrouter.ai" => Kind::OpenRouter,
        "api.anthropic.com" => Kind::Anthropic,
        // It speaks OpenAI's way too, at a path of its own.
        "generativelanguage.googleapis.com" if !path.contains("openai") => Kind::Google,
        _ if path.split('/').any(|part| part == "anthropic") => Kind::Anthropic,
        _ => Kind::Compatible,
    }
}

/// Whether a server is reached on this computer. That says nothing about where its models are or what they
/// cost: it may only pass on what it is asked to somebody who charges for it.
pub(crate) fn is_here(connection: &Connection) -> bool {
    is_local_url(&connection.address)
}

/// Whether a server doesn't answer anybody without a key. One of a person's own may do as it likes,
/// and a header of theirs may be the key.
pub(crate) fn needs_key(connection: &Connection, catalog: &Catalog) -> bool {
    if is_here(connection) || !connection.headers.is_empty() {
        return false;
    }
    connection.kind != Kind::Compatible || !catalog.providers_for(&connection.address).is_empty()
}

/// Everybody in the list who has an address, by name.
pub(crate) fn vendors(catalog: &Catalog) -> Arc<[Vendor]> {
    let vendor = |provider: &wackcore::catalog::Provider| {
        let address = provider.address()?;
        Some(Vendor {
            id: provider.id.as_str().into(),
            name: provider.name.as_str().into(),
            brand: brand_at(&provider.name, address),
            address: address.into(),
            kind: kind_at(address),
            models: provider.models.len(),
        })
    };
    let mut vendors: Vec<Vendor> = catalog.providers.iter().filter_map(vendor).collect();
    vendors.sort_by_cached_key(|vendor| vendor.name.to_lowercase());
    vendors.into()
}

/// What a server said it has, with what is known about each. It can take a third of a second for a
/// server nobody knows, so this is no work for the thread everything waits for.
pub(crate) fn offers(catalog: &Catalog, connection: &Connection, listed: &[Listed]) -> Arc<[Offer]> {
    let mut own: HashMap<&str, &Listing> = HashMap::new();
    for provider in catalog.providers_for(&connection.address) {
        for listing in &provider.models {
            own.entry(&listing.id).or_insert(listing);
        }
    }
    let mut offers: Vec<Offer> = listed
        .iter()
        .map(|one| {
            let known = own.get(&*one.id).map(|listing| (Cow::Borrowed(*listing), true));
            describe(catalog, connection, one, known.or_else(|| look_up(catalog, connection, &one.id)))
        })
        .collect();
    let mut named: HashMap<Arc<str>, usize> = HashMap::new();
    for offer in &offers {
        *named.entry(Arc::clone(&offer.name)).or_default() += 1;
    }
    for offer in &mut offers {
        offer.alike = named[&offer.name] > 1;
    }
    offers.into()
}

/// A model somebody picked once, whether its server has been asked yet or not.
pub(crate) fn offer(catalog: &Catalog, connection: &Connection, id: &str) -> Offer {
    let bare = Listed { id: id.to_owned(), ..Listed::default() };
    describe(catalog, connection, &bare, look_up(catalog, connection, id))
}

/// What to call a model of which only the id is known.
pub(crate) fn known_as(catalog: &Catalog, id: &str) -> Arc<str> {
    let name = offer(catalog, &Connection::default(), id).name;
    if *name == *id { id.rsplit('/').next().unwrap_or(id).into() } else { name }
}

/// What the list says about a model, and whether it says so about this very server.
fn look_up<'c>(catalog: &'c Catalog, connection: &Connection, id: &str) -> Option<(Cow<'c, Listing>, bool)> {
    let found = catalog.lookup(id, &connection.address)?;
    Some((Cow::Owned(found.listing), found.matched == Match::Provider))
}

fn describe(
    catalog: &Catalog,
    connection: &Connection,
    listed: &Listed,
    known: Option<(Cow<'_, Listing>, bool)>,
) -> Offer {
    let known = known.as_ref();
    let (listing, theirs) = (known.map(|known| &*known.0), known.is_some_and(|known| known.1));
    let price = match listed.charge {
        Some(charge) if charge.input == 0.0 && charge.output == 0.0 => Price::Free,
        Some(charge) => Price::Of { read: charge.input, written: charge.output },
        // What its maker takes for it says nothing about what this server does.
        None => match listing.filter(|_| theirs).and_then(|listing| listing.price.as_ref()) {
            Some(price) => Price::Of { read: price.rates.input, written: price.rates.output },
            None => Price::Unknown,
        },
    };
    Offer {
        name: name(catalog, listed, listing).into(),
        alike: false,
        maker: maker(listed).map(Into::into),
        brand: logos::for_model(&listed.id),
        // What a server says about itself is truer than what a list has about it.
        context: listed.context.or_else(|| listing?.context),
        price,
        no_tools: listing.is_some_and(|listing| listing.no_tools),
        pick: Pick::new(&*connection.id, &*listed.id),
    }
}

/// What to call a model: what is known by its id, what its server calls it, or its id.
fn name(catalog: &Catalog, listed: &Listed, listing: Option<&Listing>) -> String {
    let telling = |name: &&str| !name.is_empty() && !name.eq_ignore_ascii_case(&listed.id);
    let known = listing.map(|listing| &*listing.name).filter(telling);
    // OpenRouter puts the maker in front, which the logo says already.
    let theirs =
        || listed.name.as_deref().map(|name| name.split_once(": ").map_or(name, |(_, name)| name)).filter(telling);
    let makers = || {
        let canonical = listing?.canonical.as_deref()?;
        // A host's own version of it has more in its id than the maker's.
        let bare = |id: &str| id.rsplit('/').next().unwrap_or(id).replace([':', '.', '_'], "-").to_lowercase();
        let model = catalog.models.iter().find(|model| model.id == canonical)?;
        (bare(canonical) == bare(&listed.id)).then_some(&*model.name)
    };
    known.or_else(theirs).or_else(makers).unwrap_or(&listed.id).to_owned()
}

/// Who made a model, by the name a server has for them, or by the start of the model's id.
fn maker(listed: &Listed) -> Option<&str> {
    let named = listed.name.as_deref().and_then(|name| name.split_once(": ")).map(|(maker, _)| maker.trim());
    let named = named.filter(|maker| !maker.is_empty() && maker.chars().count() <= 40);
    named.or_else(|| {
        let (maker, _) = listed.id.split_once('/')?;
        // OpenRouter marks its names for "the newest one" like this.
        Some(maker.trim_start_matches('~')).filter(|maker| !maker.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wackcore::catalog::bundled_all;
    use wackcore::providers::Charge;

    fn at(kind: Kind, address: &str) -> Connection {
        Connection { id: "c".into(), kind, address: address.into(), ..Connection::default() }
    }

    fn listed(id: &str) -> Listed {
        Listed { id: id.into(), ..Listed::default() }
    }

    #[test]
    fn a_model_is_described_by_whoever_knows_it_best() {
        let catalog = bundled_all();
        let router = at(Kind::OpenRouter, Kind::OpenRouter.address());
        let charge = Charge { input: 3.0, output: 9.0, ..Charge::default() };
        let list = [
            Listed {
                name: Some("Anthropic: Claude Opus 5.6".into()),
                charge: Some(charge),
                ..listed("anthropic/claude-opus-5.6")
            },
            Listed {
                name: Some("Somebody: New Thing (free)".into()),
                charge: Some(Charge::default()),
                context: Some(9),
                ..listed("~somebody/new-thing:free")
            },
            listed("nobody/knows"),
        ];
        let offers = offers(&catalog, &router, &list);
        let [opus, new, unknown] = &*offers else { unreachable!() };
        assert_eq!(
            (&*opus.name, opus.maker.as_deref(), opus.brand),
            ("Claude Opus 5.6", Some("Anthropic"), Some(Brand::Claude))
        );
        assert_eq!(
            (opus.context, opus.price),
            (Some(1_000_000), Price::Of { read: 3.0, written: 9.0 }),
            "it says so itself"
        );
        assert_eq!((&*new.name, new.maker.as_deref(), new.brand), ("New Thing (free)", Some("Somebody"), None));
        assert_eq!((new.context, new.price), (Some(9), Price::Free));
        assert_eq!(
            (&*unknown.name, unknown.maker.as_deref(), unknown.price),
            ("nobody/knows", Some("nobody"), Price::Unknown)
        );
        assert_eq!(unknown.pick, Pick::new("c", "nobody/knows"));
    }

    #[test]
    fn a_price_is_only_what_that_server_takes() {
        let catalog = bundled_all();
        let price = |kind, address: &str, id: &str| offer(&catalog, &at(kind, address), id).price;
        let opus = Price::Of { read: 4.0, written: 20.0 };
        assert_eq!(price(Kind::Anthropic, Kind::Anthropic.address(), "claude-opus-5-6"), opus);
        assert_eq!(price(Kind::Compatible, "https://example.com/v1", "claude-opus-5-6"), Price::Unknown);
        assert_eq!(price(Kind::Compatible, "http://localhost:11434/v1", "qwen3:32b"), Price::Unknown);
        let plan = price(Kind::Compatible, "https://api.z.ai/api/coding/paas/v4", "glm-5.3");
        assert_eq!(plan, Price::Unknown, "a subscription pays for it");
    }

    #[test]
    fn a_name_is_one_people_have_for_it() {
        let catalog = bundled_all();
        let ollama = at(Kind::Compatible, "https://ollama.com/v1");
        let name = |id: &str| offer(&catalog, &ollama, id).name.to_string();
        assert_eq!(name("deepseek-v4.1-flash:1017"), "DeepSeek V4.1 Flash 1017");
        assert_eq!(name("deepseek-v4-pro"), "DeepSeek V4 Pro", "the list only has its id again");
        assert_eq!(name("made-up:7b"), "made-up:7b");
        // Two of one name are told apart.
        let infra = at(Kind::Compatible, "https://api.deepinfra.com/v1/openai");
        let provider = catalog.providers.iter().find(|provider| provider.id == "deepinfra").unwrap();
        let all: Vec<Listed> = provider.models.iter().map(|model| listed(&model.id)).collect();
        let offers = offers(&catalog, &infra, &all);
        for offer in &*offers {
            let same = offers.iter().filter(|other| other.name == offer.name).count();
            assert_eq!(offer.alike, same > 1, "{}", offer.name);
        }
    }

    #[test]
    fn who_needs_a_key() {
        let catalog = bundled_all();
        let needs = |connection: &Connection| needs_key(connection, &catalog);
        assert!(needs(&at(Kind::OpenRouter, Kind::OpenRouter.address())));
        assert!(needs(&at(Kind::Compatible, "https://api.deepseek.com")));
        assert!(!needs(&at(Kind::Compatible, "http://192.168.1.20:5001/v1")), "a server of one's own says so itself");
        assert!(!needs(&at(Kind::Compatible, "http://127.0.0.1:1234/v1")));
        let headers = vec![("Authorization".into(), "Bearer mine".into())];
        assert!(!needs(&Connection { headers, ..at(Kind::Anthropic, Kind::Anthropic.address()) }));
    }

    #[test]
    fn a_connection_can_be_made_to_everybody_with_an_address() {
        let vendors = vendors(&bundled_all());
        assert!(vendors.len() > 300);
        assert!(vendors.is_sorted_by_key(|vendor| vendor.name.to_lowercase()));
        let kind = |id: &str| vendors.iter().find(|vendor| *vendor.id == *id).unwrap().kind;
        assert_eq!(
            ["openrouter", "anthropic", "google", "minimax", "deepseek"].map(kind),
            [Kind::OpenRouter, Kind::Anthropic, Kind::Google, Kind::Anthropic, Kind::Compatible]
        );
        assert_eq!(kind_at("https://generativelanguage.googleapis.com/v1beta/openai"), Kind::Compatible);
        assert_eq!(kind_at("http://localhost:8080/v1"), Kind::Compatible);
        let brand = |id: &str| vendors.iter().find(|vendor| *vendor.id == *id).unwrap().brand;
        assert_eq!(
            ["anthropic", "deepseek", "openrouter", "groq"].map(brand),
            [Some(Brand::Claude), Some(Brand::Deepseek), None, None]
        );
        for vendor in &*vendors {
            let connection = at(vendor.kind, &vendor.address);
            assert!(crate::model::provider(&connection, None).is_ok(), "{} at {}", vendor.name, vendor.address);
        }
    }
}
