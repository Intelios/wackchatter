//! What is wrong and what isn't, by the words that go into the app.

use super::*;
use crate::split::lines;

const NONE: [&str; 0] = [];

fn nobody() -> Own {
    Own::default()
}

/// The words of a text that are marked, by how they are wrong.
fn marked<'t>(text: &'t str, own: &Own) -> [Vec<&'t str>; 2] {
    let marks = Speller::english().check(text, own);
    [Kind::Misspelled, Kind::WrongWord]
        .map(|kind| marks.iter().filter(|mark| mark.kind == kind).map(|mark| &text[mark.at.clone()]).collect())
}

/// What is offered for a word of a text.
fn offered(text: &str, word: &str, own: &Own) -> Vec<String> {
    let at = text.find(word).unwrap();
    Speller::english().suggest(text, &(at..at + word.len()), own)
}

fn best(text: &str, word: &str) -> String {
    offered(text, word, &nobody()).into_iter().next().unwrap_or_default()
}

#[test]
fn every_kind_of_slip_is_found_and_put_right() {
    let slips = [
        // Two letters the wrong way round.
        "teh the, thier their, becuase because, recieve receive, freind friend, wierd weird",
        // One too few, and one too many.
        "goverment government, begining beginning, adress address, writting writing, untill until, occassion occasion",
        "tommorow tomorrow, neccessary necessary, embarass embarrass, realy really",
        // The key beside it.
        "wprld world, hpuse house, thougjt thought",
        // Another vowel, and as it sounds.
        "seperate separate, definately definitely, existance existence, grammer grammar, calender calendar",
        "fone phone, enuf enough, rythm rhythm, concious conscious, nife knife, skool school",
        // No room between two, and no apostrophe.
        "alot a_lot, infront in_front, dont don't, couldnt couldn't, youre you're, cant can't",
    ];
    for pair in slips.iter().flat_map(|some| some.split(", ")) {
        let (typed, meant) = pair.split_once(' ').unwrap();
        let text = format!("{typed} ");
        assert_eq!(marked(&text, &nobody())[0], [typed], "{typed}");
        assert_eq!(Speller::english().guess(typed, &nobody())[0], meant.replace('_', " "), "{typed}");
    }
}

#[test]
fn a_guess_is_written_like_what_it_stands_for() {
    assert_eq!([best("Teh end", "Teh"), best("TEH END", "TEH")], ["The", "THE"]);
    assert!(marked("The TEH and the KGBX.", &nobody())[0].is_empty(), "a few large letters stand for something");
    assert_eq!(best("Dont go", "Dont"), "Don't");
    assert_eq!(best("I saw him on wendsday", "wendsday"), "Wednesday");
    assert_eq!([best("a big smike", "smike"), best("and then Wiliam came", "Wiliam")], ["smile", "William"]);
}

#[test]
fn what_stands_beside_a_word_says_which_one_was_meant() {
    assert_eq!(best("a peice of cake", "peice"), "piece");
    assert_eq!(best("on this ocasion", "ocasion"), "occasion");
    let far = Speller::english().guess("ther", &nobody());
    assert!(["the", "there", "their", "they"].iter().filter(|word| far.iter().any(|one| one == *word)).count() >= 3);
    assert_eq!(best("over ther by the door", "ther"), "there");
    assert_eq!(best("they took off ther coats", "ther"), "their");
}

#[test]
fn both_ways_to_spell_are_right_and_the_british_comes_first() {
    let both = "The colour of the gray sky, the color of the grey theatre and the theater. He realised, she realized.";
    assert_eq!(marked(both, &nobody()), [NONE; 2]);
    assert_eq!(best("a warm coluor", "coluor"), "colour");
    assert_eq!(best("she relised it", "relised"), "realised");
    assert_eq!(best("she relized it", "relized"), "realized", "whoever writes a z means it");
}

#[test]
fn people_who_talk_are_let_be() {
    for text in [
        "W-what? N-no, I- I didn't... d-don't look at me like that!",
        "Th-that is wh-what I mean, be-because I ca-can't beca-because...",
        "I th... that is... she was go… going. Wh..what? Shoul... should I?",
        "Nooooo! Sooo good. Yesss. Pleeeease, stooop.",
        "Mhm. Hmm, ugh... Tch. Ahh, oof. Hahaha! Shhh. Pfft. Aaaargh!",
        "I'm goin' home, an' you're comin' with me. Get 'em, y'all! 'Cause I ain't stayin'.",
        "gonna wanna gotta kinda dunno lemme gimme",
        "*smirks* \"okay...\" (whispers) ~teasingly~ **no**",
        "Everyone'll see. Mira's cat, the girls' room, James's coat.",
    ] {
        assert_eq!(marked(text, &nobody()), [NONE; 2], "{text}");
    }
}

