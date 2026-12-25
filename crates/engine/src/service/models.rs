//! The connections, the models on them, and which one does what.
//!
//! A connection is asked which models it has when somebody opens a picker, once until the app is
//! started again. What it said is kept with the things that can be worked out again, so that there
//! is a list to show at once the next time.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use wackchatter_library::{self as library, Connection, Job, Key, Pick, Settings, Thinks};
use wackcore::catalog::{Catalog, Listing};
use wackcore::providers::Offer as Listed;

use super::{Service, Step};
use crate::almanac::keep;
use crate::model::{self, Own};
use crate::models::{
    Market, Offer, Running, Server, Source, Vendor, brand_at, is_here, needs_key, offer, offers, vendors,
};

/// The servers people run on their own computer, each where it is unless somebody moved it.
pub(super) const NEARBY: [(&str, &str); 4] = [
    ("Ollama", "http://localhost:11434/v1"),
    ("LM Studio", "http://localhost:1234/v1"),
    ("KoboldCpp", "http://localhost:5001/v1"),
    ("llama.cpp", "http://localhost:8080/v1"),
];

/// One of those answers at once, or it isn't there.
const NEAR: Duration = Duration::from_secs(3);

/// Something to do about models.
#[derive(Clone, Debug, PartialEq)]
pub enum Choose {
    /// Ask every connection that hasn't said yet which models it has. `again` asks all of them, and
    /// fetches what is known about models as well.
    Look {
        again: bool,
    },
    /// See which servers for models run on this computer.
    LookAround,
    /// Have a model do something. `None` leaves it to the chat's, or to nobody.
    Pick {
        job: Job,
        pick: Option<Pick>,
    },
    /// Set how hard a model thinks at something. `None` leaves that to the preset.
    Think {
        at: Thinks,
        pick: Pick,
        own: Option<Own>,
    },
    Star {
        pick: Pick,
        starred: bool,
    },
    /// Remember a group of models as folded or not, by the name a picker has for it.
    Fold {
        group: String,
        open: bool,
    },
}

/// Something to do to a connection.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Make it, or write it over the one that is there. If it reaches another server than before, it
    /// loses its key, which was for that one.
    Put(Connection),
    Key(Option<Key>),
    /// Ask it which models it has.
    Test,
    /// And whatever ran on it has no model any more.
    Remove,
}

/// What the connections have said about themselves.
#[derive(Default)]
pub(super) struct Shop {
    answers: HashMap<String, Answer>,
    /// The number of the last question.
    asked: u64,
    /// Models that no list has, by their connection's address and id.
    known: HashMap<(String, Pick), Offer>,
    vendors: Option<Arc<[Vendor]>>,
    nearby: Vec<Server>,
    learning: bool,
    ignorant: Option<Arc<str>>,
}

#[derive(Default)]
struct Answer {
    /// Which question this is the answer to. Zero for one from before the app was started.
    asked: u64,
    asking: bool,
    listed: Option<Arc<[Listed]>>,
    offers: Option<Arc<[Offer]>>,
    took: Option<Duration>,
    failed: Option<Arc<str>>,
}

/// A list of models with what is known about them, made elsewhere.
pub(super) struct Described {
    connection: String,
    /// The question it was the answer to.
    asked: u64,
    listed: Arc<[Listed]>,
    offers: Arc<[Offer]>,
}

/// What a connection said, on the disk.
#[derive(Serialize, Deserialize)]
struct Remembered {
    address: String,
    models: Vec<Listed>,
}

/// Where the list of a connection is kept. An id that is no name for a file has none.
fn remembered(cache: Option<&Path>, connection: &str) -> Option<PathBuf> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let good = !connection.is_empty() && connection.len() <= 100 && connection.chars().all(plain);
    good.then(|| Some(cache?.join("models").join(format!("{connection}.json"))))?
}

/// An error of WackCore's without the advice at its end, which is for an app where models are added
/// one by one.
fn in_short(why: &str) -> &str {
    let advice = [" Add them by hand.", " Add the models by hand."];
    advice.iter().find_map(|advice| why.strip_suffix(advice)).unwrap_or(why)
}

