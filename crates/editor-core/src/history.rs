use std::collections::VecDeque;

use crate::EditorError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct History {
    entries: VecDeque<Box<[PixelChange]>>,
    cursor: usize,
    budget_bytes: usize,
    used_bytes: usize,
}

impl History {
    pub(crate) const fn new(budget_bytes: usize) -> Self {
        Self { entries: VecDeque::new(), cursor: 0, budget_bytes, used_bytes: 0 }
    }

    pub(crate) const fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub(crate) fn record(&mut self, changes: Box<[PixelChange]>) {
        for discarded in self.entries.drain(self.cursor..) {
            self.used_bytes -= batch_bytes(&discarded);
        }
        self.used_bytes += batch_bytes(&changes);
        self.entries.push_back(changes);
        while self.used_bytes > self.budget_bytes
            && let Some(oldest) = self.entries.pop_front()
        {
            self.used_bytes -= batch_bytes(&oldest);
        }
        self.cursor = self.entries.len();
    }

    pub(crate) fn undo(&mut self) -> Result<&[PixelChange], EditorError> {
        self.cursor = self.cursor.checked_sub(1).ok_or(EditorError::HistoryEmpty)?;
        Ok(&self.entries[self.cursor])
    }

    pub(crate) fn redo(&mut self) -> Result<&[PixelChange], EditorError> {
        let changes = self.entries.get(self.cursor).ok_or(EditorError::HistoryEmpty)?;
        self.cursor += 1;
        Ok(changes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PixelChange {
    pub(crate) position: u32,
    pub(crate) before: u8,
    pub(crate) after: u8,
}

fn batch_bytes(changes: &[PixelChange]) -> usize {
    const BATCH_OVERHEAD_BYTES: usize = 64;
    BATCH_OVERHEAD_BYTES + size_of_val(changes)
}
