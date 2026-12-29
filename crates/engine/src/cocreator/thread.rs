//! Which of the things that were said still count.
//!
//! A session's file only grows, so going back in a conversation, or asking for another take, crosses
//! out what was there instead of deleting it. A take that was put aside can be had again: what was
//! sent up to it is still the same to the letter, and the provider may still have it in its cache.

use super::desk::Entry;

/// What a line of the file is to the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// No part of it: an edit by hand, a setting.
    None,
    /// The app's own words, which may lead up to what the person says next.
    Lead,
    /// Anything else that is said in it.
    Said,
}

impl Part {
    fn of(entry: &Entry) -> Self {
        match entry {
            Entry::Note { .. } | Entry::Opening { summary: None, .. } => Self::Lead,
            // A summary stands for everything before it, whatever is said after.
            Entry::Opening { .. } | Entry::Said { .. } | Entry::Reply { .. } | Entry::Answer { .. } => Self::Said,
            _ => Self::None,
        }
    }
}

/// Something the person said, and what came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// Where the app's words before it begin.
    start: usize,
    /// Which line of the file it is.
    pub said: usize,
    /// The lines of each take that was put aside. The one that counts is brought up to date only when
    /// it is put aside itself.
    takes: Vec<Vec<usize>>,
    /// Which take counts.
    pub shown: usize,
}

impl Turn {
    pub fn takes(&self) -> usize {
        self.takes.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Thread {
    parts: Vec<Part>,
    counts: Vec<bool>,
    pub turns: Vec<Turn>,
}

impl Thread {
    pub fn of(entries: &[Entry]) -> Self {
        let mut thread = Self::default();
        entries.iter().for_each(|entry| _ = thread.add(entry));
        thread
    }

    /// Whether this line is still a part of the conversation.
    pub fn counts(&self, line: usize) -> bool {
        self.counts[line]
    }

    /// The lines that are, from this one on.
    pub fn from(&self, line: usize) -> impl DoubleEndedIterator<Item = usize> + '_ {
        (line..self.parts.len()).filter(|line| self.counts[*line] && self.parts[*line] != Part::None)
    }

    /// Takes in the next line. Says whether that crossed out others, or brought them back.
    pub fn add(&mut self, entry: &Entry) -> bool {
        let line = self.parts.len();
        let changed = match entry {
            Entry::Said { .. } => {
                let leads = self.from(0).rev().take_while(|line| self.parts[*line] == Part::Lead);
                let start = leads.last().unwrap_or(line);
                self.turns.push(Turn { start, said: line, takes: vec![Vec::new()], shown: 0 });
                false
            }
            Entry::Back { turn } => match self.turns.get(*turn) {
                Some(turned) => {
                    self.cross_out(turned.start);
                    self.turns.truncate(*turn);
                    true
                }
                None => false,
            },
            Entry::Again => self.put_aside().map(|turn| turn.takes.push(Vec::new())).is_some_and(|()| self.show_last()),
            Entry::Take { number } if self.turns.last().is_some_and(|turn| *number < turn.takes()) => {
                self.put_aside();
                if let Some(turn) = self.turns.last_mut() {
                    turn.shown = *number;
                    for line in &turn.takes[*number] {
                        self.counts[*line] = true;
                    }
                }
                true
            }
            _ => false,
        };
        self.parts.push(Part::of(entry));
        self.counts.push(true);
        changed
    }

    fn show_last(&mut self) -> bool {
        self.turns.last_mut().map(|turn| turn.shown = turn.takes.len() - 1).is_some()
    }

    fn cross_out(&mut self, from: usize) {
        let lines: Vec<usize> = self.from(from).collect();
        lines.into_iter().for_each(|line| self.counts[line] = false);
    }

    /// Crosses out what came of the last thing the person said, and remembers it as a take.
    fn put_aside(&mut self) -> Option<&mut Turn> {
        let said = self.turns.last()?.said;
        let lines = self.from(said + 1).collect();
        self.cross_out(said + 1);
        let turn = self.turns.last_mut()?;
        turn.takes[turn.shown] = lines;
        Some(turn)
    }
}
