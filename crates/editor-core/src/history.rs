use std::collections::VecDeque;

use crate::{
    CelPosition, EditorError,
    model::{Cel, Frame, FrameRange, LIMITS, Layer, LayerChange, StructureChange},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct History {
    entries: VecDeque<Record>,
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

    pub(crate) fn can_redo(&self) -> bool {
        self.cursor < self.entries.len()
    }

    pub(crate) fn record(&mut self, changes: Record) {
        if self.cursor == self.entries.len()
            && let Record::Structure(StructureChange::Layer { change, .. }) = &changes
            && matches!(change.as_ref(), LayerChange::Visibility | LayerChange::Lock)
            && self.entries.back() == Some(&changes)
        {
            self.entries.pop_back();
            self.used_bytes -= changes.bytes();
            self.cursor -= 1;
            return;
        }
        for discarded in self.entries.drain(self.cursor..) {
            self.used_bytes -= discarded.bytes();
        }
        self.used_bytes += changes.bytes();
        self.entries.push_back(changes);
        while self.used_bytes > self.budget_bytes
            && let Some(oldest) = self.entries.pop_front()
        {
            self.used_bytes -= oldest.bytes();
        }
        self.cursor = self.entries.len();
    }

    pub(crate) fn step(&mut self, direction: Direction) -> Result<&mut Record, EditorError> {
        let next = match direction {
            Direction::Undo => self.cursor.checked_sub(1).ok_or(EditorError::HistoryEmpty)?,
            Direction::Redo => self.cursor + 1,
        };
        let changes = self.entries.get_mut(self.cursor.min(next)).ok_or(EditorError::HistoryEmpty)?;
        self.cursor = next;
        Ok(changes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PixelChange {
    pub(crate) position: u32,
    pub(crate) before: u8,
    pub(crate) after: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Record {
    Pixels(CelPosition, Box<[PixelChange]>),
    Structure(StructureChange),
}
impl Record {
    fn bytes(&self) -> usize {
        LIMITS.history_batch_overhead_bytes
            + match self {
                Self::Pixels(_, changes) => size_of_val(changes.as_ref()),
                Self::Structure(StructureChange::Layer { payload, .. }) => size_of::<(Layer, Cel)>() + payload,
                Self::Structure(StructureChange::Frame { payload, .. }) => size_of::<Frame>() + payload,
                Self::Structure(StructureChange::Range { payload, .. }) => size_of::<FrameRange>() + payload,
                Self::Structure(StructureChange::Color(..) | StructureChange::Append(_)) => size_of::<[u8; 4]>(),
            }
    }
}