#[test]
fn what_somebody_stammers_does_not_stand_between_words() {
    assert_eq!(marked("Y-y-your crazy, you know.", &nobody())[1], ["your"]);
    assert_eq!(
        marked("I d-d-don't kn-kn-know. I...got... got in a fight. Is... there like a test?", &nobody()),
        [NONE; 2]
    );
    assert_eq!(best("She smiles at her fr-fr-freind.", "freind"), "friend");
}

#[test]
fn only_what_breaks_off_is_let_be() {
    assert_eq!(marked("Teh... end. Adn... then definatly... recieve…", &nobody())[0].len(), 4);
    assert_eq!(marked("It is th, and wh is it", &nobody())[0], ["th", "wh"]);
    assert_eq!(marked("Wh-waht is thier-", &nobody())[0], ["waht", "thier"]);
}

#[test]
fn names_are_let_be_unless_they_are_a_slip() {
    for text in [
        "Kaelthar walks to Vexholm with Ysolde and Zorblax.",
        "She smiles at Xiulan. Nyxaria smiles back.",
        "Sarah, Hiroshi and Oluwaseun met in Ljubljana.",
    ] {
        assert_eq!(marked(text, &nobody())[0], NONE, "{text}");
    }
    assert_eq!(marked("Freind or foe? Becuase I can't tell.", &nobody())[0], ["Freind", "Becuase"]);
}

#[test]
fn what_is_no_text_is_no_mistake() {
    for text in [
        "{{chra}} and {{getvar::teh}} and <teh> and </teh>",
        "Look at `let teh = 1;` or https://teh.example/recieve?wierd=1 or teh@example.org",
        "```\nteh\n```",
        "/impersonte",
        "snake_csae camelCsae teh_file.json 3rd 20kg 4x4 v1.2.3b",
        "Привет, как дела? こんにちは。你好！ Γειά σου. שלום",
    ] {
        assert_eq!(marked(text, &nobody()), [NONE; 2], "{text}");
    }
}

#[test]
fn right_words_in_the_wrong_place_are_found() {
    for (text, word, meant) in [
        ("This game is in a league of it's own.", "it's", "its"),
        ("They lost there way in the woods.", "there", "their"),
        ("I don't want to loose you.", "loose", "lose"),
        ("Your going to regret this.", "Your", "You're"),
        ("You should of told me.", "of", "have"),
        ("He is taller then his brother.", "then", "than"),
        ("Whose there? she calls into the dark.", "Whose", "Who's"),
    ] {
        assert_eq!(marked(text, &nobody()), [vec![], vec![word]], "{text}");
        assert_eq!(best(text, word), meant, "{text}");
        let right = text.replacen(word, meant, 1);
        assert_eq!(marked(&right, &nobody()), [NONE; 2], "{right}");
    }
}

#[test]
fn an_apostrophe_is_missing_or_it_isnt() {
    let speller = Speller::english();
    for word in ["im", "dont", "Didnt", "THATS", "youre", "ive"] {
        assert!(speller.lacks_apostrophe(word), "{word}");
    }
    for word in ["in", "smol", "mira", "it's", "i", "", "gloomwisp"] {
        assert!(!speller.lacks_apostrophe(word), "{word}");
    }
}

#[test]
fn a_word_in_a_name_is_still_a_word() {
    let own = nobody().words(["The", "Keeper", "Of", "Ysolde"].map(|word| (word, 1)), 1000);
    assert_eq!(offered("I saw teh cat", "teh", &own)[0], "the");
    assert_eq!(offered("a kepeer", "kepeer", &own)[0], "keeper");
    assert_eq!(offered("I saw ysodle", "ysodle", &own)[0], "Ysolde");
}

#[test]
fn a_name_is_no_word_in_the_wrong_place() {
    for text in
        ["See you on Wed then, or on Thu.", "I think May knows Will well.", "Then Kaelthar smiled, then Ysolde did."]
    {
        assert_eq!(marked(text, &nobody())[1], NONE, "{text}");
    }
    assert_eq!(marked("I think Ill go home now.", &nobody())[1], ["Ill"]);
}

#[test]
fn nobody_is_told_off_in_the_middle_of_a_sentence() {
    for text in ["They lost their", "I think your", "He gave it to", "She said she", "I saw the", "I think you're"] {
        assert_eq!(marked(text, &nobody())[1], NONE, "{text}");
    }
    assert_eq!(marked("They lost their. ", &nobody())[1], ["their"]);
}

#[test]
fn nothing_is_offered_for_what_is_right() {
    assert!(offered("The lamp is lit.", "lamp", &nobody()).is_empty());
    assert!(offered("The lamp is lit.", " ", &nobody()).is_empty());
    assert!(Speller::english().suggest("", &(0..0), &nobody()).is_empty());
}

