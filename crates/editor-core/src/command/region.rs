use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, de::IntoDeserializer};

use super::{Batch, Edit, Editor, ImageCel, Point, Surface, preview::Floating};
use crate::{CelPosition, EditorError, Project, model::pixel_count};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region<'a, V = u8> {
    Fill(Rect, V),
    Move(Rect, (i32, i32), &'a Block<V>),
    Paste((i32, i32), &'a Block<V>),
}

impl<'a, V: Copy + Default> Region<'a, V> {
    pub(crate) fn placing(block: &'a Block<V>, at: (i32, i32), cleared: Option<Rect>) -> Self {
        cleared.map_or(Self::Paste(at, block), |source| Self::Move(source, at, block))
    }

    pub(super) fn checked_visits(self, whole: Rect, check: impl Fn(V) -> Result<(), EditorError>) -> Result<usize, EditorError> {
        let mut visits = 0;
        if let Some((rect, value)) = self.fill() {
            visits = rect.area(whole)?;
            check(value)?;
        }
        if let Some((_, block)) = self.placement() {
            block.values.iter().try_for_each(|&value| check(value))?;
            let source_and_destination = 2 * block.values.len();
            visits = source_and_destination;
        }
        Ok(visits)
    }

    pub(super) fn floating(self) -> Option<Floating<V>> {
        let source = if let Self::Move(source, ..) = self { Some(source) } else { None };
        self.placement().map(|(at, block)| Floating { source, at, block: Arc::new(block.clone()) })
    }

    fn fill(self) -> Option<(Rect, V)> {
        match self {
            Self::Fill(rect, value) => Some((rect, value)),
            Self::Move(rect, ..) => Some((rect, V::default())),
            Self::Paste(..) => None,
        }
    }

    fn placement(self) -> Option<((i32, i32), &'a Block<V>)> {
        match self {
            Self::Fill(..) => None,
            Self::Paste(at, block) | Self::Move(_, at, block) => Some((at, block)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub(crate) const fn whole(width: u32, height: u32) -> Self {
        Self { x: 0, y: 0, width, height }
    }

    pub(crate) fn contains(self, (x, y): (u32, u32)) -> bool {
        x < self.x + self.width && y < self.y + self.height && x >= self.x && y >= self.y
    }

    pub(crate) fn position(self, (x, y): (u32, u32)) -> u32 {
        (y - self.y) * self.width + (x - self.x)
    }

    pub(crate) fn area(self, whole: Self) -> Result<usize, EditorError> {
        let area = pixel_count(self.width, self.height)?;
        if self.is_beyond(whole) {
            return Err(EditorError::OutsideImage);
        }
        Ok(area)
    }

    pub(crate) fn is_beyond(self, whole: Self) -> bool {
        self.width > whole.width.saturating_sub(self.x) || self.height > whole.height.saturating_sub(self.y)
    }

    pub(crate) fn positions(self, whole: Self) -> impl Iterator<Item = u32> {
        let start = whole.position((self.x, self.y));
        (0..self.height).flat_map(move |y| {
            let row = start + y * whole.width;
            row..row + self.width
        })
    }
}

/// Rows of palette indices, or of tile numbers for a map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block<V = u8> {
    width: u32,
    values: Vec<V>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Transform {
    FlipX,
    FlipY,
    RotateRight,
}

/// Takes the name alone. The derived form, which `remote` keeps as an inherent function, would take `{"flip_x": null}` as well.
impl<'de> Deserialize<'de> for Transform {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::deserialize(String::deserialize(deserializer)?.into_deserializer())
    }
}

impl<V: Copy> Block<V> {
    pub fn new(width: u32, values: Vec<V>) -> Result<Self, EditorError> {
        if values.is_empty() || !values.len().is_multiple_of(width as usize) {
            return Err(EditorError::InvalidDimensions);
        }
        Ok(Self { width, values })
    }

    pub(super) fn one(value: V) -> Self {
        Self { width: 1, values: vec![value] }
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.values.len() as u32 / self.width
    }

    pub fn values(&self) -> &[V] {
        &self.values
    }

    pub(super) fn placed(&self, (left, top): Point, whole: Rect) -> impl Iterator<Item = ((u32, u32), V)> {
        self.values.iter().zip(0..).filter_map(move |(&value, i): (_, u32)| {
            let x = u32::try_from(left + i64::from(i % self.width)).ok()?;
            let y = u32::try_from(top + i64::from(i / self.width)).ok()?;
            whole.contains((x, y)).then_some(((x, y), value))
        })
    }
}

impl Block {
    pub fn transform(&mut self, op: Transform) {
        let (width, height) = (self.width as usize, self.height() as usize);
        let mut values = vec![0; self.values.len()];
        for (i, &color) in self.values.iter().enumerate() {
            let (x, y) = (i % width, i / width);
            let to = match op {
                Transform::RotateRight => x * height + (height - 1 - y),
                Transform::FlipX => y * width + (width - 1 - x),
                Transform::FlipY => (height - 1 - y) * width + x,
            };
            values[to] = color;
        }
        self.values = values;
        if op == Transform::RotateRight {
            self.width = height as u32;
        }
    }
}

impl Project {
    pub fn copy(&self, image_index: usize, cel: CelPosition, rect: Rect) -> Result<Block, EditorError> {
        ImageCel { image_index, cel }.copy(self, rect)
    }
}

impl Editor {
    pub fn cut(&mut self, image_index: usize, index: CelPosition, rect: Rect) -> Result<Block, EditorError> {
        let block = self.project.copy(image_index, index, rect)?;
        self.apply(image_index, Edit::Region(index, Region::Fill(rect, 0)))?;
        Ok(block)
    }
}

impl<V: Copy + Default + Eq> Batch<'_, V> {
    pub(super) fn region(&mut self, region: Region<'_, V>) {
        if let Some((rect, value)) = region.fill() {
            for position in rect.positions(self.whole) {
                self.paint(position, value);
            }
        }
        if let Some(((left, top), block)) = region.placement() {
            for (at, value) in block.placed((left.into(), top.into()), self.whole).filter(|&(_, value)| value != V::default()) {
                self.paint(self.whole.position(at), value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Direction, Project, Tool,
        command::{
            Command, LayerEdit,
            tests::{assert_rejected, blank_editor},
        },
    };

    fn pattern() -> (Editor, Rect, Block) {
        let mut e = Editor::new(Project::with_image("Pattern", 3, 3, &[[0; 4], [1; 4], [2; 4], [3; 4], [4; 4], [5; 4], [6; 4]]));
        let rect = Rect { x: 0, y: 0, width: 3, height: 2 };
        e.apply(
            0,
            Edit::Draw(
                CelPosition::FIRST,
                &[
                    Command::point((0, 0), 1),
                    Command::point((1, 0), 2),
                    Command::point((2, 0), 3),
                    Command::point((0, 1), 4),
                    Command::point((2, 1), 5),
                    Command::line((0, 2), (2, 2), 6),
                ],
            ),
        )
        .expect("pattern");
        let block = e.project().copy(0, CelPosition::FIRST, rect).expect("copy");
        (e, rect, block)
    }

    #[test]
    fn req_004_leaves_destination_pixels_intact_under_pasted_index_zero() {
        let mut e = Editor::new(Project::with_image("Paste", 4, 1, &[[0; 4], [255; 4], [1, 2, 3, 0]]));
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((1, 0), 2), Command::line((2, 0), (3, 0), 1)])).expect("source and destination");
        let block = e.project().copy(0, CelPosition::FIRST, Rect { x: 0, y: 0, width: 2, height: 1 }).expect("two pixels");
        let change = e.apply(0, Edit::Region(CelPosition::FIRST, Region::Paste((2, 0), &block))).expect("paste");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [0, 2, 1, 2], "only zero skips a write");
        assert_eq!(change.revision, 2, "one paste");
        e.step(Direction::Undo).expect("undo paste");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [0, 2, 1, 1], "previous pixels");
    }

    #[test]
    fn req_004_rejects_even_clipped_indices_removed_by_undo() {
        let mut e = blank_editor(2, 1);
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("base");
        e.apply(0, Edit::AppendColor([3; 4])).expect("third color");
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((1, 0), 2)])).expect("new index");
        let block = e.project().copy(0, CelPosition::FIRST, Rect { x: 0, y: 0, width: 2, height: 1 }).expect("copy");
        e.step(Direction::Undo).expect("undo draw");
        e.step(Direction::Undo).expect("undo append");
        assert_rejected(&mut e, Edit::Region(CelPosition::FIRST, Region::Paste((1, 0), &block)), EditorError::IndexOutsidePalette);
    }

    #[test]
    fn req_004_moves_overlapping_pixels_from_the_original_rectangle_in_one_step() {
        let mut e = blank_editor(4, 1);
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1), Command::line((2, 0), (3, 0), 1)])).expect("pattern");
        let rect = Rect { x: 0, y: 0, width: 3, height: 1 };
        let block = e.project().copy(0, CelPosition::FIRST, rect).expect("original");
        let change = e.apply(0, Edit::Region(CelPosition::FIRST, Region::Move(rect, (0, 0), &block))).expect("stay");
        assert_eq!(change.revision, 1, "same location");
        e.apply(0, Edit::Region(CelPosition::FIRST, Region::Move(rect, (1, 0), &block))).expect("overlap");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [0, 1, 0, 1], "read before clearing");
        e.step(Direction::Undo).expect("undo both parts");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [1, 0, 1, 1], "restored");
    }

    #[test]
    fn req_004_cut_returns_the_original_pixels_only_after_a_successful_clear() {
        let mut e = blank_editor(2, 1);
        let rect = Rect { x: 1, y: 0, width: 1, height: 1 };
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((0, 0), 1)])).expect("fill");
        let block = e.cut(0, CelPosition::FIRST, rect).expect("cut");
        assert_eq!(block.values, [1], "copied before clear");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [1, 0], "only selection cleared");
        e.step(Direction::Undo).expect("undo cut");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [1, 1], "cut restored");
        for (op, error) in [(LayerEdit::Locked(true), EditorError::LayerLocked), (LayerEdit::Visible(false), EditorError::LayerHidden)] {
            e.apply(0, Edit::Layer(0, op)).expect("protect");
            e.apply(0, Edit::Layer(0, LayerEdit::Rename("temp"))).expect("create redo");
            e.step(Direction::Undo).expect("undo rename");
            assert_eq!(e.project().copy(0, CelPosition::FIRST, rect), Ok(block.clone()), "copy allowed");
            assert_rejected(&mut e, Edit::Region(CelPosition::FIRST, Region::Fill(rect, 0)), error);
            assert_rejected(&mut e, Edit::Region(CelPosition::FIRST, Region::Paste((0, 0), &block)), error);
            assert_rejected(&mut e, Edit::Region(CelPosition::FIRST, Region::Move(rect, (0, 0), &block)), error);
            let before = (e.project.clone(), e.history.clone(), e.revision);
            assert_eq!(e.cut(0, CelPosition::FIRST, rect), Err(error), "no replacement clipboard");
            assert_eq!((&e.project, &e.history, e.revision), (&before.0, &before.1, before.2), "no changes");
            e.step(Direction::Undo).expect("unprotect");
        }
    }

    #[test]
    fn req_004_flips_a_non_square_selection_along_either_axis() {
        for (op, expected) in [(Transform::FlipX, [3, 2, 1, 5, 0, 4, 6, 6, 6]), (Transform::FlipY, [4, 0, 5, 1, 2, 3, 6, 6, 6])] {
            let (mut e, rect, mut block) = pattern();
            block.transform(op);
            e.apply(0, Edit::Region(CelPosition::FIRST, Region::Move(rect, (0, 0), &block))).expect("flip");
            assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("image"), expected, "{op:?}");
        }
    }

    #[test]
    fn req_004_rotates_a_three_by_two_block_clockwise_without_losing_pixels() {
        let (mut e, rect, mut block) = pattern();
        let original = block.clone();
        block.transform(Transform::RotateRight);
        assert_eq!((block.width, block.height()), (2, 3), "rotated size");
        e.apply(0, Edit::Region(CelPosition::FIRST, Region::Move(rect, (0, 0), &block))).expect("rotate");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("image"), [4, 1, 0, 0, 2, 0, 5, 3, 6], "top left fixed");
        for _ in 0..3 {
            block.transform(Transform::RotateRight);
        }
        assert_eq!(block, original, "four turns");
    }

    #[test]
    fn req_004_previews_only_the_latest_move_and_commits_it_as_one_change() {
        let (mut e, rect, mut block) = pattern();
        let before = e.project.clone();
        let history = e.history.clone();
        e.preview(0, CelPosition::FIRST, Region::Move(rect, (-2, 0), &block)).expect("partially clipped");
        let first = e.rgba(0, 0, e.project().images()[0].rect()).expect("preview pixels");
        assert_eq!(first, [[3; 4], [0; 4], [0; 4], [5; 4], [0; 4], [0; 4], [6; 4], [6; 4], [6; 4]].concat(), "negative destination");
        block.transform(Transform::RotateRight);
        e.preview(0, CelPosition::FIRST, Region::Move(rect, (0, 0), &block)).expect("rotate full copy");
        let second = e.rgba(0, 0, e.project().images()[0].rect()).expect("preview pixels");
        assert_eq!(second, [[4; 4], [1; 4], [0; 4], [0; 4], [2; 4], [0; 4], [5; 4], [3; 4], [6; 4]].concat(), "recomputed from the full block");
        assert_eq!(e.project(), &before, "only committed pixels");
        assert_eq!(e.history, history, "no preview history");
        assert_eq!(e.revision(), 1, "preview does not advance revision");
        assert_eq!(e.commit().expect("commit").revision, 2, "one change");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("image"), [4, 1, 0, 0, 2, 0, 5, 3, 6], "matches preview");
        e.step(Direction::Undo).expect("undo");
        assert_eq!(e.project(), &before, "undo all at once");
        e.step(Direction::Redo).expect("redo");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("image"), [4, 1, 0, 0, 2, 0, 5, 3, 6], "redo final pixels");
    }

    #[test]
    fn req_004_cancel_and_undo_discard_floating_pixels_without_touching_either_history_direction() {
        let (mut e, rect, block) = pattern();
        e.apply(0, Edit::Region(CelPosition::FIRST, Region::Fill(rect, 0))).expect("clear");
        e.step(Direction::Undo).expect("create redo");
        let before = e.project.clone();
        let history = e.history.clone();
        for undo in [false, true] {
            e.preview(0, CelPosition::FIRST, Region::Move(rect, (1, 1), &block)).expect("float");
            if undo {
                e.step(Direction::Undo).expect("cancel by undo");
            } else {
                e.cancel();
            }
            assert_eq!(e.commit().expect("commit").revision, 3, "nothing left to commit");
            assert_eq!(e.project(), &before, "unchanged project");
            assert_eq!(e.history, history, "both directions unchanged");
        }
    }

    #[test]
    fn req_004_an_intervening_edit_or_failed_preview_cannot_invalidate_a_floating_move() {
        let (mut e, rect, block) = pattern();
        e.apply(0, Edit::Region(CelPosition::FIRST, Region::Fill(rect, 0))).expect("clear");
        e.step(Direction::Undo).expect("create redo");
        let before = e.project.clone();
        let history = e.history.clone();
        e.preview(0, CelPosition::FIRST, Region::Move(rect, (1, 1), &block)).expect("float");
        assert_rejected(&mut e, Edit::Layer(0, LayerEdit::Locked(true)), EditorError::PreviewActive);
        assert_eq!(e.step(Direction::Redo), Err(EditorError::PreviewActive), "cannot advance history");
        assert_eq!(e.preview(0, CelPosition { frame: 0, layer: 1 }, Region::Fill(rect, 0)), Err(EditorError::InvalidReference), "bad replacement");
        assert_eq!(e.project(), &before, "unchanged project");
        assert_eq!(e.history, history, "both directions unchanged");
        assert_eq!(e.revision(), 3, "same revision");
        assert_eq!(e.commit().expect("commit").revision, 4, "original preview still commits");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("image"), [0, 0, 0, 0, 1, 2, 6, 4, 6], "original move survives");
    }

    #[test]
    fn req_004_floating_pixels_move_and_turn_from_the_full_copy_and_stay_as_they_were_when_refused() {
        let (mut e, rect, block) = pattern();
        assert_eq!(e.move_to((1, 1)), Err(EditorError::InvalidReference), "nothing floats");
        e.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("stroke");
        assert_eq!(e.floating(), None, "a stroke does not float");
        assert_eq!(e.transform(Transform::FlipX), Err(EditorError::InvalidReference), "nor turn");
        e.cancel();
        e.preview(0, CelPosition::FIRST, Region::Move(rect, (0, 0), &block)).expect("float");
        e.move_to((-2, 5)).expect("beyond the image");
        e.transform(Transform::RotateRight).expect("turn what is out of sight");
        assert_eq!(e.floating().map(|(at, block)| (at, block.width(), block.height())), Some(((-2, 5), 2, 3)), "top left stays");
        e.move_to((0, 0)).expect("back");
        let missing = CelPosition { frame: 0, layer: 1 };
        assert_eq!(e.preview(0, missing, Region::Paste((1, 1), &block)), Err(EditorError::InvalidReference), "no such layer");
        assert_eq!(e.floating().map(|(at, block)| (at, block.width())), Some(((0, 0), 2)), "still the one before");
        assert_eq!(e.commit().expect("commit").revision, 2, "one change");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("image"), [4, 1, 0, 0, 2, 0, 5, 3, 6], "source cleared, block turned");
        assert_eq!(e.floating(), None, "placed");
    }

    #[test]
    fn req_004_a_move_of_floating_pixels_does_not_copy_them() {
        let (mut e, rect, block) = pattern();
        e.preview(0, CelPosition::FIRST, Region::Move(rect, (0, 0), &block)).expect("float");
        let held = |e: &Editor| e.floating().expect("still floats").1.values().as_ptr();
        let before = e.clone();
        e.move_to((1, 1)).expect("move");
        assert_eq!(held(&e), held(&before), "both hold the same pixels");
    }

    #[test]
    fn req_004_a_refused_move_or_turn_keeps_what_floats_and_what_is_shown() {
        let (mut e, rect, block) = pattern();
        let mut locked = e.clone();
        locked.apply(0, Edit::Layer(0, LayerEdit::Locked(true))).expect("lock");
        e.preview(0, CelPosition::FIRST, Region::Move(rect, (1, 1), &block)).expect("float");
        let shown = e.rgba(0, 0, e.project().images()[0].rect());
        let unlocked = std::mem::replace(&mut e.project, locked.project);
        assert_eq!(e.move_to((0, 1)), Err(EditorError::LayerLocked), "move");
        assert_eq!(e.transform(Transform::RotateRight), Err(EditorError::LayerLocked), "turn");
        assert_eq!(e.floating(), Some(((1, 1), &block)), "the same pixels at the same place");
        assert_eq!(e.rgba(0, 0, e.project().images()[0].rect()), shown, "the same picture");
        e.project = unlocked;
        e.move_to((0, 1)).expect("goes on");
        e.commit().expect("commit");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("image"), [0, 0, 0, 1, 2, 3, 4, 6, 5], "placed once");
    }

    #[test]
    fn req_004_only_a_move_clears_the_source_when_every_pixel_lands_outside() {
        let mut e = blank_editor(1, 1);
        let rect = Rect { x: 0, y: 0, width: 1, height: 1 };
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("point");
        let block = e.project().copy(0, CelPosition::FIRST, rect).expect("one pixel");
        e.apply(0, Edit::Region(CelPosition::FIRST, Region::Fill(rect, 0))).expect("clear");
        e.step(Direction::Undo).expect("redo available");
        let history = e.history.clone();
        for at in [(0, 0), (-1, 0), (0, 1), (i32::MIN, i32::MAX)] {
            e.preview(0, CelPosition::FIRST, Region::Paste(at, &block)).expect("float paste");
            assert_eq!(e.commit().expect("commit").revision, 3, "no change at {at:?}");
            assert_eq!(e.history, history, "keep redo at {at:?}");
        }
        e.preview(0, CelPosition::FIRST, Region::Move(rect, (i32::MAX, i32::MIN), &block)).expect("move");
        assert_eq!(e.rgba(0, 0, e.project().images()[0].rect()), Ok(vec![0; 4]), "clear only");
        assert_eq!(e.commit().expect("commit").revision, 4, "one removal");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [0], "cleared");
        e.step(Direction::Undo).expect("undo removal");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [1], "restored");
    }

    #[test]
    fn req_004_rejects_empty_oversized_and_out_of_bounds_sources_before_writing() {
        let (mut e, rect, block) = pattern();
        e.apply(0, Edit::Region(CelPosition::FIRST, Region::Fill(rect, 0))).expect("clear");
        e.step(Direction::Undo).expect("create redo");
        for (bad, error) in [
            (Rect { width: 0, ..rect }, EditorError::InvalidDimensions),
            (Rect { height: 0, ..rect }, EditorError::InvalidDimensions),
            (Rect { width: 1025, ..rect }, EditorError::ResourceLimit),
            (Rect { x: u32::MAX, ..rect }, EditorError::OutsideImage),
            (Rect { y: u32::MAX, ..rect }, EditorError::OutsideImage),
            (Rect { x: 1, ..rect }, EditorError::OutsideImage),
        ] {
            assert_eq!(e.project().copy(0, CelPosition::FIRST, bad), Err(error), "copy {bad:?}");
            assert_rejected(&mut e, Edit::Region(CelPosition::FIRST, Region::Move(bad, (0, 0), &block)), error);
        }
    }
    #[test]
    fn req_004_transformed_blocks_skip_only_zero_beyond_the_source() {
        let mut e = Editor::new(Project::with_image("Transparent", 3, 3, &[[0; 4], [255; 4], [1, 2, 3, 0]]));
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((2, 0), 2), Command::line((0, 2), (2, 2), 1)])).expect("pattern");
        let rect = Rect { x: 0, y: 0, width: 3, height: 2 };
        for (op, at, expected) in [(Transform::RotateRight, (0, 0), [1, 2, 1]), (Transform::FlipX, (0, 2), [2, 1, 1]), (Transform::FlipY, (0, 1), [1, 1, 2])] {
            let mut block = e.project().copy(0, CelPosition::FIRST, rect).expect("copy");
            block.transform(op);
            e.apply(0, Edit::Region(CelPosition::FIRST, Region::Move(rect, at, &block))).expect("transform");
            assert_eq!(&e.project().images()[0].pixels(CelPosition::FIRST).expect("image")[6..], expected, "{op:?} keeps zero only");
            e.step(Direction::Undo).expect("restore");
        }
    }

    #[test]
    fn req_004_extreme_origins_do_not_wrap_a_multi_pixel_block_into_the_image() {
        let (mut e, _, block) = pattern();
        let before = e.project.clone();
        for at in [(i32::MAX, i32::MAX), (i32::MIN, i32::MIN)] {
            let change = e.apply(0, Edit::Region(CelPosition::FIRST, Region::Paste(at, &block))).expect("fully clipped");
            assert_eq!(change.revision, 1, "outside at {at:?}");
            assert_eq!(e.project(), &before, "unchanged pixels");
        }
    }

    #[test]
    fn req_004_previews_one_layer_through_the_visible_stack() {
        let mut e = Editor::new(Project::with_image("Stack", 2, 1, &[[0; 4], [10, 20, 30, 255], [110, 120, 130, 128]]));
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((0, 0), 1)])).expect("opaque bottom");
        e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("top");
        e.apply(0, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[Command::point((0, 0), 2)])).expect("translucent top");
        let rect = Rect { x: 0, y: 0, width: 1, height: 1 };
        let block = e.project().copy(0, CelPosition { frame: 0, layer: 1 }, rect).expect("top pixel");
        e.preview(0, CelPosition { frame: 0, layer: 1 }, Region::Move(rect, (1, 0), &block)).expect("move on top");
        let image = e.rgba(0, 0, e.project().images()[0].rect()).expect("preview pixels");
        assert_eq!(image, [10, 20, 30, 255, 60, 70, 80, 255], "visible composite");
        e.commit().expect("commit");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("bottom"), [1, 1], "untouched");
        assert_eq!(e.project().images()[0].pixels(CelPosition { frame: 0, layer: 1 }).expect("top"), [0, 2], "moved");
    }
}