impl Shop {
    /// A model with everything that is known about it.
    pub fn offer(&mut self, catalog: &Catalog, connection: &Connection, id: &str) -> Offer {
        let answer = self.answers.get(&connection.id).and_then(|answer| answer.offers.as_ref());
        if let Some(offer) = answer.and_then(|offers| offers.iter().find(|offer| offer.pick.model == id)) {
            return offer.clone();
        }
        let key = (connection.address.clone(), Pick::new(&*connection.id, id));
        self.known.entry(key).or_insert_with(|| offer(catalog, connection, id)).clone()
    }

    /// What is known about a model, corrected by what its server says about it.
    pub fn correct(&self, listing: Option<Listing>, pick: &Pick) -> Option<Listing> {
        let answer = self.answers.get(&pick.connection).and_then(|answer| answer.listed.as_ref());
        let said = answer.and_then(|listed| listed.iter().find(|one| one.id == pick.model));
        let Some(said) = said.filter(|said| said.context.is_some() || said.output.is_some()) else { return listing };
        let listing = listing.unwrap_or_else(|| Listing { id: pick.model.clone(), ..Listing::default() });
        let (context, output) = (said.context.or(listing.context), said.output.or(listing.output));
        Some(Listing { context, output, ..listing })
    }
}

impl Service {
    pub(super) fn choose(&mut self, choose: Choose) {
        match choose {
            Choose::Look { again } => {
                let connections = self.stock.as_ref().map(|stock| stock.shelf.settings.connections());
                for connection in connections.unwrap_or_default() {
                    let answer = self.shop.answers.get(&connection.id);
                    if again || answer.is_none_or(|answer| !answer.asking && answer.took.is_none()) {
                        self.inquire(&connection);
                    }
                }
                if again {
                    self.learn();
                }
                self.show_market();
            }
            Choose::LookAround => self.look_around(),
            Choose::Pick { job, pick } => {
                self.adjust(|settings| {
                    let new = pick.as_ref().is_some_and(|pick| settings.remember_model(pick));
                    settings.set_pick(job, pick.as_ref()) || new
                });
                self.unblock();
            }
            Choose::Think { at, pick, own } => {
                self.adjust(|settings| settings.set_effort(at, &pick, own.map(Own::word)));
            }
            Choose::Star { pick, starred } => self.adjust(|settings| settings.star_model(&pick, starred)),
            Choose::Fold { group, open } => self.adjust(|settings| settings.fold_models(&group, open)),
        }
    }

    /// Changes something about models in the settings. The change says whether it made a difference.
    fn adjust(&mut self, change: impl FnOnce(&mut Settings) -> bool) {
        let Some(stock) = &mut self.stock else { return };
        if change(&mut stock.shelf.settings) {
            stock.settled = false;
            self.later();
            self.show_desk();
            self.show_market();
            self.show_session();
        }
    }

    pub(super) fn change_connection(&mut self, id: &str, change: Change) -> library::Result<()> {
        let Some(stock) = &mut self.stock else { return Ok(()) };
        let (library, settings) = (&stock.shelf.library, &mut stock.shelf.settings);
        let connections = settings.connections();
        let old = connections.iter().find(|connection| connection.id == id);
        match change {
            Change::Put(mut new) => {
                id.clone_into(&mut new.id);
                if old.is_none() {
                    new.name = free_name(&new.name, &connections);
                }
                if old.is_some_and(|old| !old.same_server(&new)) {
                    library.set_key(id, None)?;
                    settings.note_key(id);
                    self.shop.answers.remove(id);
                }
                settings.put_connection(&new);
            }
            // A key without its connection could only ever leak.
            Change::Key(Some(_)) if old.is_none() => return Ok(()),
            Change::Key(key) => {
                library.set_key(id, key.as_ref())?;
                settings.note_key(id);
                if let Some(answer) = self.shop.answers.get_mut(id) {
                    // What it said was said to somebody with another key.
                    (answer.failed, answer.took) = (None, None);
                }
            }
            Change::Test => {
                let Some(connection) = old.cloned() else { return Ok(()) };
                self.inquire(&connection);
                self.show_market();
                return Ok(());
            }
            Change::Remove => {
                library.set_key(id, None)?;
                settings.note_key(id);
                settings.remove_connection(id);
                self.shop.answers.remove(id);
                if let Some(file) = remembered(self.cache.as_deref(), id) {
                    let _ = std::fs::remove_file(file);
                }
            }
        }
        stock.settled = false;
        self.save();
        self.unblock();
        self.show_desk();
        self.show_market();
        Ok(())
    }

