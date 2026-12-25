//! A colour for each contender, the same wherever they are seen.

use std::collections::HashMap;

/// How many colours there are.
pub const COLOURS: usize = 8;

/// For somebody who isn't in the pool any more. It goes by their name, because a place in a list by
/// rating would give them another one after every round.
fn fallback(id: &str) -> usize {
    let hash = id.encode_utf16().fold(0i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)));
    hash.rem_euclid(COLOURS as i32) as usize
}

/// Which colour each of these has where all of them are seen together. The place in the pool decides
/// it, and nobody has the same as somebody beside them while there are colours left.
pub fn colours(ids: &[&str], pool: &[&str]) -> Vec<usize> {
    let wanted = |id: &str| {
        let at = pool.iter().rposition(|other| *other == id);
        at.map_or_else(|| fallback(id), |at| at % COLOURS)
    };
    let mut taken = [false; COLOURS];
    let mut given: HashMap<&str, usize> = HashMap::new();
    for &id in ids {
        let colour = wanted(id);
        if !given.contains_key(id) && !taken[colour] {
            taken[colour] = true;
            given.insert(id, colour);
        }
    }
    for &id in ids {
        if !given.contains_key(id) {
            let colour = taken.iter().position(|taken| !taken).unwrap_or_else(|| wanted(id));
            taken[colour] = true;
            given.insert(id, colour);
        }
    }
    ids.iter().map(|id| given[id]).collect()
}
