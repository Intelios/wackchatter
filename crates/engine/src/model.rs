//! A model on a connection, and what a request to it says.
//!
//! WackCore knows how to talk to each provider and leaves out what a model would refuse. What is
//! decided here is what the app means by a preset: which of a model's levels "high" is, and which
//! parts of a prompt Claude should keep.
//!
//! No reply and no thinking is ever capped, whatever a preset says. Where a number has to be named,
//! it is the most the model can write.

use std::time::Duration;

use serde_json::Value;
use wackchatter_library::{Connection, Key};
use wackchatter_story::preset::{Effort, Preset};
use wackchatter_story::prompt::{Kind, Message, Role};
use wackcore::catalog::{Level, Listing, bundled_all};
use wackcore::providers::{Routing, Takes};
use wackcore::{
    AppIdentity, Cache, CachePoint, Extras, HttpProvider, Keep, Message as Sent, Provider, Request, Sampling, Thinking,
    WireFormat,
};

/// How long a model may think without a word before its connection is taken for dead.
const PATIENCE: Duration = Duration::from_secs(30 * 60);

/// Claude before 4.6 is told how much to think in tokens. Each level is a share of this, as in 3.3.
const BOUGHT: u32 = 32_000;

/// The app, as providers and the people reading their errors get to know it.
pub fn identity() -> AppIdentity {
    AppIdentity::new("WackChatter", env!("CARGO_PKG_VERSION"))
}

/// A model somebody picked, on the connection they picked it from.
pub struct Model {
    provider: HttpProvider,
    connection: Connection,
    id: String,
    takes: Takes,
    /// What the catalogue knows about it, if anything.
    listing: Option<Listing>,
    shows_thinking: bool,
    /// How hard to think in a chat, when that was set for this model. It goes before the preset's.
    effort: Option<Effort>,
}

/// What a request asks for beside its prompt.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    pub preset: &'a Preset,
    /// How many replies to write at once.
    pub replies: u32,
    /// The messages Claude's cache is marked after ([`wackchatter_story::prompt::cache_marks`]).
    pub marks: &'a [usize],
    pub keep: Keep,
    /// The conversation's id, by which a router finds whoever has its cache.
    pub conversation: &'a str,
}

/// How many replies to ask for at once. More of the same reply, or your own next message, can only
/// be one.
pub fn replies(kind: Kind, preset: &Preset) -> u32 {
    if matches!(kind, Kind::Continue | Kind::Impersonate) { 1 } else { preset.completions() }
}

/// Everything a provider is sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    pub request: Request,
    pub extras: Extras,
}

/// Thinking in the terms of one model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Thought {
    pub level: Option<wackcore::Effort>,
    /// Tokens, for a model that takes no level.
    pub budget: Option<u32>,
    /// The most a request may write, which has to be named beside a budget and nowhere else.
    pub most: Option<u32>,
}

impl Model {
    /// The error is a sentence for the person whose connection it is.
    pub fn new(connection: &Connection, key: Option<&Key>, id: &str) -> Result<Self, String> {
        let listing = bundled_all().lookup(id, &connection.address).map(|found| found.listing);
        Self::known(connection, key, id, listing)
    }

    /// With what is known about it given, rather than looked up.
    pub fn known(
        connection: &Connection,
        key: Option<&Key>,
        id: &str,
        listing: Option<Listing>,
    ) -> Result<Self, String> {
        let Connection { address, routing, headers, .. } = connection;
        // Every 3.x connection is one of these.
        let format = WireFormat::OpenaiChat;
        let provider = HttpProvider::new(&identity(), format, address, key.map_or("", Key::reveal))?
            .with_headers(headers.iter().cloned())?
            .with_patience(PATIENCE)
            .with_usage(connection.counts.unwrap_or(true))
            .with_routing(Routing {
                order: routing.order.clone(),
                strict: routing.strict,
                quantizations: routing.quantizations.clone(),
                middle_out: routing.middle_out,
            });
        let takes = provider.takes(id);
        Ok(Self {
            provider,
            connection: connection.clone(),
            id: id.to_owned(),
            takes,
            listing,
            shows_thinking: connection.shows_thinking,
            effort: None,
        })
    }

