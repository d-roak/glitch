//! Receipt-ordered events from verified local archive bytes.

use super::{Archive, BookRecord, BookResolution, Error, PoolingDeclaration, Sequence};

#[derive(Debug)]
pub struct Received<'a> {
    pub received_ms: u64,
    pub book: &'a BookRecord,
}

pub struct PitFeed<'a> {
    events: Vec<Received<'a>>,
    unavailable_receipts: usize,
}

impl<'a> PitFeed<'a> {
    pub fn events(&self) -> &[Received<'a>] {
        &self.events
    }

    /// Includes v1 fills and outcomes, which have source timestamps only.
    pub fn unavailable_receipts(&self) -> usize {
        self.unavailable_receipts
    }
}

impl Archive {
    pub fn pit_feed(
        &self,
        pooling: Option<&PoolingDeclaration>,
        requires_book_depth: bool,
    ) -> Result<PitFeed<'_>, Error> {
        self.require_pooling(pooling)?;
        let records = self.records();
        let mut unavailable_receipts = records.fills.len() + records.outcomes.len();
        let mut books = Vec::new();
        let mut has_received_snapshot = false;
        for book in &records.books {
            let (token, source, receipt, sequence) = match book {
                BookRecord::Snapshot {
                    token,
                    source_ms,
                    received_ms,
                    sequence,
                    ..
                } => {
                    has_received_snapshot |= received_ms.0.is_some();
                    let sequence = match sequence {
                        Sequence::Sequence { value } => Some(*value),
                        Sequence::Unavailable => None,
                    };
                    (token, source_ms, received_ms, sequence)
                }
                BookRecord::Gap {
                    token,
                    source_ms,
                    received_ms,
                } => (token, source_ms, received_ms, None),
            };
            if let Some(received) = receipt.0 {
                books.push(((received, token, *source, sequence), book));
            } else {
                unavailable_receipts += 1;
            }
        }
        if requires_book_depth
            && (self.provenance().book_resolution != BookResolution::Event
                || !has_received_snapshot)
        {
            return Err(Error::Unavailable("decision-time book depth"));
        }
        books.sort_unstable_by_key(|(key, _)| *key);
        Ok(PitFeed {
            events: books
                .into_iter()
                .map(|((received_ms, ..), book)| Received { received_ms, book })
                .collect(),
            unavailable_receipts,
        })
    }
}
