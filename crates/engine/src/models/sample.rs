//! Made-up connections with real models on them, for pictures and tests.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use wackchatter_library::{Connection, Job, Kind, Pick};
use wackcore::catalog::{Catalog, bundled_all};
use wackcore::providers::{Charge, Offer as Listed};

use super::{Market, Running, Server, Source, brand_at, is_here, needs_key, offer, offers, vendors};

/// Three connections: a router with hundreds of models, somebody's cloud, and this computer. The
/// first of them writes the chats.
pub fn market() -> Market {
    let catalog = bundled_all();
    let connection = |id: &str, name: &str, kind: Kind, address: &str| Connection {
        id: id.into(),
        name: name.into(),
        kind,
        address: address.into(),
        ..Connection::default()
    };
    let router = connection("router", "OpenRouter", Kind::OpenRouter, Kind::OpenRouter.address());
    let cloud = connection("cloud", "Ollama Cloud", Kind::Compatible, "https://ollama.com/v1");
    let mac = connection("mac", "LM Studio", Kind::Compatible, "http://localhost:1234/v1");

    let chat = Pick::new("router", "anthropic/claude-opus-5.6");
    let favorites = [
        chat.clone(),
        Pick::new("router", "deepseek/deepseek-v4.1-flash"),
        Pick::new("cloud", "glm-5.4"),
        Pick::new("router", "x-ai/grok-4.7"),
        Pick::new("mac", "my-own-finetune"),
    ];
    let recent = [chat.clone(), Pick::new("router", "google/gemini-3.5-flash")];
    let connections = [&router, &cloud, &mac];
    let known = |pick: &Pick| {
        let on = connections.into_iter().find(|one| one.id == pick.connection).expect("one of the three");
        let mut offer = offer(&catalog, on, &pick.model);
        if is_here(on) {
            offer.context = Some(32_768);
        }
        offer
    };
    let source = |connection: &Connection, key: Option<&str>, jobs: Vec<Job>, listed: Option<Vec<Listed>>| {
        Arc::new(Source {
            connection: connection.clone(),
            brand: brand_at(&connection.name, &connection.address),
            key: key.map(Into::into),
            needs_key: key.is_none() && needs_key(connection, &catalog),
            here: is_here(connection),
            jobs,
            asking: listed.is_none(),
            took: listed.as_ref().map(|_| Duration::from_millis(312)),
            offers: listed.map(|listed| offers(&catalog, connection, &listed)),
            failed: None,
        })
    };
    let own = Listed { id: "my-own-finetune".into(), context: Some(32_768), ..Listed::default() };
    Market {
        connections: vec![
            source(&router, Some("7f3a"), vec![Job::Chat, Job::Summary, Job::Cocreator], Some(all(&catalog, &router))),
            source(&cloud, Some("k2Qd"), Vec::new(), Some(all(&catalog, &cloud))),
            source(&mac, None, vec![Job::SideChat], Some(vec![own])),
        ],
        favorites: favorites.iter().map(known).collect(),
        recent: recent.iter().map(known).collect(),
        picks: vec![(Job::Chat, chat), (Job::SideChat, Pick::new("mac", "my-own-finetune"))],
        folds: HashMap::new(),
        learning: false,
        ignorant: None,
        vendors: vendors(&catalog),
        nearby: vec![
            Server { name: "Ollama".into(), address: "http://localhost:11434/v1".into(), running: Running::Yes(6) },
            Server { name: "LM Studio".into(), address: "http://localhost:1234/v1".into(), running: Running::No },
        ],
    }
}

/// What a server would say it has, if it had everything the list knows of it.
fn all(catalog: &Catalog, connection: &Connection) -> Vec<Listed> {
    let models = catalog.providers_for(&connection.address).into_iter().flat_map(|provider| &provider.models);
    let listed = models.map(|listing| {
        // OpenRouter puts the maker's name first, and names a price.
        let maker = listing.id.split_once('/').map(|(maker, _)| maker.trim_start_matches('~'));
        let charge = listing.price.as_ref().map(|price| Charge {
            input: price.rates.input,
            output: price.rates.output,
            ..Charge::default()
        });
        Listed {
            id: listing.id.clone(),
            name: maker.map(|maker| format!("{maker}: {}", listing.name)),
            context: listing.context,
            output: listing.output,
            charge,
        }
    });
    listed.collect()
}