#[test]
fn their_own_words_are_right_and_are_offered() {
    let own = nobody().words([("Kaelthar", 40), ("wyrmling", 5)], 100_000);
    assert_eq!(marked("Kaelthar feeds the wyrmling, and kaelthar smiles.", &own)[0], NONE);
    assert_eq!(marked("The wyrmling sleeps.", &nobody())[0], ["wyrmling"]);
    assert_eq!(marked("Then Kaelthr feeds the wyrmlin.", &own)[0], ["Kaelthr", "wyrmlin"]);
    assert_eq!(offered("Then Kaelthr feeds it", "Kaelthr", &own)[0], "Kaelthar");
    assert_eq!(offered("Then kaeltar feeds it", "kaeltar", &own)[0], "Kaelthar", "it has a capital wherever it is");
    assert_eq!(offered("feeds the wyrmlin", "wyrmlin", &own)[0], "wyrmling");
}

#[test]
fn what_was_meant_before_is_meant_again() {
    let text = "Take your brolly";
    let own = nobody().fixes([("qblr", "umbrella", 1.0), ("ther", "three", 6.0)]);
    assert_eq!(offered("Take a qblr", "qblr", &own)[0], "umbrella");
    assert_eq!(offered("ther", "ther", &own)[0], "three");
    assert_eq!(marked(text, &own)[0], NONE);
    let own = nobody().fixes([("arainy", "a rainy", 1.0), ("arainy", "a rainy", 1.0)]);
    assert_eq!(offered("It was arainy day", "arainy", &own)[0], "a rainy");
}

#[test]
fn what_is_only_likely_leaves_a_say_to_the_words_around_it() {
    let own = nobody().fixes([("desrt", "dessert", 0.5)]);
    let first = |text: &str, own: &Own| offered(text, "desrt", own)[0].clone();
    assert_eq!([first("desrt", &nobody()), first("desrt", &own)], ["desert", "dessert"]);
    assert_eq!(first("They crossed the desrt on foot", &own), "desert");
}

#[test]
fn both_ways_to_spell_a_word_are_the_same() {
    let speller = Speller::english();
    for [one, other] in [["color", "colour"], ["Realize", "realise"], ["a color", "a colour"], ["it’s", "It's"]] {
        assert!(speller.is_same(one, other) && speller.is_same(other, one), "{one}, {other}");
    }
    assert!(!speller.is_same("color", "colon") && !speller.is_same("a lot", "alot"));
}

#[test]
fn what_was_left_stays_quiet_there_and_nowhere_else() {
    let text = "They lost there way.";
    let three = between(text, &(10..15));
    assert_eq!((three, between(text, &(11..15)), between("", &(0..0))), (["lost", "there", "way"], [""; 3], [""; 3]));
    let own = nobody().left([three]);
    assert_eq!(marked(text, &nobody())[1], ["there"]);
    assert_eq!(marked(text, &own)[1], NONE);
    assert_eq!(marked("They left there coats here.", &own)[1], ["there"]);
}

#[test]
fn a_slip_is_told_from_another_word() {
    let speller = Speller::english();
    for (typed, meant) in
        [("teh", "the"), ("recieve", "receive"), ("Kaelthr", "Kaelthar"), ("wat", "what"), ("dont", "don't")]
    {
        assert!(speller.is_slip(typed, meant), "{typed}");
    }
    for (typed, meant) in [("teh", "teh"), ("teh", "wonderful"), ("sword", "blade"), ("happy", "sad"), ("你", "the")] {
        assert!(!speller.is_slip(typed, meant), "{typed} {meant}");
    }
    assert!(speller.is_word("lamp") && speller.is_word("Lamp"));
    assert!(
        !speller.is_word("Sarah") && !speller.is_word("wyrmling") && !speller.is_word("teh") && !speller.is_word("")
    );
}

/// Numbers that look random and are the same every time.
fn random(seed: u64) -> impl FnMut(usize) -> usize {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    move |below| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as usize % below
    }
}

