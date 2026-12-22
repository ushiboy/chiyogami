use crate::{
    EditorError, Project,
    history::{History, PixelChange},
    model::{LIMITS, palette_entry},
};

pub struct Editor {
    project: Project,
    revision: u64,
    history: History,
}

impl Editor {
    pub const fn new(project: Project) -> Self {
        Self { project, revision: 0, history: History::new(LIMITS.history_bytes) }
    }

    pub const fn project(&self) -> &Project {
        &self.project
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn apply(&mut self, commands: &[Command]) -> Result<ChangeSet, EditorError> {
        if commands.len() > LIMITS.batch_commands {
            return Err(EditorError::ResourceLimit);
        }
        let mut remaining = LIMITS.batch_pixel_visits;
        for &command in commands {
            let visits = command.checked_pixel_visits(&self.project)?;
            remaining = remaining.checked_sub(visits).ok_or(EditorError::ResourceLimit)?;
        }
        let mut batch = Batch { touched: vec![false; self.project.pixels().len()], project: &mut self.project, changes: Vec::new() };
        for &command in commands {
            batch.draw(command);
        }
        batch.changes.retain_mut(|change| {
            change.after = batch.project.pixels()[change.position as usize];
            change.before != change.after
        });
        if batch.changes.is_empty() {
            return Ok(self.change_set());
        }
        self.history.record(batch.changes.into_boxed_slice());
        Ok(self.advance_revision())
    }

    pub fn undo(&mut self) -> Result<ChangeSet, EditorError> {
        for change in self.history.undo()? {
            self.project.pixels_mut()[change.position as usize] = change.before;
        }
        Ok(self.advance_revision())
    }

    pub fn redo(&mut self) -> Result<ChangeSet, EditorError> {
        for change in self.history.redo()? {
            self.project.pixels_mut()[change.position as usize] = change.after;
        }
        Ok(self.advance_revision())
    }

    fn advance_revision(&mut self) -> ChangeSet {
        self.revision += 1;
        self.change_set()
    }

    fn change_set(&self) -> ChangeSet {
        ChangeSet { revision: self.revision, can_undo: self.history.can_undo() }
    }
}

struct Batch<'a> {
    project: &'a mut Project,
    changes: Vec<PixelChange>,
    touched: Vec<bool>,
}

impl Batch<'_> {
    fn draw(&mut self, command: Command) {
        match command {
            Command::Point { x, y, color } => self.line((x, y), (x, y), color),
            Command::Line { from, to, color } => self.line(from, to, color),
            Command::Fill { x, y, color } => self.fill((x, y), color),
            Command::Rectangle { from, to, color } => {
                for corner in [(from.0, to.1), (to.0, from.1)] {
                    self.line(from, corner, color);
                    self.line(corner, to, color);
                }
            }
        }
    }

    fn line(&mut self, from: (u32, u32), to: (u32, u32), color: u8) {
        let (mut x, mut y) = from.min(to);
        let (end_x, end_y) = from.max(to);
        let dx = i64::from(end_x - x);
        let dy = -i64::from(end_y.abs_diff(y));
        let mut error = dx + dy;
        loop {
            self.paint(self.project.position((x, y)), color);
            if (x, y) == (end_x, end_y) {
                return;
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x += 1;
            }
            if twice <= dx {
                error += dx;
                y = if y < end_y { y + 1 } else { y - 1 };
            }
        }
    }

    fn fill(&mut self, start: (u32, u32), color: u8) {
        let Some(source) = self.paint(self.project.position(start), color) else {
            return;
        };
        let mut pending = vec![start];
        while let Some((x, y)) = pending.pop() {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (Some(nx), Some(ny)) = (x.checked_add_signed(dx), y.checked_add_signed(dy)) else { continue };
                let neighbor = (nx, ny);
                if !self.project.contains(neighbor) {
                    continue;
                }
                let position = self.project.position(neighbor);
                if self.project.pixels()[position as usize] == source {
                    self.paint(position, color);
                    pending.push(neighbor);
                }
            }
        }
    }

    fn paint(&mut self, position: u32, color: u8) -> Option<u8> {
        let index = position as usize;
        let pixel = &mut self.project.pixels_mut()[index];
        if *pixel == color {
            return None;
        }
        let before = std::mem::replace(pixel, color);
        if !self.touched[index] {
            self.touched[index] = true;
            self.changes.push(PixelChange { position, before, after: color });
        }
        Some(before)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Point { x: u32, y: u32, color: u8 },
    Fill { x: u32, y: u32, color: u8 },
    Line { from: (u32, u32), to: (u32, u32), color: u8 },
    Rectangle { from: (u32, u32), to: (u32, u32), color: u8 },
}

