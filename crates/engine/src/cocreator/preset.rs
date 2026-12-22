//! What a Co-Creator can do to a preset.
//!
//! A block goes by its name, never by its place in the list: places change under a model's feet
//! with every block that is moved, and it miscounts them.

use serde_json::{Value, json};
use wackchatter_story::draft::{Change, Draft, Kind as Takes, SETTINGS, Setting};
use wackchatter_story::js;
use wackchatter_story::preset::built_in;
use wackchatter_story::random::Random;
use wackcore::ToolDef;

use super::tools::{
    Among, Args, Bench, Done, Outcome, Test, Text, edited, left_out, listed, meant, news as text_news, plain,
    reference, switch, tool,
};

const ROLES: [&str; 4] = ["system", "user", "assistant", DOCUMENTATION];
/// Notes for people, which no model but this one is sent.
const DOCUMENTATION: &str = "documentation";
/// What a reply can be asked for by, so that a block can be sent for some of them only.
const OCCASIONS: [&str; 6] = ["normal", "continue", "swipe", "regenerate", "impersonate", "quiet"];
/// The blocks a card can bring its own text for.
const OVERRIDDEN: [&str; 2] = ["main", "jailbreak"];

pub(super) fn tools() -> Vec<ToolDef> {
    let block = json!({ "type": "string", "description": "The block's name." });
    let role = json!({ "type": "string", "enum": ROLES });
    let on = json!({ "type": "boolean", "description": "Whether it is switched on." });
    let depth = json!({ "type": "integer", "description": "Puts it into the chat instead of where it stands in the list, this many messages from the end: 0 is after the last message, 1 before it." });
    let depth_again = json!({ "type": "integer", "description": "Puts it into the chat, this many messages from the end. -1 takes it back to where it stands in the list." });
    let settings: Vec<&str> = SETTINGS.iter().map(|setting| setting.key).collect();
    vec![
        tool(
            "read_block",
            "Read a block as it is now, or the whole preset when no block is given. You only need it when you have lost track of what a block says.",
            json!({ "block": block }),
            &[],
        ),
        tool(
            "edit_block",
            "Change part of a block's text: old_text makes way for new_text, and the rest stays as it is.",
            json!({
                "block": { "type": "string", "description": "The block's name. It can be left out when only one says old_text." },
                "old_text": { "type": "string", "description": "The words to replace, copied from the block. Just enough of them to find the place." },
                "new_text": { "type": "string", "description": "What to put there instead. Empty takes the words out." },
                "everywhere": { "type": "boolean", "description": "Change every place that says old_text: in the block, or in the whole preset when no block is given. Otherwise there must be only one." },
            }),
            &["old_text", "new_text"],
        ),
        tool(
            "write_block",
            "Write all of a block's text, in place of anything that is in it.",
            json!({ "block": block, "text": { "type": "string", "description": "All of what the block should say." } }),
            &["block", "text"],
        ),
        tool(
            "add_block",
            "Add a new block.",
            json!({
                "name": { "type": "string" },
                "text": { "type": "string" },
                "role": role,
                "after": { "type": "string", "description": "The name of the block it goes behind. Left out, it goes last." },
                "on": on,
                "depth": depth,
            }),
            &["name", "text"],
        ),
        tool(
            "set_block",
            "Change what a block is, not what it says: its name, its role, whether it is on, where it goes. Leave out what should stay.",
            json!({
                "block": block,
                "name": { "type": "string", "description": "A new name for it." },
                "role": role,
                "on": on,
                "depth": depth_again,
                "order": { "type": "integer", "description": "Among blocks at the same depth, lower ones go first. 100 unless it was changed." },
                "only": { "type": "array", "items": { "type": "string", "enum": OCCASIONS }, "description": "Send it only for these kinds of reply. An empty list is all of them." },
                "final": { "type": "boolean", "description": "Main Prompt and Post-History Instructions only: a character card can't put its own text in its place." },
            }),
            &["block"],
        ),
        tool(
            "move_block",
            "Put a block somewhere else in the list. Give after or before.",
            json!({
                "block": block,
                "after": { "type": "string", "description": "The name of the block it goes behind." },
                "before": { "type": "string", "description": "The name of the block it goes in front of." },
            }),
            &["block"],
        ),
        tool(
            "remove_block",
            "Take a block out for good. The twelve built-in ones can only be switched off.",
            json!({ "block": block }),
            &["block"],
        ),
        tool(
            "change_setting",
            "Change one of the preset's settings.",
            json!({
                "setting": { "type": "string", "enum": settings },
                "value": { "type": "string", "description": "Its new value, written out: 0.9, true, auto." },
            }),
            &["setting", "value"],
        ),
        tool(
            "read_reference",
            "Read one of the presets the user keeps to learn from. Without a block it gives the list of them, and the settings.",
            json!({ "preset": { "type": "string", "description": "Its name." }, "block": block }),
            &["preset"],
        ),
        tool(
            "propose_test",
            "Put a message in the test panel, to try the preset with. It runs only when the user presses Run.",
            json!({
                "message": { "type": "string", "description": "What to say to the test character." },
                "restart": { "type": "boolean", "description": "Begin the test chat again first." },
                "why": { "type": "string", "description": "What it would show." },
            }),
            &["message", "why"],
        ),
    ]
}