#[test]
fn no_text_breaks_it() {
    let bits = [
        "a",
        "e",
        "i",
        "t",
        "h",
        "s",
        "z",
        "T",
        "A",
        "'",
        "’",
        "-",
        "_",
        "*",
        "\"",
        " ",
        " ",
        " ",
        "\n",
        ".",
        ",",
        "…",
        "{{",
        "}}",
        "<",
        ">",
        "/",
        "`",
        "```",
        "http://",
        "@",
        "0",
        "7",
        "é",
        "ñ",
        "ß",
        "ø",
        "İ",
        "ı",
        "ŉ",
        "e\u{301}",
        "\u{200b}",
        "\u{200d}",
        "\u{ad}",
        "👍",
        "👩‍🚀",
        "ж",
        "Ω",
        "ا",
        "ש",
        "你",
        "の",
        "한",
        "\r\n",
        "\t",
        "\u{feff}",
        "\u{202e}",
        "ﬁ",
        "Ⅷ",
        "teh ",
        "it's ",
        "their ",
        "your ",
        "Kael",
        "n't",
        "-what",
    ];
    let own = nobody().words([("Kaelthar", 3)], 100).fixes([("teh", "the", 2.0)]).left([["a", "it's", "a"]]);
    for seed in 0..3_000 {
        let mut next = random(seed + 1);
        let text: String = (0..next(24)).map(|_| bits[next(bits.len())]).collect();
        let marks = Speller::english().check(&text, &own);
        let lines = lines(&text).into_iter().flat_map(|line| {
            let marks = Speller::english().check(&text[line.clone()], &own);
            marks.into_iter().map(move |mark| Mark { at: line.start + mark.at.start..line.start + mark.at.end, ..mark })
        });
        assert_eq!(marks, lines.collect::<Vec<_>>(), "{text:?}, line by line");
        assert!(marks.is_sorted_by(|a, b| a.at.end <= b.at.start), "{text:?}: {marks:?}");
        for mark in marks {
            assert!(text.get(mark.at.clone()).is_some_and(|word| !word.is_empty()), "{text:?}: {mark:?}");
            let offered = Speller::english().suggest(&text, &mark.at, &own);
            assert!(
                offered.len() <= 3 && offered.iter().all(|word| *word != text[mark.at.clone()]),
                "{text:?}: {offered:?}"
            );
        }
    }
}

#[test]
fn words_without_room_between_them_come_apart() {
    for (text, meant) in [
        ("We meet inthe park.", "in the"),
        ("She laughs outloud at it.", "out loud"),
        ("He says that everytime we meet.", "every time"),
        ("They hang out alot these days.", "a lot"),
        ("It is somewhere inbetween them.", "in between"),
        ("It fell offthe table.", "off the"),
    ] {
        assert_eq!(best(text, &meant.replace(' ', "")), meant, "{text}");
    }
}

#[test]
fn it_knows_by_heart_what_letters_do_not_tell() {
    assert_eq!(best("He shaked his head.", "shaked"), "shook");
    assert_eq!(best("She sweeped the floor.", "sweeped"), "swept");
    assert_eq!(best("It is one fourty in the morning.", "fourty"), "forty");
    let by_itself = Speller::english().clone().by_itself();
    assert_ne!(by_itself.guess("shaked", &nobody())[0], "shook", "that is what the list is for");
    // Somebody who means something else by it knows better, even once.
    let own = nobody().fixes([("shaked", "shaken", 1.0), ("teh", "tech", 1.0)]);
    assert_eq!(["shaked", "teh"].map(|typed| Speller::english().guess(typed, &own)[0].clone()), ["shaken", "tech"]);
}

#[test]
fn whose_it_is_may_lack_its_apostrophe() {
    assert_eq!(best("It is different from everyone elses.", "elses"), "else's");
    assert_eq!(best("That is everybodys fault.", "everybodys"), "everybody's");
    let own = nobody().words([("Kaelthar", 50)], 10_000);
    let text = "She takes kaelthars sword.";
    assert_eq!(Speller::english().suggest(text, &(10..19), &own)[0], "Kaelthar's");
    // More of something there is only one of is no apostrophe.
    assert_eq!(best("She buys new furnitures.", "furnitures"), "furniture");
}

#[test]
fn two_words_that_never_belong_together_are_found() {
    for (text, wrong, meant) in [
        ("I'm not a fan per say.", "say", "se"),
        ("Here is a sneak peak of it.", "peak", "peek"),
        ("Bare with me.", "Bare", "Bear"),
        ("They hold each others hands.", "others", "other's"),
    ] {
        assert_eq!(marked(text, &nobody()), [&[][..], &[wrong]], "{text}");
        assert_eq!(offered(text, wrong, &nobody()), [meant], "{text}");
    }
    let own = nobody().left([["per", "say", ""]]);
    assert_eq!(marked("I'm not a fan per say.", &own), [NONE; 2]);
    assert_eq!(marked("They say it once per day, and others say it twice.", &nobody()), [NONE; 2]);
}

#[test]
fn words_of_today_are_words() {
    let text =
        "lmk in like ten mins, imma be doomscrolling. He's defo a normie, lowkey, and that retcon was a shitshow.";
    assert_eq!(marked(text, &nobody()), [NONE; 2]);
}
