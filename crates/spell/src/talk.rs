//! What people write that is in no dictionary and still isn't a mistake: a drawn out “nooooo”, a stammered “W-what”,
//! somebody who is “goin'” somewhere, and all the noises they make.

use crate::letters::{APOSTROPHE, is_vowel, spell, write};

/// Noises. Whoever makes one may draw out any letter of it.
const NOISES: &str = "ha hah haha he heh hehe hi hihi ho hoho hu huhu huh hm mhm hmph hmf hmp hng hnf hn nhn ngh nghk gnh mph mf mfh m mh \
    um uhm erm er uh uhuh uhhuh nuh nah ah aha eh ehe oh oho ohoho ugh urgh argh agh arg ack gah gak gr gra br brt pf pft pfw psh psht pst \
    sh ssh tch tsk tk tut ts tsh hs mwah mwuah muah aw awh ow owh yow ew ewh eugh blegh bleh blah bluh meh feh pah bah wah wahey wo woah \
    whoa wow whew phew fiu yay yip yipe ye yea yeah yeh yah ya yas yo yoink yop yup yep yuh nop nope nuhuh noo zz ak eek ik eep mep merp \
    meow miaow mrow mrp nya nyah rawr rar hisss fwip fwoosh fwomp womp thwip thwump thunk thwack clonk bonk boop bop beep blep blorp plink \
    plonk sploosh squee skree skritch vroom zoom kaboom boing oink squelch schlick shlick glug gulp slurp splat sniffle sniff snrk snk \
    snort hic achoo atchoo ahem ahm lol lolol lmao lmfao rofl xd ooh oo oof oop oops owo uwu eww jeez geez sheesh yikes yoohoo tada welp";

/// Words that lost their beginning, which an apostrophe stands for.
const CLIPPED: &str = "em til till cause cuz coz bout round nother nuff neath cept fraid tis twas twere twill twould ere is im er ello ight \
    kay sup scuse splain gainst mongst nless pon tude merica member course stead specially nana tever n ave ow ome ead ang ard un ole ol";

/// Words that lost their end.
const DROPPED: &str =
    "an o th ol wi jus las nex mos mus tha wha tho lil fo mo po so ha gi gimm ma thas cha ya tol col han lan sen";

/// What is written after an apostrophe, and belongs to any word that can stand before it.
const ENDINGS: [&str; 6] = ["s", "d", "ll", "ve", "re", "m"];

fn is_in(list: &str, word: &str) -> bool {
    list.split_ascii_whitespace().any(|one| one == word)
}

/// Whether this word is that one with some of its letters drawn out.
fn is_drawn_out(word: &str, from: &str) -> bool {
    let (mut word, mut from) = (word.as_bytes(), from.as_bytes());
    let many = |all: &[u8]| all.iter().take_while(|&&one| one == all[0]).count();
    while let (Some(a), Some(b)) = (word.first(), from.first()) {
        let (here, there) = (many(word), many(from));
        if a != b || here < there {
            return false;
        }
        (word, from) = (&word[here..], &from[there..]);
    }
    word.is_empty() && from.is_empty()
}

/// Whether this is a noise somebody makes.
pub fn is_noise(letters: &[u8]) -> bool {
    let word = write(letters);
    if NOISES.split_ascii_whitespace().any(|noise| is_drawn_out(&word, noise)) {
        return true;
    }
    // Hahahaha, lalala, nonono: the same two letters over and over, the last of them maybe only half.
    let two = &letters[..2.min(letters.len())];
    let vowel = two.iter().any(|&one| is_vowel(one));
    letters.len() >= 5 && vowel && letters.chunks(2).all(|some| two.starts_with(some))
}

