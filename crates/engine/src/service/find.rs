//! Looks for words in the chat on screen, for as long as somebody wants to see where they are.

use std::sync::Arc;

use super::Service;
use crate::find::{Finding, find};
use crate::transcript::Row;

/// The words, and the messages they were looked for in.
type Sought = (Arc<str>, Arc<[Arc<Row>]>);

#[derive(Default)]
pub(super) struct Seeker {
    /// What is looked for.
    pub words: Option<Arc<str>>,
    /// What was looked through for that.
    seen: Option<Sought>,
    number: u64,
}

impl Service {
    /// Looks again if the words or the messages are others by now.
    pub(super) fn show_finding(&mut self) {
        let seeker = &mut self.seeker;
        let current = self.current.as_ref().and_then(|id| self.open.iter().find(|open| open.chat.id == *id));
        let (Some(words), Some(open)) = (&seeker.words, current) else {
            if seeker.seen.take().is_some() {
                self.shared.show(|view| view.finding = None);
            }
            return;
        };
        let rows = open.rows();
        let same = |(old, seen): &Sought| old == words && Arc::ptr_eq(seen, rows);
        if seeker.seen.as_ref().is_some_and(same) {
            return;
        }
        seeker.number += 1;
        let finding = Finding {
            number: seeker.number,
            chat: open.chat.id.as_str().into(),
            words: Arc::clone(words),
            hits: find(rows, words),
        };
        seeker.seen = Some((Arc::clone(words), Arc::clone(rows)));
        self.shared.show(|view| view.finding = Some(Arc::new(finding)));
    }
}
