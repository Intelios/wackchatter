//! The Arena's rounds and tournaments, in `chats.db` beside the chats.
//!
//! Rounds and matches are written once and only ever deleted. The tables are 3.3's.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rusqlite::{Connection, Row, params};
use serde_json::{Value, json};
use wackchatter_story::arena::bracket::{Match, SIZES, Stage, Tournament};
use wackchatter_story::arena::{Round, Side, Usage, Verdict};
use wackchatter_story::js;
use wackchatter_story::random::Random;

use crate::chats::whole;
use crate::{Chats, Error, Result};

/// A library that was made here doesn't have them until somebody plays.
const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS arena_rounds (
        id TEXT PRIMARY KEY, created INTEGER NOT NULL, character_id TEXT NOT NULL, probe TEXT NOT NULL,
        left_id TEXT NOT NULL, left_model TEXT NOT NULL, left_provider TEXT NOT NULL, left_text TEXT NOT NULL,
        right_id TEXT NOT NULL, right_model TEXT NOT NULL, right_provider TEXT NOT NULL, right_text TEXT NOT NULL,
        verdict TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS idx_arena_rounds_created ON arena_rounds(created ASC);
    CREATE TABLE IF NOT EXISTS arena_round_usage (
        round_id TEXT NOT NULL REFERENCES arena_rounds(id) ON DELETE CASCADE, side TEXT NOT NULL,
        connection_id TEXT NOT NULL, prompt_tokens INTEGER, completion_tokens INTEGER, ms INTEGER,
        first_token_ms INTEGER, PRIMARY KEY (round_id, side));
    CREATE TABLE IF NOT EXISTS arena_tournaments (
        id TEXT PRIMARY KEY, created INTEGER NOT NULL, name TEXT NOT NULL, status TEXT NOT NULL,
        size INTEGER NOT NULL, entrants TEXT NOT NULL, stages TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS arena_matches (
        id TEXT PRIMARY KEY, tournament_id TEXT NOT NULL REFERENCES arena_tournaments(id) ON DELETE CASCADE,
        created INTEGER NOT NULL, stage INTEGER NOT NULL, match_index INTEGER NOT NULL, character_id TEXT NOT NULL,
        cue TEXT NOT NULL,
        left_id TEXT NOT NULL, left_model TEXT NOT NULL, left_provider TEXT NOT NULL, left_text TEXT NOT NULL,
        right_id TEXT NOT NULL, right_model TEXT NOT NULL, right_provider TEXT NOT NULL, right_text TEXT NOT NULL,
        verdict TEXT NOT NULL, rerolled INTEGER NOT NULL DEFAULT 0);
    CREATE UNIQUE INDEX IF NOT EXISTS idx_arena_matches_slot ON arena_matches(tournament_id, stage, match_index);";

/// The Arena of one library.
pub struct Arena<'a>(&'a mut Connection);

impl Chats {
    /// The rounds and tournaments, which are in the same file.
    pub fn arena(&mut self) -> Result<Arena<'_>> {
        let database = self.database_mut();
        database.execute_batch(TABLES)?;
        Ok(Arena(database))
    }
}

/// A reply, from the four columns that start at `at`.
fn side(row: &Row<'_>, at: usize) -> rusqlite::Result<Side> {
    let text = |at| row.get_ref(at)?.as_str().map(Arc::from).map_err(rusqlite::Error::from);
    Ok(Side { contender: text(at)?, model: text(at + 1)?, provider: text(at + 2)?, text: text(at + 3)?, usage: None })
}

fn text(row: &Row<'_>, at: usize) -> rusqlite::Result<Arc<str>> {
    Ok(row.get_ref(at)?.as_str()?.into())
}

