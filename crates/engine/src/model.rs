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
use wackchatter_library::{self as library, Connection, Key};
use wackchatter_story::preset::{Effort, Preset};
use wackchatter_story::prompt::{Kind, Message, Role};
pub use wackcore::catalog::Level;
use wackcore::catalog::{Listing, bundled_all};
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

/// How hard a model is to think.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    /// As a preset has it, for whichever model comes along.
    Preset(Effort),
    /// As somebody set it for this very model.
    Own(Own),
}

/// How hard one model is to think.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Own {
    /// Nothing is said about it, and the model does as it does.
    Auto,
    At(Level),
}

impl From<Effort> for Strength {
    fn from(effort: Effort) -> Self {
        Self::Preset(effort)
    }
}

impl Own {
    /// What the settings remember for a model. 3.x only had the words of a preset for it.
    pub fn read(word: &str) -> Option<Self> {
        Some(Self::At(match word {
            "auto" => return Some(Self::Auto),
            "off" => Level::Off,
            "min" | "minimal" => Level::Minimal,
            "low" => Level::Low,
            "medium" => Level::Medium,
            "high" => Level::High,
            "xhigh" => Level::Xhigh,
            "max" => Level::Max,
            _ => return None,
        }))
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::At(Level::Off) => "off",
            Self::At(Level::Minimal) => "minimal",
            Self::At(Level::Low) => "low",
            Self::At(Level::Medium) => "medium",
            Self::At(Level::High) => "high",
            Self::At(Level::Xhigh) => "xhigh",
            Self::At(Level::Max) => "max",
        }
    }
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
    effort: Option<Own>,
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
    /// Not at all.
    pub off: bool,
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
        let provider = provider(connection, key)?;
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
    pub fn with_effort(self, effort: Option<Own>) -> Self {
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

    /// Whether the catalogue says that it can't call tools.
    pub fn no_tools(&self) -> bool {
        self.listing.as_ref().is_some_and(|listing| listing.no_tools)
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
        let thought = self.think(self.effort.map_or_else(|| ask.preset.effort().into(), Strength::Own));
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
        let strength = self.effort.map_or(effort.into(), Strength::Own);
        let mut outgoing = self.outgoing(self.think(strength), conversation);
        outgoing.extras.cache = Cache::Automatic(Keep::Hour);
        if let Some(preset) = sampling {
            outgoing.extras.sampling = self.sampling(preset);
        }
        outgoing
    }

    /// What to ask for with a summary of such a conversation. How hard to think was picked for designing and
    /// not for this, so that is left to the model, unless it isn't to think at all.
    pub(crate) fn in_passing(&self) -> Extras {
        let off = Own::At(Level::Off);
        let own = if self.effort == Some(off) { off } else { Own::Auto };
        self.outgoing(self.think(Strength::Own(own)), "").extras
    }

    /// A request with nothing said in it yet.
    pub(crate) fn outgoing(&self, thought: Thought, conversation: &str) -> Outgoing {
        let mut request = Request::new(&*self.id).effort(thought.level).session(conversation);
        request.max_output_tokens = thought.most;
        request.output_limit = self.most();
        let shown = Some(self.shows_thinking);
        let extras = Extras::default().thinking(Thinking { off: thought.off, budget: thought.budget, shown });
        Outgoing { request, extras }
    }

    /// How hard this model can be told to think, from the least to the most. Nothing for one that
    /// doesn't think.
    pub fn levels(&self) -> Vec<Level> {
        if self.takes.thinking_budget {
            // It takes any number. These are the shares SillyTavern has a name for.
            return vec![Level::Minimal, Level::Low, Level::Medium, Level::High, Level::Max];
        }
        levels(self.listing.as_ref())
    }

    /// What was set for this model as one of the levels it has. It may have been set in 3.x's words,
    /// or when less was known.
    pub fn settle(&self, own: Own) -> Own {
        let Own::At(wanted) = own else { return Own::Auto };
        nearest(&self.levels(), wanted).map_or(Own::Auto, Own::At)
    }

    /// What a preset's word for thinking comes to with this model.
    pub fn means(&self, effort: Effort) -> Own {
        if !self.takes.thinking_budget {
            return preset_level(effort, self.listing.as_ref()).map_or(Own::Auto, Own::At);
        }
        Own::At(match effort {
            Effort::Auto => return Own::Auto,
            Effort::Min => Level::Minimal,
            Effort::Low => Level::Low,
            Effort::Medium => Level::Medium,
            Effort::High => Level::High,
            Effort::Max => Level::Max,
        })
    }

    /// How hard to think, in this model's own terms.
    pub(crate) fn think(&self, strength: Strength) -> Thought {
        if !self.takes.thinking_budget {
            let level = match strength {
                Strength::Preset(effort) => preset_level(effort, self.listing.as_ref()),
                Strength::Own(own) => match self.settle(own) {
                    Own::Auto => None,
                    Own::At(level) => Some(level),
                },
            };
            let off = level == Some(Level::Off);
            return Thought { off, level: level.and_then(wackcore::effort), ..Thought::default() };
        }
        let share = match strength {
            Strength::Preset(effort) => share(effort),
            Strength::Own(own) => own_share(own),
        };
        // Anthropic takes nothing smaller, and OpenRouter nothing larger.
        let budget = share.map(|share| ((f64::from(BOUGHT) * share) as u32).clamp(1_024, 128_000));
        // The provider refuses a budget that isn't below this.
        let most = budget.map(|budget| self.most().unwrap_or(BOUGHT + budget));
        Thought { off: false, level: None, budget, most }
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

fn own_share(own: Own) -> Option<f64> {
    Some(match own {
        Own::Auto | Own::At(Level::Off) => return None,
        Own::At(Level::Minimal) => 0.0,
        Own::At(Level::Low) => 0.1,
        Own::At(Level::Medium) => 0.25,
        Own::At(Level::High) => 0.5,
        Own::At(Level::Xhigh) => 0.75,
        Own::At(Level::Max) => 0.95,
    })
}

/// The levels to offer for a model that takes levels.
fn levels(listing: Option<&Listing>) -> Vec<Level> {
    // Every model that has levels has these three.
    let common = [Level::Low, Level::Medium, Level::High];
    match listing {
        Some(listing) if listing.reasons == Some(false) => Vec::new(),
        Some(Listing { efforts: Some(efforts), .. }) if !efforts.is_empty() => efforts.clone(),
        // All that is said of it is that it can go without. Some take a number of tokens, which
        // these stand for, and for the others each of them means to think.
        Some(listing) if listing.switches => [&[Level::Off][..], &common].concat(),
        _ => common.to_vec(),
    }
}

/// The nearest to `wanted` of these levels. Of two as near, the lower: nobody asked to pay for more.
fn nearest(levels: &[Level], wanted: Level) -> Option<Level> {
    if levels.contains(&wanted) {
        return Some(wanted);
    }
    let step = |level: Level| level as i32;
    // Not to think isn't a little of it, so it is never near anything.
    let thinking = levels.iter().copied().filter(|level| *level != Level::Off);
    thinking.min_by_key(|level| ((step(*level) - step(wanted)).abs(), step(*level)))
}

/// The level of a model's that a preset means: the least and the most are the model's own, and
/// anything between is the nearest it has.
fn preset_level(effort: Effort, listing: Option<&Listing>) -> Option<Level> {
    if listing.is_some_and(|listing| listing.reasons == Some(false)) {
        return None;
    }
    let mut levels: Vec<Level> = listing.and_then(|listing| listing.efforts.clone()).unwrap_or_default();
    levels.retain(|level| *level != Level::Off);
    // Levels borrowed from a model's maker may be more than this host takes, so the ends of them
    // aren't to be trusted.
    let trusted = listing.is_some_and(|listing| !listing.guessed);
    let wanted = match effort {
        Effort::Auto => return None,
        Effort::Min if trusted && !levels.is_empty() => return levels.first().copied(),
        Effort::Max if trusted && !levels.is_empty() => return levels.last().copied(),
        Effort::Min | Effort::Low => Level::Low,
        Effort::Medium => Level::Medium,
        Effort::High | Effort::Max => Level::High,
    };
    Some(nearest(&levels, wanted).unwrap_or(wanted))
}

/// Sets up the network, so that nobody's first message waits for it. All connections share it.
pub(crate) fn prepare() {
    let nobody = Connection { address: "http://localhost".into(), ..Connection::default() };
    // Whoever needs it will hear why it can't be done.
    let _ = provider(&nobody, None).and_then(|nobody| nobody.prepare());
}

/// What a connection is reached through.
pub(crate) fn provider(connection: &Connection, key: Option<&Key>) -> Result<HttpProvider, String> {
    let Connection { kind, address, routing, headers, .. } = connection;
    let format = match kind {
        library::Kind::OpenRouter | library::Kind::Compatible => WireFormat::OpenaiChat,
        library::Kind::Anthropic => WireFormat::AnthropicMessages,
        library::Kind::Google => WireFormat::GoogleGenerativeAi,
    };
    Ok(HttpProvider::new(&identity(), format, address, key.map_or("", Key::reveal))?
        .with_headers(headers.iter().cloned())?
        .with_patience(PATIENCE)
        .with_usage(connection.counts.unwrap_or(true))
        .with_routing(Routing {
            order: routing.order.clone(),
            strict: routing.strict,
            quantizations: routing.quantizations.clone(),
            middle_out: routing.middle_out,
        }))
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
            address: address.into(),
            shows_thinking: true,
            ..Connection::default()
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
        let of = |effort, listing: &Listing| preset_level(effort, Some(listing));
        assert_eq!((of(Effort::Min, &opus), of(Effort::Max, &opus)), (Some(Level::Low), Some(Level::Max)));
        assert_eq!((of(Effort::Medium, &opus), of(Effort::Medium, &kimi)), (Some(Level::Medium), Some(Level::Low)));
        assert_eq!(of(Effort::Min, &kimi), Some(Level::Low), "a preset never stops a model from thinking");
        assert_eq!(of(Effort::Auto, &opus), None);
        assert_eq!(preset_level(Effort::Max, None), Some(Level::High), "every model that has levels has these three");
        assert_eq!(preset_level(Effort::Min, None), Some(Level::Low));
        let borrowed = Listing { guessed: true, ..opus };
        assert_eq!(of(Effort::Max, &borrowed), Some(Level::High));
        let plain = Listing { reasons: Some(false), ..Listing::default() };
        assert_eq!(of(Effort::High, &plain), None, "a model that doesn't reason is asked for none");
    }

    #[test]
    fn a_model_is_offered_the_levels_it_has() {
        let known = |listing| Model::known(&connection(OPENROUTER), None, "some/model", listing).unwrap();
        let all = [Level::Off, Level::Low, Level::High, Level::Max];
        let kimi = known(Some(Listing { efforts: Some(all.to_vec()), guessed: true, ..Listing::default() }));
        assert_eq!(kimi.levels(), all);
        // What 3.x remembered, as one of these.
        let settled = |word| kimi.settle(Own::read(word).unwrap());
        assert_eq!(
            ["auto", "min", "medium", "max"].map(settled),
            [Own::Auto, Own::At(Level::Low), Own::At(Level::Low), Own::At(Level::Max)]
        );
        assert_eq!(settled("off"), Own::At(Level::Off));
        let thought = |model: &Model, own| model.think(Strength::Own(own));
        assert_eq!(thought(&kimi, Own::At(Level::Off)), Thought { off: true, ..Thought::default() });
        assert_eq!(thought(&kimi, Own::At(Level::Max)).level, Some(Sent::Max), "asked for by name, it is sent");
        assert_eq!(thought(&kimi, Own::Auto), Thought::default());

        let switch = known(Some(Listing { switches: true, ..Listing::default() }));
        assert_eq!(switch.levels(), [Level::Off, Level::Low, Level::Medium, Level::High]);
        assert!(thought(&switch, Own::At(Level::Off)).off);
        assert_eq!(known(None).levels(), [Level::Low, Level::Medium, Level::High]);
        assert_eq!(thought(&known(None), Own::At(Level::Off)).level, Some(Sent::Low), "nobody says it can stop");
        let plain = known(Some(Listing { reasons: Some(false), ..Listing::default() }));
        assert_eq!((plain.levels(), thought(&plain, Own::At(Level::High))), (Vec::new(), Thought::default()));
        for own in all.into_iter().chain([Level::Minimal, Level::Medium, Level::Xhigh]).map(Own::At).chain([Own::Auto])
        {
            assert_eq!(Own::read(own.word()), Some(own));
        }
    }

    #[test]
    fn a_maker_is_spoken_to_as_it_speaks_itself() {
        let asked = |kind: library::Kind, id: &str| {
            let connection = Connection { kind, ..connection(kind.address()) };
            let model = Model::new(&connection, None, id).unwrap().with_effort(Some(Own::At(Level::High)));
            let mut outgoing = model.outgoing(model.think(Strength::Own(Own::At(Level::High))), "chat");
            outgoing.request.messages.push(wackcore::Message::user("Hello"));
            model.body(&outgoing)
        };
        let claude = asked(library::Kind::Anthropic, "claude-opus-5-6");
        assert_eq!((&claude["output_config"]["effort"], &claude["max_tokens"]), (&json!("high"), &json!(128_000)));
        let gemini = asked(library::Kind::Google, "gemini-4-neon");
        assert!(gemini["contents"].is_array() && gemini.get("messages").is_none(), "{gemini}");
        let gpt = asked(library::Kind::Compatible, "gpt-6.1-sol");
        assert_eq!(gpt["reasoning_effort"], "high");
    }

    #[test]
    fn nothing_is_ever_capped() {
        for id in ["anthropic/claude-opus-5.6", "deepseek/deepseek-v4.1-flash", "nobody/knows-this-one"] {
            for effort in [Effort::Auto, Effort::Low, Effort::Max] {
                assert_eq!(model(OPENROUTER, id).think(effort.into()).most, None, "{id}");
            }
        }
        // Bought by the token, in SillyTavern's proportions, with all the model can write to spend
        // it from.
        let old = model(OPENROUTER, "anthropic/claude-haiku-4.5");
        assert_eq!(old.most(), Some(64_000));
        let bought = |budget| Thought { budget: Some(budget), most: Some(64_000), ..Thought::default() };
        let think = |effort: Effort| old.think(effort.into());
        assert_eq!((think(Effort::High), think(Effort::Max)), (bought(16_000), bought(30_400)));
        assert_eq!((think(Effort::Min), think(Effort::Auto)), (bought(1_024), Thought::default()));
        for (own, tokens) in [(Level::Minimal, 1_024), (Level::Medium, 8_000), (Level::Max, 30_400)] {
            assert_eq!(old.think(Strength::Own(Own::At(own))), bought(tokens), "{own:?}");
        }
        let unknown = Model::known(&connection(OPENROUTER), None, "anthropic/claude-haiku-4.5", None).unwrap();
        assert_eq!(unknown.think(Effort::High.into()).most, Some(48_000));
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
