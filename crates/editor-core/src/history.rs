use std::collections::VecDeque;

use crate::{
    Added, EditorError, Project, Rect,
    command::{ImageCel, MapLayer, Surface, Target, bounds},
    model::{ColorChange, LIMITS, LayerCells, LayerChange, StructureChange},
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

    pub(crate) fn clear(&mut self) {
        *self = Self::new(self.budget_bytes);
    }

    pub(crate) const fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.cursor < self.entries.len()
    }

    pub(crate) fn target(&self) -> Option<Target> {
        self.entries.back().map(Record::target)
    }

    pub(crate) fn record(&mut self, changes: Record) {
        if self.target().is_some_and(|target| target != changes.target()) {
            self.clear();
        }
        if self.cursor == self.entries.len() && changes.is_toggle() && self.entries.back() == Some(&changes) {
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
pub(crate) struct Change<V> {
    pub(crate) position: u32,
    pub(crate) before: V,
    pub(crate) after: V,
}

pub(crate) type Changes<V> = Box<[Change<V>]>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Record {
    Pixels(ImageCel, Changes<u8>),
    Cells(MapLayer, Changes<u32>),
    Structure { image_index: usize, change: StructureChange, bytes: usize },
    MapStructure { at: MapLayer, change: Box<LayerChange<LayerCells>>, bytes: usize },
}

impl Record {
    pub(crate) fn replay(&mut self, project: &mut Project, direction: Direction) -> Option<Added> {
        match self {
            Self::Pixels(cel, changes) => replay_values(cel.values_mut(project), changes, direction),
            Self::Cells(layer, changes) => replay_values(layer.values_mut(project), changes, direction),
            Self::Structure { image_index, change, .. } => return change.swap(&mut project.images[*image_index]),
            Self::MapStructure { at, change, .. } => return change.swap(&mut project.maps[at.map_index], &mut at.layer),
        }
        None
    }

    pub(crate) const fn color_change(&self) -> Option<ColorChange> {
        let Self::Structure { change, .. } = self else { return None };
        change.color_change()
    }

    pub(crate) const fn target(&self) -> Target {
        match self {
            Self::Pixels(ImageCel { image_index, .. }, _) | Self::Structure { image_index, .. } => Target::Image(*image_index),
            Self::Cells(MapLayer { map_index, .. }, _) | Self::MapStructure { at: MapLayer { map_index, .. }, .. } => Target::Map(*map_index),
        }
    }

    pub(crate) fn area(&self, project: &Project) -> Option<Rect> {
        let whole = self.target().rect(project);
        match self {
            Self::Pixels(_, changes) => changed_area(whole, changes),
            Self::Cells(_, changes) => changed_area(whole, changes),
            Self::Structure { .. } | Self::MapStructure { .. } => Some(whole),
        }
    }

    pub(crate) const fn frame(&self) -> Option<usize> {
        match self {
            Self::Pixels(ImageCel { cel, .. }, _) => Some(cel.frame),
            Self::Cells(..) | Self::Structure { .. } | Self::MapStructure { .. } => None,
        }
    }

    fn is_toggle(&self) -> bool {
        match self {
            Self::Structure { change: StructureChange::Layer { change, .. }, .. } => change.is_toggle(),
            Self::MapStructure { change, .. } => change.is_toggle(),
            Self::Pixels(..) | Self::Cells(..) | Self::Structure { .. } => false,
        }
    }

    fn bytes(&self) -> usize {
        LIMITS.history_batch_overhead_bytes
            + match self {
                Self::Pixels(_, changes) => size_of_val(changes.as_ref()),
                Self::Cells(_, changes) => size_of_val(changes.as_ref()),
                Self::Structure { bytes, .. } | Self::MapStructure { bytes, .. } => *bytes,
            }
    }
}

pub(crate) fn replay_values<V: Copy>(values: &mut [V], changes: &[Change<V>], direction: Direction) {
    for change in changes {
        values[change.position as usize] = match direction {
            Direction::Undo => change.before,
            Direction::Redo => change.after,
        };
    }
}

pub(crate) fn changed_area<V>(whole: Rect, changes: &[Change<V>]) -> Option<Rect> {
    bounds(whole.width, changes.iter().map(|change| change.position))
}