    /// Asks a connection which models it has.
    fn inquire(&mut self, connection: &Connection) {
        let Some(stock) = &self.stock else { return };
        self.shop.asked += 1;
        let asked = self.shop.asked;
        let answer = self.shop.answers.entry(connection.id.clone()).or_default();
        (answer.asked, answer.asking) = (asked, true);
        let key = stock.shelf.library.key(&connection.id).map_err(|error| error.to_string());
        let provider = key.and_then(|key| model::provider(connection, key.as_ref()));
        let (provider, runtime) = match (provider, &self.runtime) {
            (Ok(provider), Ok(runtime)) => (provider, runtime),
            (provider, runtime) => {
                let why = provider.err().or_else(|| Some(runtime.as_ref().err()?.to_string())).unwrap_or_default();
                (answer.asking, answer.failed) = (false, Some(why.into()));
                return;
            }
        };
        let (steps, almanac, connection) = (self.steps.clone(), Arc::clone(&self.almanac), connection.clone());
        let file = remembered(self.cache.as_deref(), &connection.id);
        runtime.spawn(async move {
            let began = Instant::now();
            let listed = provider.list_offers().await;
            let (took, id) = (began.elapsed(), connection.id.clone());
            let describe = move || {
                let listed: Arc<[Listed]> = listed.map_err(|why| in_short(&why).to_owned())?.into();
                let offers = offers(&almanac.get(), &connection, &listed);
                if let Some(file) = file {
                    let said = Remembered { address: connection.address.clone(), models: listed.to_vec() };
                    keep(&file, &serde_json::to_string(&said).unwrap_or_default());
                }
                Ok(Described { connection: connection.id, asked, listed, offers })
            };
            let found = tokio::task::spawn_blocking(describe).await;
            let found = found.unwrap_or_else(|_| Err("The list of models couldn't be read.".into()));
            let _ = steps.send(Step::Listed { connection: id, asked, took, found });
        });
    }

    pub(super) fn listed(&mut self, connection: &str, asked: u64, took: Duration, found: Result<Described, String>) {
        let answer = self.shop.answers.get_mut(connection);
        // It may have been asked again since, or be another server by now.
        let Some(answer) = answer.filter(|answer| answer.asked == asked) else { return };
        answer.asking = false;
        match found {
            Ok(Described { listed, offers, .. }) => {
                (answer.listed, answer.offers) = (Some(listed), Some(offers));
                (answer.took, answer.failed) = (Some(took), None);
            }
            // What it had the last time may still be there.
            Err(why) => (answer.took, answer.failed) = (None, Some(why.into())),
        }
        self.show_desk();
        self.show_market();
    }

    /// Fetches what is known about models.
    fn learn(&mut self) {
        let Ok(runtime) = &self.runtime else { return };
        if std::mem::replace(&mut self.shop.learning, true) {
            return;
        }
        let (steps, almanac) = (self.steps.clone(), Arc::clone(&self.almanac));
        runtime.spawn(async move { _ = steps.send(Step::Learned(almanac.renew().await)) });
    }

    pub(super) fn learned(&mut self, result: Result<(), String>) {
        self.shop.learning = false;
        self.shop.ignorant = result.err().map(Into::into);
        if self.shop.ignorant.is_none() {
            self.shop.known.clear();
            self.shop.vendors = None;
            if let Some(stock) = &mut self.stock {
                stock.named.clear();
            }
            let lists = self
                .shop
                .answers
                .iter()
                .filter_map(|(id, answer)| Some((id.clone(), answer.asked, Arc::clone(answer.listed.as_ref()?))));
            self.describe(lists.collect());
            self.show_desk();
        }
        self.show_market();
    }