impl Command {
    fn checked_pixel_visits(self, project: &Project) -> Result<usize, EditorError> {
        let (from, to, color) = match self {
            Self::Point { x, y, color } | Self::Fill { x, y, color } => ((x, y), (x, y), color),
            Self::Line { from, to, color } | Self::Rectangle { from, to, color } => (from, to, color),
        };
        palette_entry(project.colors(), color)?;
        if !project.contains(from) || !project.contains(to) {
            return Err(EditorError::OutsideImage);
        }
        let dx = from.0.abs_diff(to.0) as usize;
        let dy = from.1.abs_diff(to.1) as usize;
        Ok(match self {
            Self::Fill { .. } => project.pixels().len(),
            Self::Rectangle { .. } if dx != 0 && dy != 0 => 2 * (dx + dy),
            Self::Point { .. } | Self::Line { .. } | Self::Rectangle { .. } => dx.max(dy) + 1,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeSet {
    pub revision: u64,
    pub can_undo: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_editor(width: u32, height: u32) -> Editor {
        Editor::new(Project::new("Star", width, height, &[[0; 4], [255; 4]]).expect("a two-color project"))
    }

    fn assert_drawing(width: u32, height: u32, command: Command, expected: &[u8]) {
        let mut editor = blank_editor(width, height);
        let change = editor.apply(&[command]).expect("a valid drawing command");
        assert_eq!(editor.project().pixels(), expected, "exact pixels for {command:?}");
        assert_eq!(change.revision, 1, "one revision for the entire drawing");
    }

    fn assert_outside_image(command: Command) {
        let mut editor = blank_editor(2, 1);
        let result = editor.apply(&[command]);
        assert_eq!(result, Err(EditorError::OutsideImage), "{command:?} is outside");
        assert_eq!(editor.project().pixels(), [0, 0], "no pixels were drawn");
        assert_eq!(editor.revision(), 0, "rejection keeps the revision");
        assert_eq!(editor.history, History::new(LIMITS.history_bytes), "rejection keeps the history");
    }

    #[test]
    fn a_batch_records_each_net_pixel_change_once() {
        let mut editor = blank_editor(2, 1);
        let fill = Command::Fill { x: 0, y: 0, color: 1 };
        let clear = Command::Fill { x: 1, y: 0, color: 0 };
        editor.apply(&[fill, clear, Command::Point { x: 1, y: 0, color: 1 }]).expect("overlapping writes");
        assert_eq!(editor.history.undo().expect("one recorded batch"), &[PixelChange { position: 1, before: 0, after: 1 }], "only the final change survives");
    }

    #[test]
    fn a_single_pixel_history_batch_costs_64_bytes_plus_its_eight_byte_record() {
        for (budget, retained) in [(71, false), (72, true)] {
            let mut editor = blank_editor(1, 1);
            editor.history = History::new(budget);
            let edit = editor.apply(&[Command::Point { x: 0, y: 0, color: 1 }]).expect("the point is applied");
            assert_eq!(edit.can_undo, retained, "one batch needs exactly 72 bytes with a {budget}-byte budget");
            assert_eq!(editor.project().pixels(), [1], "the edit survives eviction");
        }
    }

    #[test]
    fn the_history_budget_evicts_whole_batches_oldest_first() {
        let mut editor = blank_editor(3, 1);
        editor.history = History::new(2 * 64 + 3 * 8);
        let first = Command::Line { from: (0, 0), to: (1, 0), color: 1 };
        let second = Command::Point { x: 2, y: 0, color: 1 };
        editor.apply(&[first]).expect("two records");
        editor.apply(&[second]).expect("exactly three records");
        editor.undo().expect("undo the second batch");
        editor.undo().expect("the first batch fits at the exact limit");
        editor.redo().expect("redo the first batch");
        editor.redo().expect("redo the second batch");
        editor.apply(&[Command::Point { x: 0, y: 0, color: 0 }]).expect("evict the oldest batch");
        editor.undo().expect("the newest batch is retained");
        editor.undo().expect("the second batch is retained");
        assert_eq!(editor.undo(), Err(EditorError::HistoryEmpty), "the entire oldest batch was evicted");
        assert_eq!(editor.project().pixels(), [1, 1, 0], "eviction preserves the first batch's effect");
    }

    #[test]
    fn a_batch_over_the_history_budget_applies_but_reports_undo_unavailable_and_clears_both_directions() {
        let mut editor = blank_editor(12, 1);
        editor.history = History::new(2 * 72);
        editor.apply(&[Command::Point { x: 0, y: 0, color: 1 }]).expect("one undo record");
        editor.apply(&[Command::Point { x: 11, y: 0, color: 1 }]).expect("a second record");
        let before = editor.undo().expect("one undo and one redo record");
        assert!(before.can_undo, "the first edit remains available before the fill");

        let applied = editor.apply(&[Command::Fill { x: 1, y: 0, color: 1 }]).expect("a 152-byte batch exceeds the 144-byte budget");
        assert_eq!(editor.project().pixels(), [1; 12], "the oversized fill is applied");
        assert_eq!(applied.revision, before.revision + 1, "the fill counts as a successful edit");
        assert!(!applied.can_undo, "the result tells the caller the fill cannot be undone");
        assert_eq!(editor.undo(), Err(EditorError::HistoryEmpty), "the prior undo was discarded");
        assert_eq!(editor.redo(), Err(EditorError::HistoryEmpty), "the prior redo was discarded");
    }

    #[test]
    fn replacing_redo_releases_its_bytes_before_evicting_undo() {
        let mut editor = blank_editor(3, 1);
        editor.history = History::new(2 * 72);
        for x in [0, 1] {
            editor.apply(&[Command::Point { x, y: 0, color: 1 }]).expect("one record");
        }
        editor.undo().expect("leave the second edit in redo");
        editor.apply(&[Command::Point { x: 2, y: 0, color: 1 }]).expect("replace the second edit");
        editor.undo().expect("undo the replacement");
        editor.undo().expect("the original first edit still fits");
        assert_eq!(editor.project().pixels(), [0, 0, 0], "both retained batches were undone");
    }

    #[test]
    fn drawing_a_point_changes_only_the_requested_pixel() {
        assert_drawing(3, 2, Command::Point { x: 1, y: 1, color: 1 }, &[0, 0, 0, 0, 1, 0]);
    }

    #[test]
    fn points_and_fills_outside_the_image_are_rejected_without_changes() {
        for (x, y) in [(2, 0), (0, 1), (u32::MAX, u32::MAX)] {
            assert_outside_image(Command::Point { x, y, color: 1 });
            assert_outside_image(Command::Fill { x, y, color: 1 });
        }
    }

    #[test]
    fn a_line_includes_both_endpoints_and_breaks_ties_the_same_way_in_reverse() {
        for (from, to) in [((0, 0), (4, 2)), ((4, 2), (0, 0))] {
            assert_drawing(5, 3, Command::Line { from, to, color: 1 }, &[1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 1]);
        }
    }

    #[test]
    fn lines_and_rectangles_with_either_endpoint_outside_the_image_are_rejected_without_changes() {
        for (from, to) in [((0, 0), (2, 0)), ((0, 1), (0, 0)), ((1, 0), (u32::MAX, u32::MAX))] {
            assert_outside_image(Command::Line { from, to, color: 1 });
            assert_outside_image(Command::Rectangle { from, to, color: 1 });
        }
    }

    #[test]
    fn a_rectangle_draws_only_its_inclusive_outline_in_any_corner_order() {
        for (from, to) in [((1, 0), (3, 2)), ((3, 2), (1, 0)), ((1, 2), (3, 0)), ((3, 0), (1, 2))] {
            assert_drawing(4, 3, Command::Rectangle { from, to, color: 1 }, &[0, 1, 1, 1, 0, 1, 0, 1, 0, 1, 1, 1]);
        }
    }

    #[test]
    fn a_fill_changes_only_the_four_connected_region_of_the_starting_index() {
        let mut editor = blank_editor(4, 3);
        for (x, y) in [(1, 0), (2, 1), (1, 2)] {
            editor.apply(&[Command::Point { x, y, color: 1 }]).expect("a boundary pixel");
        }
        let change = editor.apply(&[Command::Fill { x: 1, y: 1, color: 1 }]).expect("a fill inside the image");
        assert_eq!(editor.project().pixels(), [1, 1, 0, 0, 1, 1, 1, 0, 1, 1, 0, 0], "the fill cannot cross a diagonal gap");
        assert_eq!(change.revision, 4, "the fill advances the revision once");
    }

    #[test]
    fn drawing_the_same_color_again_keeps_the_revision_and_history() {
        for command in [
            Command::Point { x: 1, y: 1, color: 1 },
            Command::Line { from: (0, 2), to: (1, 0), color: 1 },
            Command::Rectangle { from: (1, 2), to: (0, 0), color: 1 },
            Command::Fill { x: 0, y: 0, color: 1 },
        ] {
            let mut editor = blank_editor(2, 3);
            let change = editor.apply(&[command]).expect("a valid drawing command");
            let before = editor.project().clone();
            let history = editor.history.clone();
            let repeated = editor.apply(&[command]).expect("a same-color overwrite succeeds");
            assert_eq!(editor.project(), &before, "{command:?} leaves the image unchanged");
            assert_eq!(repeated.revision, change.revision, "{command:?} keeps the revision");
            assert_eq!(editor.history, history, "{command:?} keeps the history");
        }
    }

    #[test]
    fn a_steep_descending_line_reaches_both_image_edges_in_either_direction() {
        for (from, to) in [((0, 4), (2, 0)), ((2, 0), (0, 4))] {
            assert_drawing(3, 5, Command::Line { from, to, color: 1 }, &[0, 0, 1, 0, 0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 0]);
        }
    }

    #[test]
    fn a_fill_reaches_every_pixel_of_the_largest_empty_image() {
        let mut editor = blank_editor(1024, 1024);
        editor.apply(&[Command::Fill { x: 0, y: 0, color: 1 }]).expect("a full-size fill");
        assert!(editor.project().pixels().iter().all(|&index| index == 1), "every pixel is connected to the starting corner");
        assert_eq!(editor.history.undo().expect("the fill is recorded").len(), editor.project().pixels().len(), "each pixel changes once");
    }

    #[test]
    fn a_fill_stops_at_a_different_index_even_when_the_rgba_values_match() {
        let project = Project::new("Star", 3, 1, &[[0; 4], [0; 4], [255; 4]]).expect("two transparent entries");
        let mut editor = Editor::new(project);
        editor.apply(&[Command::Point { x: 1, y: 0, color: 1 }]).expect("a transparent boundary");
        editor.apply(&[Command::Fill { x: 0, y: 0, color: 2 }]).expect("a fill beside the boundary");
        assert_eq!(editor.project().pixels(), [2, 1, 0], "index 1 separates the two regions of index 0");
    }

    #[test]
    fn drawing_with_an_index_outside_the_palette_leaves_the_project_unchanged() {
        let mut editor = blank_editor(2, 1);
        let change = editor.apply(&[Command::Point { x: 1, y: 0, color: 1 }]).expect("a valid edit");
        assert_eq!(change.revision, 1, "the first edit advanced the revision");
        assert_eq!(editor.project().pixels(), [0, 1], "the prior edit is visible");
        let before = editor.project().clone();
        let history = editor.history.clone();
        assert_eq!(history.clone().undo().expect("the prior edit is in history").len(), 1, "one recorded pixel");

        let result = editor.apply(&[Command::Point { x: 1, y: 0, color: 2 }]);

        assert_eq!(result, Err(EditorError::IndexOutsidePalette), "index 2 has no entry");
        assert_eq!(editor.project(), &before, "the entire project is unchanged");
        assert_eq!(editor.revision(), change.revision, "a rejected edit does not advance the revision");
        assert_eq!(editor.history, history, "the prior history is intact");
    }
}
