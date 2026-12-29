//! Who stands where in the list: you on the card, your other versions with you, and everybody else
//! under it.

use wackchatter_engine::{Somebody, by_use};
use wackchatter_story::alphabet::Alphabetical;

#[derive(Debug, Default, PartialEq)]
pub struct Roster<'a> {
    pub you: Option<&'a Somebody>,
    /// You and your other versions, whoever they are all versions of first. Empty for somebody
    /// without any.
    pub versions: Vec<&'a Somebody>,
    /// Everybody else, the ones used last first, each with how many versions they stand for.
    pub others: Vec<(&'a Somebody, usize)>,
}

/// The versions of a persona, by what sets them apart.
pub fn versions<'a>(personas: &'a [Somebody], of: &str) -> Vec<&'a Somebody> {
    let mut versions: Vec<_> = personas.iter().filter(|one| one.base.as_deref() == Some(of)).collect();
    versions.sort_by_cached_key(|one| (Alphabetical::of(one.label.as_ref().unwrap_or(&one.who.name)), one.id.clone()));
    versions
}

fn finds(one: &Somebody, wanted: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(wanted);
    has(&one.who.name) || has(&one.description) || one.label.as_deref().is_some_and(has)
}

/// Somebody and their versions are one row. Whoever looks for something gets every version on a row
/// of its own, since it may be one of those.
pub fn roster<'a>(personas: &'a [Somebody], you: Option<&str>, recent: &[String], wanted: &str) -> Roster<'a> {
    let find = |id: &str| personas.iter().find(|one| *one.id == *id);
    let you = you.and_then(find);
    let base = |one: &'a Somebody| one.base.as_deref().unwrap_or(&one.id);
    let yours = you.map(base);
    let of_you = yours.map(|yours| versions(personas, yours)).unwrap_or_default();
    let versions_of_you =
        if of_you.is_empty() { Vec::new() } else { yours.and_then(find).into_iter().chain(of_you).collect() };

    // Somebody's version that was used stands for them.
    let recent: Vec<String> = recent.iter().map(|id| find(id).map_or(&**id, base).to_owned()).collect();
    let wanted = wanted.trim().to_lowercase();
    let others = if wanted.is_empty() {
        let bases = personas.iter().filter(|one| one.base.is_none() && Some(&*one.id) != yours);
        by_use(bases, &recent).into_iter().map(|one| (one, versions(personas, &one.id).len())).collect()
    } else {
        let found = personas.iter().filter(|one| you.is_none_or(|you| you.id != one.id) && finds(one, &wanted));
        by_use(found, &recent).into_iter().map(|one| (one, 0)).collect()
    };
    Roster { you, versions: versions_of_you, others }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use wackchatter_engine::Speaker;
    use wackchatter_story::palette::Choice;
    use wackchatter_story::prompt::{PersonaPlace, Role};

    use super::*;

    fn somebody(id: &str, name: &str, version: Option<(&str, &str)>, description: &str) -> Somebody {
        Somebody {
            id: id.into(),
            who: Arc::new(Speaker { name: name.into(), ..Speaker::default() }),
            label: version.map(|(_, label)| label.into()),
            intro: description.into(),
            base: version.map(|(of, _)| of.into()),
            description: description.into(),
            tokens: 0,
            place: PersonaPlace::Prompt,
            deep: (2, Role::System),
            book: None,
            colors: Choice::default(),
        }
    }

    fn everybody() -> Vec<Somebody> {
        vec![
            somebody("ada", "Ada", None, "Keeps bees."),
            somebody("sea", "Ada", Some(("ada", "At sea")), "Keeps the log."),
            somebody("ball", "Ada", Some(("ada", "a ball")), "Keeps time."),
            somebody("bo", "Bo", None, "Rows."),
            somebody("cy", "Cy", None, "Keeps out of it."),
        ]
    }

    fn ids(of: &[&Somebody]) -> Vec<String> {
        of.iter().map(|one| one.id.to_string()).collect()
    }

    fn others(roster: &Roster<'_>) -> Vec<(String, usize)> {
        roster.others.iter().map(|(one, count)| (one.id.to_string(), *count)).collect()
    }

    #[test]
    fn a_person_is_one_row_and_you_are_on_the_card() {
        let all = everybody();
        let is =
            |roster: &Roster<'_>| (roster.you.map(|you| you.id.to_string()), ids(&roster.versions), others(roster));
        let row = |id: &str, count| (id.to_owned(), count);
        assert_eq!(
            is(&roster(&all, Some("sea"), &[], "")),
            (Some("sea".into()), vec!["ada".into(), "ball".into(), "sea".into()], vec![row("bo", 0), row("cy", 0)])
        );
        assert_eq!(
            is(&roster(&all, Some("bo"), &[], "")),
            (Some("bo".into()), vec![], vec![row("ada", 2), row("cy", 0)])
        );
        let recent = ["cy".to_owned(), "gone".to_owned(), "sea".to_owned()];
        assert_eq!(
            is(&roster(&all, None, &recent, " ")),
            (None, vec![], vec![row("cy", 0), row("ada", 2), row("bo", 0)])
        );
        assert_eq!(is(&roster(&all, Some("gone"), &[], "")).0, None);
        assert_eq!(roster(&[], None, &recent, ""), Roster::default());
    }

    #[test]
    fn whoever_looks_finds_versions_too() {
        let all = everybody();
        let found = |you, wanted: &str| -> Vec<String> {
            others(&roster(&all, you, &["cy".to_owned()], wanted)).into_iter().map(|(id, _)| id).collect()
        };
        assert_eq!(found(None, "keeps"), ["cy", "ada", "sea", "ball"]);
        assert_eq!(found(Some("ada"), "KEEPS "), ["cy", "sea", "ball"], "you are on the card already");
        assert_eq!(found(None, "at sea"), ["sea"]);
        assert_eq!(found(None, "nobody"), Vec::<String>::new());
    }
}