    /// Puts what is known to lists that are there already.
    fn describe(&self, lists: Vec<(String, u64, Arc<[Listed]>)>) {
        let Some(stock) = &self.stock else { return };
        let connections = stock.shelf.settings.connections();
        let (steps, almanac) = (self.steps.clone(), Arc::clone(&self.almanac));
        let root = stock.shelf.library.root().to_owned();
        let describe = move || {
            let catalog = almanac.get();
            let described = lists.into_iter().filter_map(|(id, asked, listed)| {
                let connection = connections.iter().find(|connection| connection.id == id)?;
                let offers = offers(&catalog, connection, &listed);
                Some(Described { connection: id, asked, listed, offers })
            });
            let _ = steps.send(Step::Described(root, described.collect()));
        };
        let _ = std::thread::Builder::new().name("models".into()).spawn(describe);
    }

    /// Brings back what the connections said the last time.
    pub(super) fn recall(&mut self) {
        self.shop = Shop::default();
        let Some(stock) = &self.stock else { return };
        let read = |connection: &Connection| {
            let text = std::fs::read_to_string(remembered(self.cache.as_deref(), &connection.id)?).ok()?;
            let said: Remembered = serde_json::from_str(&text).ok()?;
            (said.address == connection.address).then(|| (connection.id.clone(), 0, said.models.into()))
        };
        self.describe(stock.shelf.settings.connections().iter().filter_map(read).collect());
    }

    pub(super) fn described(&mut self, root: &Path, described: Vec<Described>) {
        // Another library may have been opened meanwhile.
        if self.stock.as_ref().is_none_or(|stock| stock.shelf.library.root() != root) || described.is_empty() {
            return;
        }
        for Described { connection, asked, listed, offers } in described {
            let answer = self.shop.answers.entry(connection).or_default();
            // It may have answered since, and that is newer.
            if answer.asked == asked || answer.listed.is_none() {
                (answer.listed, answer.offers) = (Some(listed), Some(offers));
            }
        }
        self.show_desk();
        self.show_market();
    }

    /// Asks the servers this computer may be running.
    fn look_around(&mut self) {
        let Ok(runtime) = &self.runtime else { return };
        let before = std::mem::take(&mut self.shop.nearby);
        for (at, (name, address)) in self.nearby.iter().enumerate() {
            let running = before.get(at).map(|server| server.running).unwrap_or_default();
            self.shop.nearby.push(Server { name: name.as_str().into(), address: address.as_str().into(), running });
            let connection = Connection { address: address.clone(), ..Connection::default() };
            let steps = self.steps.clone();
            runtime.spawn(async move {
                // Setting up the network doesn't count, and can take longer than the server does.
                model::prepare();
                let asked = async { model::provider(&connection, None)?.list_offers().await };
                let running = match tokio::time::timeout(NEAR, asked).await {
                    Ok(Ok(models)) => Running::Yes(models.len()),
                    Ok(Err(why)) if why.contains("listed no models") => Running::Yes(0),
                    _ => Running::No,
                };
                let _ = steps.send(Step::Nearby(at, running));
            });
        }
        self.show_market();
    }

    pub(super) fn found(&mut self, at: usize, running: Running) {
        if let Some(server) = self.shop.nearby.get_mut(at) {
            server.running = running;
            self.show_market();
        }
    }

    /// Works out again whether anything can be written in the chats that are open.
    fn unblock(&mut self) {
        let Some(stock) = &self.stock else { return };
        for open in &mut self.open {
            open.check(&stock.shelf);
        }
        self.show();
    }