fn place(id: &str, part: &str) -> String {
    format!("prompt/{id}/{part}")
}

fn name<'a>(draft: &'a Draft, id: &'a str) -> &'a str {
    Some(draft.text(&place(id, "name"))).filter(|name| !name.trim().is_empty()).unwrap_or(id)
}

/// A block's name, and its id too when another has the same one.
fn called(draft: &Draft, id: &str) -> String {
    let name = name(draft, id);
    let twice = draft.list("prompts").into_iter().any(|other| other != id && self::name(draft, other) == name);
    if twice { format!("“{name}” (id {id})") } else { format!("“{name}”") }
}

fn filled(draft: &Draft, id: &str) -> bool {
    js::truthy(draft.get(&place(id, "marker")))
}

/// The id of the block somebody means.
fn find<'a>(draft: &'a Draft, asked: &str) -> Result<&'a str, String> {
    let ids = draft.list("prompts");
    let by = |same: &dyn Fn(&str) -> bool| ids.iter().copied().filter(|id| same(id)).collect::<Vec<_>>();
    let wanted = plain(asked);
    let mut found = by(&|id| id == asked);
    if found.is_empty() {
        found = by(&|id| name(draft, id) == asked);
    }
    if found.is_empty() {
        // An id is only ever asked for beside a name.
        found =
            by(&|id| !wanted.is_empty() && (plain(name(draft, id)) == wanted || plain(&called(draft, id)) == wanted));
    }
    match found[..] {
        [one] => Ok(one),
        [] => {
            let names: Vec<String> = ids.iter().map(|id| called(draft, id)).collect();
            Err(format!("There is no block called “{asked}”. There are {}.", names.join(", ")))
        }
        _ => {
            let names: Vec<String> = found.iter().map(|id| called(draft, id)).collect();
            Err(format!("Several blocks are called that. Say which by its id: {}.", names.join(", ")))
        }
    }
}