    #[must_use]
    pub fn with_effort(self, effort: Option<Effort>) -> Self {
        Self { effort, ..self }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn provider(&self) -> &dyn Provider {
        &self.provider
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// What this model has a use for.
    pub fn takes(&self) -> Takes {
        self.takes
    }

    /// The most it can hold, in tokens, when the catalogue knows.
    pub fn context(&self) -> Option<u64> {
        self.listing.as_ref()?.context
    }

    /// The most it can write at once, in tokens, when the catalogue knows.
    pub fn most(&self) -> Option<u32> {
        self.listing.as_ref()?.output.and_then(|most| u32::try_from(most).ok())
    }

    /// The exact request a provider gets, to show or keep. The key is never in it.
    pub fn body(&self, outgoing: &Outgoing) -> Value {
        self.provider.body(&outgoing.request, &outgoing.extras)
    }

    /// A prompt as a request to this model.
    pub fn ask(&self, prompt: &[Message], ask: &Ask<'_>) -> Outgoing {
        let thought = self.think(self.effort.unwrap_or_else(|| ask.preset.effort()));
        let mut outgoing = self.outgoing(thought, ask.conversation);
        for (index, message) in prompt.iter().enumerate() {
            outgoing.request.messages.push(match message.role {
                Role::Assistant => Sent::assistant(&*message.text),
                Role::System | Role::User => Sent::user(&*message.text),
            });
            if message.role == Role::System {
                outgoing.extras.system.insert(index);
            }
            if let Some(name) = &message.name {
                outgoing.extras.names.insert(index, name.clone());
            }
        }
        outgoing.extras.sampling = self.sampling(ask.preset);
        outgoing.extras.cache = Cache::At(ask.marks.iter().map(|at| CachePoint::message(*at, ask.keep)).collect());
        outgoing.extras.replies = ask.replies;
        outgoing
    }

    /// A request in a conversation that only ever grows, such as a Co-Creator's. All of the last one
    /// is in the cache then, and it stays there for an hour: people read, think and write for longer
    /// than five minutes. `sampling` is the preset whose samplers it uses, if any.
    pub(crate) fn converse(&self, effort: Effort, sampling: Option<&Preset>, conversation: &str) -> Outgoing {
        let mut outgoing = self.outgoing(self.think(effort), conversation);
        outgoing.extras.cache = Cache::Automatic(Keep::Hour);
        if let Some(preset) = sampling {
            outgoing.extras.sampling = self.sampling(preset);
        }
        outgoing
    }

    /// A request with nothing said in it yet.
    pub(crate) fn outgoing(&self, thought: Thought, conversation: &str) -> Outgoing {
        let mut request = Request::new(&*self.id).effort(thought.level).session(conversation);
        request.max_output_tokens = thought.most;
        request.output_limit = self.most();
        let shown = Some(self.shows_thinking);
        let extras = Extras::default().thinking(Thinking { off: false, budget: thought.budget, shown });
        Outgoing { request, extras }
    }

    /// How hard to think, in this model's own terms.
    pub(crate) fn think(&self, effort: Effort) -> Thought {
        if !self.takes.thinking_budget {
            return Thought { level: level(effort, self.listing.as_ref()), ..Thought::default() };
        }
        // Anthropic takes nothing smaller, and OpenRouter nothing larger.
        let budget = share(effort).map(|share| ((f64::from(BOUGHT) * share) as u32).clamp(1_024, 128_000));
        // The provider refuses a budget that isn't below this.
        let most = budget.map(|budget| self.most().unwrap_or(BOUGHT + budget));
        Thought { level: None, budget, most }
    }

    /// A preset's settings, without the ones that would change nothing.
    fn sampling(&self, preset: &Preset) -> Sampling {
        let asked = preset.sampling();
        // Kimi, for one, refuses any other value than its own.
        if self.listing.as_ref().is_some_and(|listing| listing.no_temperature) {
            return Sampling { seed: asked.seed, ..Sampling::default() };
        }
        let unless = |neutral: f64, value: f64| (value != neutral).then_some(value);
        Sampling {
            // Not every server's own value for these is 1, so they are always said.
            temperature: Some(asked.temperature),
            top_p: Some(asked.top_p),
            frequency_penalty: unless(0.0, asked.frequency_penalty),
            presence_penalty: unless(0.0, asked.presence_penalty),
            top_k: unless(0.0, asked.top_k).filter(|top_k| *top_k > 0.0).map(|top_k| top_k as u32),
            min_p: unless(0.0, asked.min_p),
            top_a: unless(0.0, asked.top_a),
            repetition_penalty: unless(1.0, asked.repetition_penalty).filter(|penalty| *penalty != 0.0),
            seed: asked.seed,
            stop: Vec::new(),
        }
    }
}

/// The levels in SillyTavern's proportions, so that a preset means the same in both apps. `None` for
/// one that leaves it to the model, which then doesn't think.
fn share(effort: Effort) -> Option<f64> {
    Some(match effort {
        Effort::Auto => return None,
        Effort::Min => 0.0,
        Effort::Low => 0.1,
        Effort::Medium => 0.25,
        Effort::High => 0.5,
        Effort::Max => 0.95,
    })
}

/// The level of this model's that a preset means: the least and the most are the model's own, and
/// anything between is the nearest it has.
fn level(effort: Effort, listing: Option<&Listing>) -> Option<wackcore::Effort> {
    use wackcore::Effort as Sent;
    if listing.is_some_and(|listing| listing.reasons == Some(false)) {
        return None;
    }
    // Levels borrowed from a model's maker may be more than this host takes, so the ends of them
    // aren't to be trusted.
    let levels: Vec<Level> = listing.and_then(|listing| listing.efforts.clone()).unwrap_or_default();
    let levels: Vec<Sent> = levels.into_iter().filter_map(wackcore::effort).collect();
    let trusted = listing.is_some_and(|listing| !listing.guessed);
    let wanted = match effort {
        Effort::Auto => return None,
        Effort::Min if trusted && !levels.is_empty() => return levels.first().copied(),
        Effort::Max if trusted && !levels.is_empty() => return levels.last().copied(),
        Effort::Min | Effort::Low => Sent::Low,
        Effort::Medium => Sent::Medium,
        Effort::High | Effort::Max => Sent::High,
    };
    let step = |level: &Sent| match level {
        Sent::Minimal => 0_i32,
        Sent::Low => 1,
        Sent::Medium => 2,
        Sent::High => 3,
        Sent::Xhigh => 4,
        Sent::Max => 5,
    };
    // Of two as near, the lower: nobody asked to pay for more.
    let nearest = levels.iter().min_by_key(|level| ((step(level) - step(&wanted)).abs(), step(level)));
    Some(nearest.copied().unwrap_or(wanted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wackcore::Effort as Sent;

    fn connection(address: &str) -> Connection {
        Connection {
            id: "c".into(),
            name: "Test".into(),
            openrouter: false,
            address: address.into(),
            routing: Default::default(),
            headers: Vec::new(),
            counts: None,
            shows_thinking: true,
        }
    }

    fn model(address: &str, id: &str) -> Model {
        Model::new(&connection(address), None, id).unwrap()
    }

    const OPENROUTER: &str = "https://openrouter.ai/api/v1";

    #[test]
    fn the_least_and_the_most_are_the_models_own() {
        let listing = |levels: &[Level]| Listing { efforts: Some(levels.to_vec()), ..Listing::default() };
        let opus = listing(&[Level::Low, Level::Medium, Level::High, Level::Xhigh, Level::Max]);
        let kimi = listing(&[Level::Off, Level::Low, Level::High, Level::Max]);
        let of = |effort, listing: &Listing| level(effort, Some(listing));
        assert_eq!((of(Effort::Min, &opus), of(Effort::Max, &opus)), (Some(Sent::Low), Some(Sent::Max)));
        assert_eq!((of(Effort::Medium, &opus), of(Effort::Medium, &kimi)), (Some(Sent::Medium), Some(Sent::Low)));
        assert_eq!(of(Effort::Auto, &opus), None);
        assert_eq!(level(Effort::Max, None), Some(Sent::High), "every model that has levels has these three");
        assert_eq!(level(Effort::Min, None), Some(Sent::Low));
        let borrowed = Listing { guessed: true, ..opus };
        assert_eq!(of(Effort::Max, &borrowed), Some(Sent::High));
        let plain = Listing { reasons: Some(false), ..Listing::default() };
        assert_eq!(of(Effort::High, &plain), None, "a model that doesn't reason is asked for none");
    }

    #[test]
    fn nothing_is_ever_capped() {
        for id in ["anthropic/claude-opus-5.6", "deepseek/deepseek-v4.1-flash", "nobody/knows-this-one"] {
            for effort in [Effort::Auto, Effort::Low, Effort::Max] {
                assert_eq!(model(OPENROUTER, id).think(effort).most, None, "{id}");
            }
        }
        // Bought by the token, in SillyTavern's proportions, with all the model can write to spend
        // it from.
        let old = model(OPENROUTER, "anthropic/claude-haiku-4.5");
        assert_eq!(old.most(), Some(64_000));
        let thought = |budget| Thought { level: None, budget: Some(budget), most: Some(64_000) };
        assert_eq!((old.think(Effort::High), old.think(Effort::Max)), (thought(16_000), thought(30_400)));
        assert_eq!(old.think(Effort::Min), thought(1_024));
        assert_eq!(old.think(Effort::Auto), Thought::default());
        let unknown = Model::known(&connection(OPENROUTER), None, "anthropic/claude-haiku-4.5", None).unwrap();
        assert_eq!(unknown.think(Effort::High).most, Some(48_000));
    }

    #[test]
    fn what_a_model_doesnt_take_is_left_out() {
        let preset = Preset::read(json!({ "temperature": 0.7, "top_p": 0.9, "seed": 4 })).unwrap();
        let sampling = |address, id| model(address, id).sampling(&preset);
        assert_eq!(sampling(OPENROUTER, "deepseek/deepseek-v4.1-flash").temperature, Some(0.7));
        let kimi = sampling("https://api.moonshot.ai/v1", "kimi-k3");
        assert_eq!(kimi, Sampling { seed: Some(4), ..Sampling::default() });
    }

    #[test]
    fn a_bad_header_is_told_in_words() {
        let mut connection = connection("https://example.com/v1");
        connection.headers.push(("not a name".into(), "x".into()));
        let error = Model::new(&connection, None, "m").err().unwrap();
        assert!(error.contains("not a name"), "{error}");
    }
}
