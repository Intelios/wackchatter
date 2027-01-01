//! The letters English is written in, each as a small number.

/// From 1 on, in this order. There is no room for more than 63.
const LETTERS: [char; 62] = [
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's', 't', 'u', 'v', 'w',
    'x', 'y', 'z', '\'', '-', '.', 'à', 'á', 'â', 'ã', 'ä', 'å', 'æ', 'ç', 'è', 'é', 'ê', 'ë', 'ì', 'í', 'î', 'ï', 'ñ',
    'ò', 'ó', 'ô', 'õ', 'ö', 'ø', 'ù', 'ú', 'û', 'ü', 'ý', 'œ', 'š', 'ž', 'ā', 'ō',
];
/// How many there are without an accent, and what stands inside of words.
pub const PLAIN: u8 = 29;
pub const APOSTROPHE: u8 = 27;
pub const HYPHEN: u8 = 28;

/// The number of a letter, large or small.
pub fn letter(c: char) -> Option<u8> {
    match c {
        'a'..='z' => Some(c as u8 - b'a' + 1),
        'A'..='Z' => Some(c as u8 - b'A' + 1),
        '’' | 'ʼ' => Some(APOSTROPHE),
        '\u{2010}' | '\u{2011}' => Some(HYPHEN),
        _ => {
            let small = if c.is_ascii() { c } else { c.to_lowercase().next()? };
            LETTERS.iter().skip(26).position(|&one| one == small).map(|n| n as u8 + 27)
        }
    }
}

/// The letter with this number.
pub fn written(letter: u8) -> char {
    LETTERS[usize::from(letter) - 1]
}

/// All of a word, unless there is something in it that English isn't written in.
pub fn spell(word: &str) -> Option<Vec<u8>> {
    word.chars().map(letter).collect()
}

pub fn write(letters: &[u8]) -> String {
    letters.iter().map(|&one| written(one)).collect()
}

/// The letter under an accent.
pub fn bare(letter: u8) -> u8 {
    let plain = match letter {
        30..=35 => 'a',
        37 => 'c',
        38..=41 => 'e',
        42..=45 => 'i',
        46 => 'n',
        47..=52 => 'o',
        53..=56 => 'u',
        57 => 'y',
        59 => 's',
        60 => 'z',
        61 => 'a',
        62 => 'o',
        _ => return letter,
    };
    plain as u8 - b'a' + 1
}

pub fn is_vowel(letter: u8) -> bool {
    matches!(written(bare(letter)), 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_has_its_own_number() {
        for (n, &one) in LETTERS.iter().enumerate() {
            assert_eq!(letter(one), Some(n as u8 + 1), "{one}");
            assert_eq!(written(n as u8 + 1), one);
        }
        assert_eq!(write(&spell("Naïve-ISH").unwrap()), "naïve-ish");
        assert_eq!(write(&spell("I’M").unwrap()), "i'm");
        assert_eq!([letter('ß'), letter('д'), letter(' '), letter('3')], [None; 4]);
    }

    #[test]
    fn an_accent_comes_off() {
        for (with, without) in "àáâãäåçèéêëìíîïñòóôõöøùúûüýšžāō".chars().zip("aaaaaaceeeeiiiinoooooouuuuyszao".chars())
        {
            assert_eq!(written(bare(letter(with).unwrap())), without, "{with}");
        }
        assert_eq!(written(bare(letter('æ').unwrap())), 'æ');
    }
}