pub(super) fn run(name: &str, args: &Args, bench: &Bench<'_>) -> Outcome {
    let draft = bench.draft;
    let block = || find(draft, args.needed("block")?);
    match name {
        "read_block" if args.get("block").is_none() => Ok(Done::Told(show(draft))),
        "read_block" => Ok(Done::Told(shown(draft, block()?))),
        "edit_block" => {
            let named = match args.get("block") {
                Some(_) => Some(text(draft, written(draft, block()?)?)),
                None => None,
            };
            let texts = draft.list("prompts").into_iter().filter(|id| !filled(draft, id)).map(|id| text(draft, id));
            let among = Among { whole: "the preset", which: "block", texts: texts.collect() };
            let edited = edited(among, named, args)?;
            let what = listed(edited.iter().map(|(text, _)| &*text.what));
            let changes = edited.iter().filter_map(|(text, says)| draft.changing(&*text.place, says.as_str()));
            Ok(Done::edit(&what, changes, format!("{what} changed.")))
        }
        "write_block" => {
            let Text { what, place, says } = text(draft, written(draft, block()?)?);
            if says != bench.seen.text(&place) {
                return Err(format!(
                    "The user has just changed {what}, so it wasn't written over. What they changed comes with this \
                     answer. Take it in, and write again if it is still needed."
                ));
            }
            let text = meant(args.needed("text")?);
            Ok(Done::edit(&what, draft.changing(place, text.trim()), format!("{what} written.")))
        }
        "add_block" => add(draft, args),
        "set_block" => set(draft, block()?, args),
        "move_block" => {
            let id = block()?;
            let mut order = draft.list("prompts");
            order.retain(|other| *other != id);
            let (beside, behind) = match (args.text("after"), args.text("before")) {
                (Some(after), _) => (find(draft, after)?, true),
                (None, Some(before)) => (find(draft, before)?, false),
                (None, None) => return Err("Say where it goes, with after or before.".into()),
            };
            let what = called(draft, id);
            let Some(at) = order.iter().position(|other| *other == beside) else {
                return Err(format!("{what} can't go next to itself."));
            };
            order.insert(at + usize::from(behind), id);
            let told = format!("{what} is now {} {}.", if behind { "after" } else { "before" }, called(draft, beside));
            Ok(Done::edit(format!("moving {what}"), draft.changing("prompts", order), told))
        }
        "remove_block" => {
            let id = block()?;
            let what = called(draft, id);
            if built_in(id) {
                return Err(format!("{what} is built in, so it can't be removed. set_block can switch it off."));
            }
            let left: Vec<&str> = draft.list("prompts").into_iter().filter(|other| *other != id).collect();
            let gone = draft.under(&place(id, "")).into_iter().map(str::to_owned).collect::<Vec<_>>();
            let gone = gone.into_iter().map(|place| draft.changing(place, Value::Null));
            let changes = std::iter::once(draft.changing("prompts", left)).chain(gone).flatten();
            Ok(Done::edit(format!("removing {what}"), changes, format!("{what} removed.")))
        }
        "change_setting" => setting(draft, args),
        "read_reference" => {
            let reference = &reference(bench, args.needed("preset")?, "reference preset")?.draft;
            Ok(Done::Told(match args.text("block") {
                Some(block) => shown(reference, find(reference, block)?),
                None => outline(reference),
            }))
        }
        "propose_test" => Ok(Done::Test(Test {
            message: args.needed("message")?.trim().into(),
            restart: args.flag("restart").unwrap_or_default(),
            why: args.text("why").unwrap_or_default().trim().into(),
        })),
        _ => Err(format!("{name} can't be used on a preset.")),
    }
}

/// `id`, when that block has a text of its own.
fn written<'a>(draft: &Draft, id: &'a str) -> Result<&'a str, String> {
    if filled(draft, id) {
        return Err(format!("{} is filled in by the app, and has no text of its own to change.", called(draft, id)));
    }
    Ok(id)
}

fn text(draft: &Draft, id: &str) -> Text {
    let place = place(id, "content");
    Text { what: called(draft, id), says: draft.text(&place).to_owned(), place }
}

fn role(asked: &str) -> Result<&'static str, String> {
    let role = ROLES.into_iter().find(|role| plain(role) == plain(asked));
    role.ok_or_else(|| format!("A block's role is one of {}.", ROLES.join(", ")))
}

fn depth(asked: i64) -> Value {
    u64::try_from(asked).map_or(Value::Null, Value::from)
}

fn add(draft: &Draft, args: &Args) -> Outcome {
    let title = args.needed("name")?.trim();
    if title.is_empty() {
        return Err("A block needs a name.".into());
    }
    if draft.list("prompts").iter().any(|id| name(draft, id) == title) {
        return Err(format!(
            "There is a block called “{title}” already. Change that one, or give this one another name."
        ));
    }
    let role = args.text("role").map_or(Ok("system"), role)?;
    // The ids 3.x gives the blocks that are made in it.
    let kind = if role == DOCUMENTATION { DOCUMENTATION } else { "custom" };
    let id = format!("{kind}-{}", Random::new().uuid());
    let mut order = draft.list("prompts");
    let mut where_to = "at the end".to_owned();
    match args.text("after") {
        None => order.push(&id),
        Some(after) => {
            let after = find(draft, after)?;
            let at = order.iter().position(|other| *other == after).unwrap_or(order.len() - 1);
            order.insert(at + 1, &id);
            where_to = format!("after {}", called(draft, after));
        }
    }
    let parts = [
        ("name", title.into()),
        ("role", role.into()),
        ("content", meant(args.text("text").unwrap_or_default()).trim().into()),
        ("on", args.flag("on").unwrap_or(true).into()),
        ("depth", args.number("depth").map_or(Value::Null, depth)),
    ];
    let mut changes: Vec<Change> =
        parts.into_iter().filter_map(|(part, value)| draft.changing(place(&id, part), value)).collect();
    changes.extend(draft.changing("prompts", order));
    Ok(Done::edit(format!("the new block “{title}”"), changes, format!("“{title}” added {where_to}.")))
}