/// The words this may be one of, drawn out. Three of a letter in a row are too many for any other, and in the middle
/// of a word only a vowel can be held.
pub fn undrawn(letters: &[u8]) -> Vec<Vec<u8>> {
    let held = |(at, three): (usize, &[u8])| {
        let same = three[0] == three[1] && three[1] == three[2];
        let ends = at == 0 || at + 3 == letters.len() || letters.get(at + 3) == Some(&three[0]);
        same && (ends || is_vowel(three[0]))
    };
    if !letters.windows(3).enumerate().any(held) {
        return Vec::new();
    }
    // Each of them may have been one or two.
    let mut all: Vec<Vec<u8>> = vec![Vec::new()];
    let mut at = 0;
    while at < letters.len() {
        let many = letters[at..].iter().take_while(|&&one| one == letters[at]).count();
        let one = letters[at];
        let twice = many >= 2 && all.len() <= 16;
        let singles = if many >= 3 || many == 1 { all.clone() } else { Vec::new() };
        for word in &mut all {
            word.extend(std::iter::repeat_n(one, if twice { 2 } else { 1 }));
        }
        if twice {
            all.extend(singles.into_iter().map(|mut word| {
                word.push(one);
                word
            }));
        }
        at += many;
    }
    all
}

/// `goin'` and the like, as it is without a drawl.
pub fn undropped(letters: &[u8]) -> Option<Vec<u8>> {
    let whole = letters.strip_suffix(&spell("in")?[..])?;
    (whole.len() >= 2).then(|| [whole, &spell("ing").unwrap_or_default()[..]].concat())
}

/// Whether this stands for a longer word after an apostrophe.
pub fn is_clipped(letters: &[u8]) -> bool {
    is_in(CLIPPED, &write(letters))
}

/// The same for one before an apostrophe, as in “bread an' butter”.
pub fn is_dropped(letters: &[u8]) -> bool {
    is_in(DROPPED, &write(letters))
}

/// The word before an ending that any word can have.
pub fn before_ending(letters: &[u8]) -> Option<(&[u8], &'static str)> {
    let at = letters.iter().rposition(|&letter| letter == APOSTROPHE)?;
    let after = write(&letters[at + 1..]);
    let ending = ENDINGS.into_iter().find(|one| *one == after)?;
    (at > 0).then_some((&letters[..at], ending))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(word: &str) -> Vec<u8> {
        spell(word).unwrap()
    }

    #[test]
    fn people_make_noises() {
        for noise in [
            "hmmm", "Mhm", "ughhh", "aaaargh", "pfffft", "shhh", "grrrr", "hahahaha", "ahahah", "lalala", "Tch",
            "hmph", "nngh", "oooh", "ooof", "ahhh", "brrr", "zzz",
        ] {
            assert!(is_noise(&letters(noise)), "{noise}");
        }
        for word in ["teh", "thier", "hapy", "lamp", "becuase", "nana", "of", "soo"] {
            assert!(!is_noise(&letters(word)), "{word}");
        }
    }

    #[test]
    fn a_drawn_out_word_is_that_word() {
        let has = |drawn: &str, word: &str| undrawn(&letters(drawn)).contains(&letters(word));
        assert!(has("nooooo", "no") && has("sooo", "so") && has("goooood", "good") && has("yesss", "yes"));
        assert!(has("sleeeepy", "sleepy") && has("hellooooo", "hello") && has("pleeeease", "please"));
        assert!(undrawn(&letters("hello")).is_empty() && undrawn(&letters("heello")).is_empty());
        assert!(undrawn(&letters("litttle")).is_empty(), "nobody can hold a t");
    }

    #[test]
    fn letters_people_leave_out() {
        assert_eq!(undropped(&letters("goin")), Some(letters("going")));
        assert_eq!(undropped(&letters("in")), None);
        assert!(is_clipped(&letters("em")) && !is_clipped(&letters("lamp")));
        assert!(is_dropped(&letters("an")) && !is_dropped(&letters("lamp")));
        let before = |word: &str| before_ending(&letters(word)).map(|(before, after)| (write(before), after));
        assert_eq!(before("Mira's"), Some(("mira".into(), "s")));
        assert_eq!(before("everyone'll"), Some(("everyone".into(), "ll")));
        assert_eq!([before("could'nt"), before("'s"), before("lamps")], [None, None, None]);
    }
}