    /// Shows the connections and their models as they are now.
    pub(super) fn show_market(&mut self) {
        let Some(stock) = &self.stock else { return };
        let (catalog, settings) = (self.almanac.get(), &stock.shelf.settings);
        let connections = settings.connections();
        let mut offer = |pick: Pick| {
            let connection = connections.iter().find(|connection| connection.id == pick.connection)?;
            Some(self.shop.offer(&catalog, connection, &pick.model))
        };
        let favorites = settings.favorite_models().into_iter().filter_map(&mut offer).collect();
        let recent = settings.recent_models().into_iter().filter_map(offer).collect();
        let picks: Vec<(Job, Pick)> = Job::ALL.into_iter().filter_map(|job| Some((job, settings.pick(job)?))).collect();
        let of = |job: Job| picks.iter().find(|(of, _)| *of == job).map(|(_, pick)| pick);
        let runs = |job: Job| of(job).or_else(|| of(Job::Chat).filter(|_| job.follows_chat()));
        let on = |connection: &Connection| {
            Job::ALL.into_iter().filter(|job| runs(*job).is_some_and(|pick| pick.connection == connection.id)).collect()
        };
        let source = |connection: &Connection| {
            // Whatever is wrong with the file is told to whoever writes with this connection.
            let key = stock.shelf.library.key(&connection.id).ok().flatten();
            let answer = self.shop.answers.get(&connection.id);
            Arc::new(Source {
                needs_key: key.is_none() && needs_key(connection, &catalog),
                here: is_here(connection),
                brand: brand_at(&connection.name, &connection.address),
                key: key.map(|key| key.ending().into()),
                jobs: on(connection),
                asking: answer.is_some_and(|answer| answer.asking),
                offers: answer.and_then(|answer| answer.offers.clone()),
                took: answer.and_then(|answer| answer.took),
                failed: answer.and_then(|answer| answer.failed.clone()),
                connection: connection.clone(),
            })
        };
        let market = Arc::new(Market {
            connections: connections.iter().map(source).collect(),
            picks: picks.clone(),
            favorites,
            recent,
            folds: settings.model_groups(),
            learning: self.shop.learning,
            ignorant: self.shop.ignorant.clone(),
            nearby: self.shop.nearby.clone(),
            vendors: Arc::clone(self.shop.vendors.get_or_insert_with(|| vendors(&catalog))),
        });
        self.shared.show(|view| view.market = market);
    }
}

/// A name no other connection has.
fn free_name(name: &str, connections: &[Connection]) -> String {
    let name = if name.trim().is_empty() { "Connection" } else { name.trim() };
    let taken: HashSet<&str> = connections.iter().map(|connection| &*connection.name).collect();
    let mut names = std::iter::once(name.to_owned()).chain((2..).map(|n: u32| format!("{name} {n}")));
    names.find(|name| !taken.contains(&**name)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_connection_gets_a_name_of_its_own() {
        let named = |name: &str| Connection { name: name.into(), ..Connection::default() };
        let there = [named("DeepSeek"), named("DeepSeek 2")];
        assert_eq!(free_name("DeepSeek", &there), "DeepSeek 3");
        assert_eq!((free_name(" Mine ", &there), free_name("", &there)), ("Mine".into(), "Connection".into()));
    }

    #[test]
    fn a_list_is_kept_under_a_name_that_is_one() {
        let cache = Some(Path::new("/cache"));
        let file = |id: &str| remembered(cache, id);
        assert_eq!(file("0b1e-4").as_deref(), Some(Path::new("/cache/models/0b1e-4.json")));
        for id in ["", "../../etc", "a/b", "a.b", &"a".repeat(200)] {
            assert_eq!(file(id), None, "{id}");
        }
        assert_eq!(remembered(None, "a"), None);
    }

    #[test]
    fn advice_for_another_app_is_left_out() {
        assert_eq!(in_short("127.0.0.1 listed no models. Add them by hand."), "127.0.0.1 listed no models.");
        assert_eq!(in_short("Couldn't connect to 127.0.0.1."), "Couldn't connect to 127.0.0.1.");
    }

    #[test]
    fn a_server_knows_best_how_much_it_holds() {
        let pick = Pick::new("here", "some/model");
        let mut shop = Shop::default();
        let known = Listing { context: Some(100), output: Some(10), ..Listing::default() };
        assert_eq!(shop.correct(Some(known.clone()), &pick), Some(known.clone()));
        let listed = Listed { id: "some/model".into(), context: Some(50), ..Listed::default() };
        shop.answers.insert("here".into(), Answer { listed: Some([listed].into()), ..Answer::default() });
        let corrected = shop.correct(Some(known), &pick).unwrap();
        assert_eq!((corrected.context, corrected.output), (Some(50), Some(10)));
        assert_eq!(shop.correct(None, &pick).unwrap().context, Some(50));
        assert_eq!(shop.correct(None, &Pick::new("here", "other")), None);
    }
}
