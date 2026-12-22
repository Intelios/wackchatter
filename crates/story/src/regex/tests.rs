//! 3.3's own tests for these scripts, kept case by case.

use super::*;
use serde_json::json;

fn script(edit: impl FnOnce(&mut Script)) -> Script {
    let mut script = Script::read(&json!({ "scriptName": "test", "placement": [1, 2], "markdownOnly": true }), "test");
    edit(&mut script);
    script
}

fn replacing(find: &str, replace: &str) -> Script {
    script(|s| {
        s.find_regex = find.into();
        s.replace_string = replace.into();
    })
}

/// Knows the two names scripts use.
struct Names(&'static str);

impl Macros for Names {
    fn expand(&mut self, text: &str, _: &str) -> String {
        text.replace("{{char}}", self.0).replace("{{user}}", "You").replace("{{nope}}", "")
    }
    fn expand_escaped(&mut self, text: &str, _: &str) -> String {
        text.replace("{{char}}", &escape(self.0)).replace("{{user}}", "You")
    }
}

const SCREEN: At = At { on: On::Screen, placement: placement::CHARACTER, depth: None };
const PROMPT: At = At { on: On::Prompt, placement: placement::CHARACTER, depth: None };

fn on(script: &Script, text: &str) -> String {
    run(script, text, &mut (), &mut Patterns::default()).unwrap_or_else(|| text.to_owned())
}

#[test]
fn patterns() {
    let first = |find: &str, text: &str| on(&replacing(find, "X"), text);
    assert_eq!(first("a", "aaa"), "Xaa", "a bare pattern has no flags");
    assert_eq!(first("/a/g", "aaa"), "XXX");
    assert_eq!(first("/DRAGON(s)?/gi", "dragons, Dragon"), "X, X");
    assert_eq!(first("/foo/G", "a /foo/G b foo"), "a X b foo", "unknown flags make it all the pattern");
    assert_eq!(first("/foo/gg", "foo /foo/gg"), "foo X", "and so does one flag twice");
    assert_eq!(first("/foo/g1", "foo foo"), "X X", "whatever follows the flags is dropped");
    assert_eq!(first("/foo/x", "foo"), "foo", "a flag the browser refuses does nothing");
    assert_eq!(first("/foo\nbar/", "foo\nbar"), "X", "a pattern can span lines");
    assert_eq!(first("//", "a // b"), "a X b", "two slashes are two slashes");
    assert_eq!(first("/a/b/g", "a/b a/b"), "X X", "the last slash ends the pattern");
    assert_eq!(first("", "text"), "text");
    assert_eq!(first("/[unclosed/", "text"), "text");
    assert_eq!(first("a", ""), "");
    assert_eq!(first("/a.b/s", "a\nb"), "X");
    assert_eq!(first("/^b/m", "a\nb"), "a\nX");
}

/// What a browser allows without the `u` flag, and shared scripts are full of.
#[test]
fn patterns_a_browser_lets_through() {
    let first = |find: &str, text: &str| on(&replacing(find, "X"), text);
    for (find, text, after) in [
        (r"/\-+/g", "a--b", "aXb"),
        (r#"/\"(.*?)\"/g"#, r#"say "hi""#, "say X"),
        (r"/[\w\-']+/g", "it's well-made", "X X"),
        ("/a{/", "a{b", "Xb"),
        ("/]/", "a]b", "aXb"),
        (r"/\</g", "a<b", "aXb"),
        (r"/(?<=\*)[^*]+(?=\*)/g", "*hi*", "*X*"),
        (r"/(\w)\1/g", "aabbc", "XXc"),
        (r"/\p{L}+/gu", "héllo wörld", "X X"),
        (r"/[^\x00-\x7F]/g", "a—b", "aXb"),
        (r"/\u2014/g", "a—b", "aXb"),
        (r"/<details>[\s\S]*?<\/details>/gi", "a<Details>\nx\n</details>b", "aXb"),
        (r"/(?:)/g", "ab", "XaXbX"),
        (r"/x*/g", "abc", "XaXbXcX"),
        (r"/a*/g", "aab", "XXbX"),
        (r"/$/gm", "a\nb", "aX\nbX"),
    ] {
        assert_eq!(first(find, text), after, "{find}");
    }
}

/// A browser sees two characters in an emoji and can keep one of them, which isn't text any more.
#[test]
fn an_emoji_is_one_character() {
    assert_eq!(on(&replacing("/./gu", "X"), "a😀"), "XX");
    assert_eq!(on(&replacing("/./g", "X"), "a😀"), "XX");
    assert_eq!(on(&replacing("/^.(.*)/", "$1"), "😀 hi"), " hi");
}

#[test]
fn replacements() {
    assert_eq!(on(&replacing(r"/(\w+) (\w+)/", "$2 $1"), "hello world"), "world hello");
    assert_eq!(on(&replacing(r"/(?<who>\w+)!/", "hi $<who>"), "Ada!"), "hi Ada");
    assert_eq!(on(&replacing("/world/", "[{{match}}]"), "hello world"), "hello [world]");
    assert_eq!(on(&replacing("/world/", "[$&] $$ $"), "hello world"), "hello [$&] $$ $");
    assert_eq!(on(&replacing("/cat(s)?/", "dog$1"), "cat"), "dog");
    assert_eq!(on(&replacing("/cat(s)?/", "dog$1"), "cats"), "dogs");
    // 3.3 pastes the whole message in for that `$2`.
    assert_eq!(on(&replacing("/cat/", "[$1$2$<x>$99999999999999999999]"), "a cat"), "a []");
    assert_eq!(on(&replacing(r"/<think>[\s\S]*?<\/think>/g", ""), "a<think>hm</think>b"), "ab");
}

#[test]
fn trims_reach_only_the_captures() {
    let trimming = |find: &str, replace: &str, trim: &str| {
        let mut script = replacing(find, replace);
        script.trim_strings = vec![trim.into()];
        script
    };
    assert_eq!(on(&trimming("/say (.+)/", "um: $1", "um "), "say um hello"), "um: hello");
    assert_eq!(on(&trimming("/(.+)/", "$1", ".+"), "a.+b"), "ab");
    let run = |script: &Script, text: &str| run(script, text, &mut Names("Ada"), &mut Patterns::default()).unwrap();
    assert_eq!(run(&trimming("/(.+)/", "$1", "{{char}}: "), "Ada: hello"), "hello");
    assert_eq!(run(&trimming("/(.+)/", "$1", "{{nope}}"), "abc"), "abc");
}

#[test]
fn macros_in_a_script() {
    let run = |script: &Script, text: &str, name| {
        run(script, text, &mut Names(name), &mut Patterns::default()).unwrap_or_else(|| text.into())
    };
    assert_eq!(run(&replacing("/^/", "[{{char}}]: "), "hello", "Ada"), "[Ada]: hello");

    let mut script = replacing("{{char}}", "X");
    assert_eq!(run(&script, "Ada and {{char}}", "Ada"), "Ada and X");
    script.substitute_regex = Substitute::Raw;
    assert_eq!(run(&script, "Ada speaks", "Ada"), "X speaks");
    assert_eq!(run(&script, "Aba speaks", "A.a"), "X speaks", "a dot in a name matches anything");
    script.substitute_regex = Substitute::Escaped;
    assert_eq!(run(&script, "Aba speaks", "A.a"), "Aba speaks");
    assert_eq!(run(&script, "A.a speaks", "A.a"), "X speaks");
}

#[test]
fn escaping_a_name() {
    assert_eq!(escape("a.b*c(d)"), r"a\.b\*c\(d\)");
    assert_eq!(escape("a/b\nc"), r"a\/b\nc");
    assert_eq!(escape("a-z!"), "a-z!", "SillyTavern forgets these two");
}

#[test]
fn where_a_script_runs() {
    for (markdown, prompt, screen_runs, prompt_runs) in
        [(true, false, true, false), (false, true, false, true), (true, true, true, true), (false, false, false, false)]
    {
        let s = script(|s| {
            s.markdown_only = markdown;
            s.prompt_only = prompt;
        });
        assert_eq!((s.applies(SCREEN), s.applies(PROMPT)), (screen_runs, prompt_runs));
    }
    assert!(!script(|s| s.disabled = true).applies(SCREEN));
    assert!(!script(|s| s.placement = vec![1]).applies(SCREEN));
    assert!(!script(|s| s.placement = vec![4]).applies(SCREEN));
}

#[test]
fn how_deep_a_script_reaches() {
    let applies = |min, max, depth| {
        script(|s| {
            s.min_depth = min;
            s.max_depth = max;
        })
        .applies(At { depth, ..SCREEN })
    };
    assert_eq!([0, 1, 3, 4].map(|depth| applies(Some(1), Some(3), Some(depth))), [false, true, true, false]);
    assert!(applies(None, None, Some(99)));
    assert!(applies(Some(-1), None, Some(-1)) && !applies(Some(0), None, Some(-1)));
    assert!(applies(Some(-5), None, Some(0)) && applies(None, Some(-1), Some(9)), "nonsense limits are ignored");
    assert!(applies(Some(5), Some(6), None), "text without a place skips the limits");
}

#[test]
fn scripts_run_in_order() {
    let scripts = [replacing("/cat/g", "dog"), replacing("/dog/g", "bird")];
    assert_eq!(apply("a cat", &scripts, SCREEN, &mut (), &mut Patterns::default()), "a bird");
    assert_eq!(apply("a cat", &scripts, PROMPT, &mut (), &mut Patterns::default()), "a cat");
    assert_eq!(apply("", &scripts, SCREEN, &mut (), &mut Patterns::default()), "");
}

/// Three scripts people share together: the model is told who is speaking, and the reader isn't.
#[test]
fn the_speaker_tag_scripts() {
    let tag = |id: &str, name: &str, at| {
        let mut script = replacing("^[^[]", &format!("[{{{{{name}}}}}]: $0"));
        (script.id, script.placement, script.prompt_only) = (id.into(), vec![at], true);
        script
    };
    let mut hide = replacing(r"^\[({{char}}|{{user}})\]:\s?", "");
    hide.substitute_regex = Substitute::Raw;
    let all = [tag("char", "char", placement::CHARACTER), tag("user", "user", placement::USER), hide.clone()];
    let apply =
        |text: &str, scripts: &[Script], at| apply(text, scripts, at, &mut Names("Ada"), &mut Patterns::default());

    assert_eq!(apply("Hello there.", &all, PROMPT), "[Ada]: Hello there.");
    assert_eq!(apply("Hi Ada.", &all, At { placement: placement::USER, ..PROMPT }), "[You]: Hi Ada.");
    assert_eq!(apply("Hello there.", &all, SCREEN), "Hello there.");
    assert_eq!(apply("[Ada]: Hello there.", &[hide.clone()], SCREEN), "Hello there.");
    assert_eq!(apply("[Ada]: Hello there.", &[hide.clone()], PROMPT), "[Ada]: Hello there.");
    let [char, user, _] = all;
    assert_eq!(apply("Hello there.", &[hide, char, user], SCREEN), "[Ada]: Hello there.");
}

#[test]
fn depth_counts_back_from_the_newest_message() {
    let depths = |messages: &[(bool, &'static str)], continued| super::depths(messages.iter().copied(), continued);
    assert_eq!(depths(&[(false, "one"), (false, "two"), (false, "three")], false), [Some(2), Some(1), Some(0)]);
    assert_eq!(depths(&[(false, "one"), (false, "two"), (false, " \n")], false), [Some(1), Some(0), None]);
    assert_eq!(depths(&[(false, "one"), (true, "two"), (false, "three")], false), [Some(1), None, Some(0)]);
    assert_eq!(depths(&[(false, "one"), (false, "two")], true), [Some(0), Some(-1)]);
    assert_eq!(depths(&[], false), []);
}

/// `regex-usercharhide.json`, a script people share, as SillyTavern exports it.
fn exported() -> Value {
    json!({
        "id": "f535620c-808b-45b9-81f2-47435ff6b161",
        "scriptName": "usercharhide",
        "findRegex": "^\\[({{char}}|{{user}})\\]:\\s?",
        "replaceString": "",
        "trimStrings": [],
        "placement": [1, 2],
        "disabled": false,
        "markdownOnly": true,
        "promptOnly": false,
        "runOnEdit": true,
        "substituteRegex": 1,
        "minDepth": null,
        "maxDepth": null,
    })
}

#[test]
fn an_exported_script_survives_untouched() {
    let script = Script::read(&exported(), "f535620c-808b-45b9-81f2-47435ff6b161");
    assert_eq!(script.substitute_regex, Substitute::Raw);
    assert_eq!(crate::js::stringify_pretty(&script), crate::js::stringify_pretty(&exported()));
}

#[test]
fn reading_a_file() {
    let read = |raw: Value| {
        let mut next = 0;
        Script::read_file(&raw, || {
            next += 1;
            format!("new-{next}")
        })
    };
    assert_eq!(read(exported())[0].id, "new-1");
    assert_eq!(read(json!([exported(), exported()])).len(), 2);
    for other in [json!({ "name": "a lorebook" }), json!({ "scriptName": "  " }), json!("nonsense"), Value::Null] {
        assert!(read(other).is_empty());
    }
}

#[test]
fn a_half_written_script_is_kept() {
    let script = Script::read(
        &json!({ "findRegex": "/[unclosed/", "placement": [1, 4, "x"], "maxDepth": -1, "substituteRegex": 9 }),
        "id",
    );
    assert_eq!(script.find_regex, "/[unclosed/");
    assert_eq!(script.placement, [1, 4]);
    assert_eq!((script.min_depth, script.max_depth), (None, Some(-1)));
    assert_eq!(script.substitute_regex, Substitute::None);
    assert!(script.run_on_edit);
}