fn set(draft: &Draft, id: &str, args: &Args) -> Outcome {
    let what = called(draft, id);
    let mut changes: Vec<Change> = Vec::new();
    let mut told: Vec<String> = Vec::new();
    let mut change = |part: &str, value: Value, news: String| {
        if let Some(change) = draft.changing(place(id, part), value) {
            changes.push(change);
            told.push(news);
        }
    };
    // Under `block`, a name says which one is meant.
    if let Some(title) = args.text("name").map(str::trim).filter(|title| !title.is_empty() && *title != name(draft, id))
    {
        change("name", title.into(), format!("called “{title}”"));
    }
    if let Some(asked) = args.text("role") {
        let role = role(asked)?;
        if role == DOCUMENTATION && filled(draft, id) {
            return Err(format!("{what} is filled in by the app, so it can't hold notes for people."));
        }
        change("role", role.into(), format!("role {role}"));
    }
    if let Some(on) = args.flag("on") {
        change("on", on.into(), format!("switched {}", if on { "on" } else { "off" }));
    }
    if let Some(asked) = args.number("depth") {
        let depth = depth(asked);
        let news = if depth.is_null() { "back in the list".into() } else { format!("in the chat at depth {depth}") };
        change("depth", depth, news);
    }
    if let Some(order) = args.number("order") {
        change("order", order.into(), format!("order {order}"));
    }
    if let Some(only) = args.get("only").and_then(Value::as_array) {
        let only: Vec<&str> = only.iter().filter_map(Value::as_str).collect();
        if let Some(unknown) = only.iter().find(|occasion| !OCCASIONS.contains(occasion)) {
            return Err(format!("“{unknown}” is no kind of reply. There are {}.", OCCASIONS.join(", ")));
        }
        let none = only.is_empty() && draft.get(&place(id, "only")).is_null();
        if !none {
            let news = if only.is_empty() { "sent every time".into() } else { format!("only for {}", only.join(", ")) };
            change("only", only.into(), news);
        }
    }
    if let Some(last) = args.flag("final") {
        if !OVERRIDDEN.contains(&id) {
            return Err("Only Main Prompt and Post-History Instructions can be replaced by a card's own text.".into());
        }
        let news = if last { "safe from a card's own text" } else { "open to a card's own text" };
        change("final", last.into(), news.into());
    }
    let told = told.join(", ");
    Ok(Done::edit(format!("{what}: {told}"), changes, format!("{what} changed: {told}.")))
}

fn setting(draft: &Draft, args: &Args) -> Outcome {
    let asked = args.needed("setting")?;
    let same = |setting: &&Setting| {
        let key = plain(setting.key);
        key == plain(asked) || key.strip_prefix("openai") == Some(&plain(asked))
    };
    let Some(setting) = SETTINGS.iter().find(same) else {
        let keys: Vec<&str> = SETTINGS.iter().map(|setting| setting.key).collect();
        return Err(format!("“{asked}” isn't a setting you can change. There are {}.", keys.join(", ")));
    };
    let value = args.get("value").ok_or_else(|| left_out("value"))?;
    let value = match setting.kind {
        Takes::Switch => switch(value).map_or(value.clone(), Value::from),
        Takes::OneOf(_) => value.as_str().map_or(value.clone(), |word| word.trim().to_lowercase().into()),
        _ => value.clone(),
    };
    let value = setting.read(&value).map_err(|takes| format!("{} takes {takes}.", setting.key))?;
    let key = setting.key;
    let mut told = format!("{key} is now {}.", js::stringify(&value));
    if key == "openai_max_tokens" && js::truthy(draft.get("openai_max_tokens_unlimited")) {
        told.push_str(" It counts for nothing while openai_max_tokens_unlimited is true.");
    }
    Ok(Done::edit(key, draft.changing(key, value), told))
}