impl Arena<'_> {
    /// Every round, the first one first.
    pub fn rounds(&self) -> Result<Vec<Arc<Round>>> {
        let mut query = self.0.prepare_cached(
            "SELECT round_id, side, connection_id, prompt_tokens, completion_tokens, ms, first_token_ms
               FROM arena_round_usage",
        )?;
        let number =
            |row: &Row<'_>, at| Ok::<_, rusqlite::Error>(row.get::<_, Option<i64>>(at)?.map(i64::unsigned_abs));
        let used = query.query_map([], |row| {
            let left = row.get_ref(1)?.as_str()? == "left";
            let usage = Usage {
                connection: text(row, 2)?,
                read: number(row, 3)?,
                written: number(row, 4)?,
                took: number(row, 5)?,
                began: number(row, 6)?,
            };
            Ok(((text(row, 0)?, left), usage))
        })?;
        let mut used: HashMap<(Arc<str>, bool), Usage> = used.collect::<rusqlite::Result<_>>()?;
        let mut query = self.0.prepare_cached(
            "SELECT id, created, character_id, probe, left_id, left_model, left_provider, left_text,
                    right_id, right_model, right_provider, right_text, verdict
               FROM arena_rounds ORDER BY created, rowid",
        )?;
        let rounds = query.query_map([], |row| {
            let id = text(row, 0)?;
            let mut usage = |left| used.remove(&(Arc::clone(&id), left));
            Ok(Arc::new(Round {
                created: whole(row, 1)?,
                card: text(row, 2)?,
                cue: text(row, 3)?,
                left: Side { usage: usage(true), ..side(row, 4)? },
                right: Side { usage: usage(false), ..side(row, 8)? },
                // One that nobody understands compares nothing.
                verdict: Verdict::read(row.get_ref(12)?.as_str()?).unwrap_or(Verdict::Bad),
                id,
            }))
        })?;
        Ok(rounds.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_round(&mut self, round: &Round) -> Result<()> {
        let transaction = self.0.transaction()?;
        let Round { id, created, card, cue, left, right, verdict } = round;
        transaction
            .prepare_cached("INSERT INTO arena_rounds VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?
            .execute(params![
                id,
                created,
                card,
                cue,
                left.contender,
                left.model,
                left.provider,
                left.text,
                right.contender,
                right.model,
                right.provider,
                right.text,
                verdict.word()
            ])?;
        for (side, usage) in [("left", &left.usage), ("right", &right.usage)] {
            let Some(Usage { connection, read, written, took, began }) = usage else { continue };
            let number = |number: &Option<u64>| number.and_then(|number| i64::try_from(number).ok());
            transaction
                .prepare_cached("INSERT INTO arena_round_usage VALUES (?, ?, ?, ?, ?, ?, ?)")?
                .execute(params![id, side, connection, number(read), number(written), number(took), number(began)])?;
        }
        Ok(transaction.commit()?)
    }

    /// Takes out every round for which this holds, and says how many those were.
    fn remove_rounds(&mut self, which: &str, params: &[&str]) -> Result<usize> {
        let params = rusqlite::params_from_iter(params);
        // What they used goes along with them.
        Ok(self.0.execute(&format!("DELETE FROM arena_rounds WHERE {which}"), params)?)
    }

    /// Takes out every round somebody played in.
    pub fn remove_contender(&mut self, contender: &str) -> Result<usize> {
        self.remove_rounds("left_id = ?1 OR right_id = ?1", &[contender])
    }

    pub fn clear_rounds(&mut self) -> Result<usize> {
        self.remove_rounds("TRUE", &[])
    }

    /// Every tournament with the matches that were played in it, the first one first.
    pub fn tournaments(&self) -> Result<Vec<Tournament>> {
        let mut query = self.0.prepare_cached(
            "SELECT tournament_id, id, created, stage, match_index, character_id, cue,
                    left_id, left_model, left_provider, left_text,
                    right_id, right_model, right_provider, right_text, verdict, rerolled
               FROM arena_matches ORDER BY created, rowid",
        )?;
        let place =
            |row: &Row<'_>, at| Ok::<_, rusqlite::Error>(usize::try_from(whole(row, at)?).unwrap_or(usize::MAX));
        let played = query.query_map([], |row| {
            let one = Match {
                id: text(row, 1)?,
                created: whole(row, 2)?,
                stage: place(row, 3)?,
                place: place(row, 4)?,
                card: text(row, 5)?,
                cue: text(row, 6)?,
                left: side(row, 7)?,
                right: side(row, 11)?,
                left_won: row.get_ref(15)?.as_str()? == "left",
                again: whole(row, 16)? != 0,
            };
            // Somebody has to have won, so one that says neither is none.
            let decided = matches!(row.get_ref(15)?.as_str()?, "left" | "right");
            Ok(decided.then_some((text(row, 0)?, one)))
        })?;
        let mut matches: HashMap<Arc<str>, Vec<Match>> = HashMap::new();
        for (tournament, one) in played.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().flatten() {
            matches.entry(tournament).or_default().push(one);
        }
        let mut query = self.0.prepare_cached(
            "SELECT id, created, name, status, size, entrants, stages FROM arena_tournaments ORDER BY created, rowid",
        )?;
        let tournaments = query.query_map([], |row| {
            let id = text(row, 0)?;
            let list = |at| -> rusqlite::Result<Vec<Value>> {
                let list = js::parse(row.get_ref(at)?.as_str()?).unwrap_or_default();
                Ok(list.as_array().cloned().unwrap_or_default())
            };
            let word = |value: &Value| value.as_str().map(js::trim).unwrap_or_default().into();
            let mut entrants: Vec<Arc<str>> =
                list(5)?.iter().map(word).filter(|id: &Arc<str>| !id.is_empty()).collect();
            let mut seen = HashSet::new();
            entrants.retain(|id| seen.insert(Arc::clone(id)));
            let said = |stage: &Value, key: &str| stage.get(key).and_then(Value::as_str).unwrap_or_default().into();
            let stages = list(6)?;
            let stages = stages.iter().map(|one| Stage { card: said(one, "characterId"), cue: said(one, "cue") });
            Ok(Tournament {
                created: whole(row, 1)?,
                name: row.get(2)?,
                abandoned: row.get_ref(3)?.as_str()? == "abandoned",
                size: Some(place(row, 4)?).filter(|size| SIZES.contains(size)).unwrap_or(SIZES[0]),
                entrants,
                stages: stages.collect(),
                matches: matches.remove(&id).unwrap_or_default(),
                id,
            })
        })?;
        Ok(tournaments.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a tournament, with whatever has been played in it.
    pub fn add_tournament(&mut self, tournament: &Tournament) -> Result<()> {
        let Tournament { id, created, name, abandoned, size, entrants, stages, matches } = tournament;
        let stages = stages.iter().map(|stage| json!({ "characterId": *stage.card, "cue": *stage.cue }));
        let entrants: Vec<&str> = entrants.iter().map(|id| &**id).collect();
        let transaction = self.0.transaction()?;
        transaction.prepare_cached("INSERT INTO arena_tournaments VALUES (?, ?, ?, ?, ?, ?, ?)")?.execute(params![
            id,
            created,
            name,
            status(*abandoned),
            i64::try_from(*size).unwrap_or_default(),
            js::stringify(&entrants),
            js::stringify(&stages.collect::<Vec<_>>())
        ])?;
        matches.iter().try_for_each(|one| add_match(&transaction, id, one))?;
        Ok(transaction.commit()?)
    }

    /// Calls a tournament something else, gives it up, or goes on with it. Nothing else of it changes.
    pub fn set_tournament(&mut self, id: &str, name: &str, abandoned: bool) -> Result<()> {
        self.0.execute(
            "UPDATE arena_tournaments SET name = ?, status = ? WHERE id = ?",
            params![name, status(abandoned), id],
        )?;
        Ok(())
    }

    /// Deletes a tournament and all that was played in it.
    pub fn remove_tournament(&mut self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM arena_tournaments WHERE id = ?", [id])?;
        Ok(())
    }

    /// Adds a match. There can only be one in a place.
    pub fn add_match(&mut self, tournament: &str, one: &Match) -> Result<()> {
        add_match(self.0, tournament, one)
    }

    /// Has everything that was played with a card know it by its new file.
    pub(crate) fn follow(&mut self, from: &str, to: &str) -> Result<()> {
        for table in ["arena_rounds", "arena_matches"] {
            let change = format!("UPDATE {table} SET character_id = ?2 WHERE character_id = ?1");
            self.0.execute(&change, [from, to])?;
        }
        // What is still to be played with it as well, or there would be no way on.
        let mut plans = self.tournaments()?;
        plans.retain(|plan| plan.stages.iter().any(|stage| *stage.card == *from));
        for plan in plans {
            let stages = plan.stages.iter().map(|stage| {
                json!({ "characterId": if *stage.card == *from { to } else { &stage.card }, "cue": *stage.cue })
            });
            let stages = js::stringify(&stages.collect::<Vec<_>>());
            self.0.execute("UPDATE arena_tournaments SET stages = ? WHERE id = ?", params![stages, plan.id])?;
        }
        Ok(())
    }

    /// Brings what was done here over into `fresh`, a newer copy of the same library, and says of what by
    /// its id. It goes as with chats: whatever is newer than `since` was done after the first copy was
    /// made, and what is in `ours` was brought before. Without a `since` there was no other library.
    pub(crate) fn bring(&self, fresh: &mut Arena<'_>, since: Option<i64>, ours: &HashSet<&str>) -> Result<Vec<String>> {
        let is_new = |created: i64| since.is_none_or(|since| created > since);
        let mut brought = Vec::new();
        let (mine, theirs) = (self.rounds()?, fresh.rounds()?);
        let ids = |rounds: &[Arc<Round>]| rounds.iter().map(|round| Arc::clone(&round.id)).collect::<HashSet<_>>();
        let (here, there) = (ids(&mine), ids(&theirs));
        for round in mine.iter().filter(|round| is_new(round.created) || ours.contains(&*round.id)) {
            if !there.contains(&round.id) {
                fresh.add_round(round)?;
            }
            brought.push(round.id.to_string());
        }
        for round in theirs.iter().filter(|round| !is_new(round.created) && !here.contains(&round.id)) {
            fresh.remove_rounds("id = ?", &[&round.id])?;
        }

        let went_on = |one: &Tournament| is_new(one.created) || one.matches.iter().any(|one| is_new(one.created));
        let (mine, theirs) = (self.tournaments()?, fresh.tournaments()?);
        for one in mine.iter().filter(|one| went_on(one) || ours.contains(&*one.id)) {
            match theirs.iter().find(|other| other.id == one.id) {
                None => fresh.add_tournament(one)?,
                Some(other) if other == one => {}
                Some(other) if went_on(other) => {
                    // Only whoever played both can say which is the right one.
                    let another = |one: &Match| Match { id: Random::new().uuid().into(), ..one.clone() };
                    let twice = Tournament {
                        id: Random::new().uuid().into(),
                        name: format!("{} (from WackChatter 4)", one.name),
                        matches: one.matches.iter().map(another).collect(),
                        ..one.clone()
                    };
                    fresh.add_tournament(&twice)?;
                    brought.push(twice.id.to_string());
                    continue;
                }
                Some(other) => {
                    for new in one.matches.iter().filter(|one| other.matches.iter().all(|it| it.id != one.id)) {
                        fresh.add_match(&one.id, new)?;
                    }
                    fresh.set_tournament(&one.id, &one.name, one.abandoned)?;
                }
            }
            brought.push(one.id.to_string());
        }
        for other in theirs.iter().filter(|other| !went_on(other)) {
            match mine.iter().find(|one| one.id == other.id) {
                None => fresh.remove_tournament(&other.id)?,
                // Nothing says when it was called something else, and here is where it was looked at last.
                Some(one) => fresh.set_tournament(&one.id, &one.name, one.abandoned)?,
            }
        }
        Ok(brought)
    }
}

fn status(abandoned: bool) -> &'static str {
    if abandoned { "abandoned" } else { "active" }
}

fn add_match(database: &Connection, tournament: &str, one: &Match) -> Result<()> {
    let Match { id, created, stage, place, card, cue, left, right, left_won, again } = one;
    let [stage, place] = [*stage, *place].map(|at| i64::try_from(at).unwrap_or(i64::MAX));
    let taken = database
        .prepare_cached("SELECT 1 FROM arena_matches WHERE tournament_id = ? AND stage = ? AND match_index = ?")?
        .exists(params![tournament, stage, place])?;
    if taken {
        return Err(Error::Played);
    }
    database
        .prepare_cached("INSERT INTO arena_matches VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?
        .execute(params![
            id,
            tournament,
            created,
            stage,
            place,
            card,
            cue,
            left.contender,
            left.model,
            left.provider,
            left.text,
            right.contender,
            right.model,
            right.provider,
            right.text,
            if *left_won { "left" } else { "right" },
            again
        ])?;
    Ok(())
}

#[cfg(test)]
mod tests;