/// What a block is, without what it says.
fn about(draft: &Draft, id: &str) -> String {
    let part = |part: &str| draft.get(&place(id, part));
    let mut about = format!("name=\"{}\"", name(draft, id));
    if called(draft, id) != format!("“{}”", name(draft, id)) {
        about.push_str(&format!(" id=\"{id}\""));
    }
    about.push_str(if js::truthy(part("on")) { " on" } else { " off" });
    if !filled(draft, id) {
        about.push_str(&format!(" role=\"{}\"", part("role").as_str().unwrap_or("system")));
    }
    let depth = part("depth");
    if !depth.is_null() {
        about.push_str(&format!(" depth=\"{}\"", js::stringify(depth)));
        let order = part("order");
        if !order.is_null() && js::to_number(order) != Some(100.0) {
            about.push_str(&format!(" order=\"{}\"", js::stringify(order)));
        }
    }
    let only: Vec<&str> = part("only").as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !only.is_empty() {
        about.push_str(&format!(" only=\"{}\"", only.join(", ")));
    }
    if js::truthy(part("final")) {
        about.push_str(" final");
    }
    about
}

fn shown(draft: &Draft, id: &str) -> String {
    let about = about(draft, id);
    match draft.text(&place(id, "content")) {
        _ if filled(draft, id) => format!("<block {about}>(filled in by the app)</block>"),
        "" => format!("<block {about}></block>"),
        text => format!("<block {about}>\n{text}\n</block>"),
    }
}

/// All of a preset: its blocks in the order they are sent, then its settings.
pub(super) fn show(draft: &Draft) -> String {
    let blocks = draft.list("prompts").into_iter().map(|id| shown(draft, id));
    blocks.chain(std::iter::once(settings(draft))).collect::<Vec<_>>().join("\n")
}

/// The same without the texts, for a preset that is read a block at a time.
fn outline(draft: &Draft) -> String {
    let blocks = draft.list("prompts").into_iter().map(|id| {
        let length = draft.text(&place(id, "content")).chars().count();
        format!("<block {}>{length} characters</block>", about(draft, id))
    });
    blocks.chain(std::iter::once(settings(draft))).collect::<Vec<_>>().join("\n")
}

fn settings(draft: &Draft) -> String {
    let set = SETTINGS.iter().filter(|setting| !draft.get(setting.key).is_null());
    let lines = set.map(|setting| format!("{}: {}\n", setting.key, js::stringify(draft.get(setting.key))));
    format!("<settings>\n{}</settings>", lines.collect::<String>())
}

/// What somebody else changed, a sentence or more for each.
pub(super) fn news(seen: &Draft, now: &Draft) -> Vec<String> {
    let mut news = Vec::new();
    let (before, after) = (seen.list("prompts"), now.list("prompts"));
    news.extend(
        before.iter().filter(|id| !after.contains(id)).map(|id| format!("The user removed {}.", called(seen, id))),
    );
    for (index, id) in after.iter().enumerate() {
        let what = called(now, id);
        if !before.contains(id) {
            let where_to = match index.checked_sub(1) {
                Some(ahead) => format!("after {}", called(now, after[ahead])),
                None => "at the top".into(),
            };
            news.push(format!("The user added a block {where_to}:\n{}", shown(now, id)));
            continue;
        }
        if name(seen, id) != name(now, id) {
            news.push(format!("The user renamed {} to {what}.", called(seen, id)));
        }
        let content = place(id, "content");
        if seen.text(&content) != now.text(&content) {
            news.push(text_news(&what, seen.text(&content), now.text(&content)));
        }
        let rest = ["on", "role", "depth", "order", "only", "final"];
        if rest.iter().any(|part| seen.get(&place(id, part)) != now.get(&place(id, part))) {
            news.push(format!("The user changed how {what} is set up. It is now <block {}>.", about(now, id)));
        }
    }
    let both = |list: &[&str], other: &[&str]| -> Vec<String> {
        list.iter().filter(|id| other.contains(id)).map(|id| (*id).to_owned()).collect()
    };
    if both(&before, &after) != both(&after, &before) {
        let names: Vec<String> = after.iter().map(|id| called(now, id)).collect();
        news.push(format!("The user moved blocks. The order is now: {}.", names.join(", ")));
    }
    for setting in SETTINGS.iter().filter(|setting| seen.get(setting.key) != now.get(setting.key)) {
        let value = |draft: &Draft| match draft.get(setting.key) {
            Value::Null => "not set".into(),
            value => js::stringify(value),
        };
        news.push(format!("The user changed {} from {} to {}.", setting.key, value(seen), value(now)));
    }
    news
}
