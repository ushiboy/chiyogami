mod image;
mod preview;
mod region;
mod surface;
mod tilemap;

use std::sync::Arc;

use crate::{
    Added, CelPosition, EditorError, FrameId, Layer, LayerId, Project,
    history::{Change, Changes, Direction, History, Record, changed_area, replay_values},
    model::{Cel, ColorChange, Frame, FrameChange, FrameRange, LIMITS, LayerChange, LayerStack, RangeChange, StructureChange, palette_entry},
};
use preview::Floating;
pub(crate) use preview::{Overlay, Preview};
pub use region::{Block, Rect, Region, Transform};
pub(crate) use surface::{ImageCel, MapLayer, Surface};
pub use surface::{Target, TargetId};
pub use tilemap::MapEdit;

const VALUES_PER_WORD: usize = u64::BITS as usize;

/// Layer positions start at zero at the bottom of the image, and frame positions at zero for the first one played.
#[derive(Clone, Copy)]
pub enum Edit<'a> {
    SetColor(u8, [u8; 4]),
    AppendColor([u8; 4]),
    /// Refused with `InvalidReference` while a pixel of any frame or layer has the color. The numbers after it move up.
    DeleteColor(u8),
    Region(CelPosition, Region<'a>),
    Draw(CelPosition, &'a [Command]),
    Layer(usize, LayerEdit<'a>),
    Frame(usize, FrameEdit),
    Range(usize, RangeEdit<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawing<'a, V> {
    Draw(&'a [Command<V>]),
    Region(Region<'a, V>),
}

impl<V: Copy + Default> Drawing<'_, V> {
    fn checked_visits(self, whole: Rect, check: impl Fn(V) -> Result<(), EditorError>) -> Result<usize, EditorError> {
        match self {
            Self::Draw(commands) => {
                if commands.len() > LIMITS.batch_commands {
                    return Err(EditorError::ResourceLimit);
                }
                let mut remaining = LIMITS.batch_pixel_visits;
                for &command in commands {
                    let visits = command.checked_visits(whole, &check)?;
                    remaining = remaining_visits(remaining, visits)?;
                }
                Ok(LIMITS.batch_pixel_visits - remaining)
            }
            Self::Region(region) => region.checked_visits(whole, check),
        }
    }
}

/// `Reorder` takes the final zero-based position, counted from the bottom. `AddAbove` gives the new layer a random ID and the next free "Layer N" for each that is `None`.
#[derive(Clone, Copy)]
pub enum LayerEdit<'a> {
    Visible(bool),
    Locked(bool),
    Rename(&'a str),
    AddAbove { id: Option<LayerId>, name: Option<&'a str> },
    Delete,
    Reorder(usize),
}

/// `AddAfter` gives the new frame a random ID if `id` is `None`, and the usual time, or that of the copied frame, if `duration_ms` is.
/// `Reorder` takes the final position, and `Duration` gives the same time to the frames from the given one to the position `through`, both included.
#[derive(Clone, Copy)]
pub enum FrameEdit {
    AddAfter { id: Option<FrameId>, duration_ms: Option<u32>, content: NewFrame },
    Delete,
    Reorder(usize),
    Duration { through: usize, duration_ms: u32 },
}

/// The copies are of the frame the new one follows. `FlippedCopy` mirrors every layer left to right about the middle of the image, hidden and locked ones too.
#[derive(Clone, Copy)]
pub enum NewFrame {
    Empty,
    Copy,
    FlippedCopy,
}

/// `Set` at the position after the last range adds one. Both ends are included.
#[derive(Clone, Copy)]
pub enum RangeEdit<'a> {
    Set { name: &'a str, from: FrameId, to: FrameId },
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Line,
    Rectangle,
    Eraser,
    Fill,
}

impl Tool {
    fn rectangle(self, from: Point, to: Point) -> bool {
        self == Self::Rectangle && from.0 != to.0 && from.1 != to.1
    }

    fn visits(self, from: Point, to: Point) -> u64 {
        let dx = from.0.abs_diff(to.0);
        let dy = from.1.abs_diff(to.1);
        if self.rectangle(from, to) { 2 * (dx + dy) } else { dx.max(dy) + 1 }
    }

    fn visit(self, from: Point, to: Point, mut visit: impl FnMut(Point)) {
        if !self.rectangle(from, to) {
            return line(from, to, visit);
        }
        for y in [from.1, to.1] {
            line((from.0, y), (to.0, y), &mut visit);
        }
        for y in from.1.min(to.1) + 1..from.1.max(to.1) {
            for x in [from.0, to.0] {
                visit((x, y));
            }
        }
    }
}
type Point = (i64, i64);

#[derive(Clone)]
pub struct Editor {
    project: Project,
    session: u32,
    revision: u64,
    history: History,
    pub(crate) preview: Option<Preview>,
    dirty: Option<(TargetId, Rect)>,
    least_json_room: usize,
}

impl Editor {
    /// For callers that never compare revision tokens: every editor made here shares session 0.
    pub fn new(project: Project) -> Self {
        Self::with_session(project, 0)
    }

    /// `session` must be a fresh random number for each project created or opened, so that tokens of different sessions differ.
    pub fn with_session(project: Project, session: u32) -> Self {
        Self { dirty: None, preview: None, project, session, revision: 0, history: History::new(LIMITS.history_bytes), least_json_room: 0 }
    }

    pub const fn project(&self) -> &Project {
        &self.project
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn revision_token(&self) -> String {
        format!("{:08x}-{}", self.session, self.revision)
    }

    pub fn expect_revision(&self, token: &str) -> Result<(), EditorError> {
        if token != self.revision_token() {
            return Err(EditorError::RevisionConflict);
        }
        Ok(())
    }

    pub fn change_set(&self) -> ChangeSet {
        ChangeSet { revision: self.revision, can_undo: self.history.can_undo(), can_redo: self.history.can_redo(), added: None, color_change: None }
    }

    /// `image_index`, here and in the other functions of the editor, must be the position of an image in the project.
    pub fn apply(&mut self, image_index: usize, edit: Edit<'_>) -> Result<ChangeSet, EditorError> {
        self.apply_with_visits(image_index, edit).map(|(change, _)| change)
    }

    pub fn edit_layer(&mut self, target: Target, index: usize, edit: LayerEdit<'_>) -> Result<ChangeSet, EditorError> {
        match target {
            Target::Image(image_index) => self.apply(image_index, Edit::Layer(index, edit)),
            Target::Map(map_index) => self.apply_to_map(map_index, MapEdit::Layer(index, edit)),
        }
    }

    pub(crate) fn apply_with_visits(&mut self, image_index: usize, edit: Edit<'_>) -> Result<(ChangeSet, usize), EditorError> {
        self.require_idle()?;
        let change = match edit {
            Edit::Draw(cel, commands) => return self.draw(ImageCel { image_index, cel }, Drawing::Draw(commands)),
            Edit::Region(cel, region) => return self.draw(ImageCel { image_index, cel }, Drawing::Region(region)),
            Edit::Frame(index, op) => return self.edit_frame(image_index, index, op),
            Edit::Layer(index, op) => {
                let Some((index, change, bytes)) = self.layer_change(&self.project.images[image_index], index, op)? else {
                    return Ok((self.change_set(), 0));
                };
                self.commit_structure(image_index, StructureChange::Layer { index, change }, bytes)
            }
            Edit::Range(index, op) => self.edit_range(image_index, index, op),
            Edit::AppendColor(color) => {
                let count = self.project.images[image_index].colors().len();
                if count == LIMITS.palette_entries {
                    return Err(EditorError::ResourceLimit);
                }
                self.commit_structure(image_index, StructureChange::ColorPresence(count as u8, Some(color)), size_of_val(&color))
            }
            Edit::SetColor(0, _) | Edit::DeleteColor(0) => return Err(EditorError::InvalidPalette),
            Edit::DeleteColor(index) => {
                let image = &self.project.images[image_index];
                let color = palette_entry(image.colors(), index)?;
                if image.cels_using(index).next().is_some() {
                    return Err(EditorError::InvalidReference);
                }
                let visits = image.frames.len() * image.layers().len() * image.pixel_count();
                return Ok((self.commit_structure(image_index, StructureChange::ColorPresence(index, None), size_of_val(&color))?, visits));
            }
            Edit::SetColor(index, color) => {
                if palette_entry(self.project.images[image_index].colors(), index)? == color {
                    Ok(self.change_set())
                } else {
                    self.commit_structure(image_index, StructureChange::Color(index, color), size_of_val(&color))
                }
            }
        }?;
        Ok((change, 0))
    }

    /// The area to repaint on the image or the map changed last, in pixels or in cells. Areas of those changed before it are forgotten.
    pub fn take_dirty(&mut self) -> Option<(TargetId, Rect)> {
        self.dirty.take()
    }

    pub fn begin(&mut self, image_index: usize, cel: CelPosition, tool: Tool, at: (u32, u32), color: u8) -> Result<(), EditorError> {
        self.begin_on(ImageCel { image_index, cel }, tool, at, Block::one(color))
    }

    /// What a move or a paste places floats until [`Editor::commit`], [`Editor::cancel`] or an undo.
    pub fn preview(&mut self, image_index: usize, cel: CelPosition, region: Region<'_>) -> Result<(), EditorError> {
        self.stage(ImageCel { image_index, cel }, Drawing::Region(region), region.floating())
    }

    /// The top left corner, and the width and the height, of what floats, including what is outside the image or the map.
    pub fn floating(&self) -> Option<((i32, i32), (u32, u32))> {
        self.preview.as_ref()?.floating()
    }

    pub fn move_to(&mut self, at: (i32, i32)) -> Result<(), EditorError> {
        match &self.preview {
            Some(Preview::Pixels(overlay)) => {
                let (surface, floating) = overlay.floated()?;
                self.float_again(surface, Floating { at, ..floating })
            }
            Some(Preview::Cells(overlay)) => {
                let (surface, floating) = overlay.floated()?;
                self.float_again(surface, Floating { at, ..floating })
            }
            None => Err(EditorError::InvalidReference),
        }
    }

    /// Flips or rotates the pixels that float, keeping their top left corner in place. Fails when tiles float.
    pub fn transform(&mut self, op: Transform) -> Result<(), EditorError> {
        let Some(Preview::Pixels(overlay)) = &self.preview else { return Err(EditorError::InvalidReference) };
        let (surface, mut floating) = overlay.floated()?;
        Arc::make_mut(&mut floating.block).transform(op);
        self.float_again(surface, floating)
    }

    pub fn drag(&mut self, offset: (i32, i32)) -> Result<(), EditorError> {
        let preview = self.preview.as_mut().ok_or(EditorError::InvalidReference)?;
        let dirty = preview.drag(&self.project, offset)?;
        let target = preview.target();
        self.invalidate(target, dirty);
        Ok(())
    }

    /// Fails with `ResourceLimit` when the drawn tiles would make the file too large. The preview is gone either way.
    pub fn commit(&mut self) -> Result<ChangeSet, EditorError> {
        match self.preview.take() {
            None => Ok(self.change_set()),
            Some(Preview::Pixels(overlay)) => self.commit_overlay(overlay),
            Some(Preview::Cells(overlay)) => self.commit_overlay(overlay),
        }
    }

    pub fn cancel(&mut self) {
        if let Some(preview) = self.preview.take() {
            self.invalidate(preview.target(), preview.area(&self.project));
        }
    }

    /// Forgets every undo and redo. The project, its revision and a preview in progress stay.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Undoes or redoes one edit, or cancels the preview when undoing during one. Also returns the image or the map that changed and the position of the frame
    /// whose pixels changed: `None` for an edit to the list of frames, their times or the ranges, for one to the layers or the palette, which all frames share,
    /// for one to a map, and for a cancelled preview.
    pub fn step(&mut self, direction: Direction) -> Result<(ChangeSet, TargetId, Option<usize>), EditorError> {
        if direction == Direction::Undo
            && let Some(preview) = &self.preview
        {
            let id = preview.target().id(&self.project);
            self.cancel();
            return Ok((self.change_set(), id, None));
        }
        self.require_idle()?;
        let record = self.history.step(direction)?;
        let color_change = record.color_change();
        record.replay(&mut self.project, direction);
        let (target, dirty, frame) = (record.target(), record.area(&self.project), record.frame());
        self.invalidate(target, dirty);
        Ok((ChangeSet { color_change, ..self.advance_revision() }, target.id(&self.project), frame))
    }

    fn begin_on<S: Surface>(&mut self, surface: S, tool: Tool, at: (u32, u32), block: Block<S::Value>) -> Result<(), EditorError> {
        self.require_idle()?;
        let (tool, block) = match tool {
            Tool::Eraser => (Tool::Pencil, Block::one(S::Value::default())),
            Tool::Fill => return self.stage(surface, Drawing::Draw(&[Command::fill(at, block.values()[0])]), None),
            Tool::Pencil | Tool::Line | Tool::Rectangle => (tool, block),
        };
        self.require_drawable(surface)?;
        block.values().iter().copied().try_for_each(surface.checker(&self.project)?)?;
        if !surface.target().rect(&self.project).contains(at) {
            return Err(EditorError::OutsideImage);
        }
        let (overlay, dirty) = Overlay::begin(&self.project, surface, tool, wide(at), block)?;
        self.invalidate(surface.target(), dirty);
        self.preview = Some(S::PREVIEW(overlay));
        Ok(())
    }

    fn float_again<S: Surface>(&mut self, surface: S, floating: Floating<S::Value>) -> Result<(), EditorError> {
        let block = Arc::clone(&floating.block);
        self.stage(surface, Drawing::Region(Region::placing(&block, floating.at, floating.source)), Some(floating))
    }

    fn stage<S: Surface>(&mut self, surface: S, drawing: Drawing<'_, S::Value>, floating: Option<Floating<S::Value>>) -> Result<(), EditorError> {
        let (changes, _) = self.execute(surface, drawing)?;
        replay_values(surface.values_mut(&mut self.project), &changes, Direction::Undo);
        self.cancel();
        self.invalidate(surface.target(), changed_area(surface.target().rect(&self.project), &changes));
        self.preview = Some(S::PREVIEW(Overlay::staged(surface, &changes, floating)));
        Ok(())
    }

    fn commit_overlay<S: Surface>(&mut self, Overlay { surface, values, .. }: Overlay<S>) -> Result<ChangeSet, EditorError> {
        let below = surface.values_mut(&mut self.project);
        let changes: Changes<_> =
            values.into_iter().map(|(position, after)| Change { position, before: std::mem::replace(&mut below[position as usize], after), after }).collect();
        let area = changed_area(surface.target().rect(&self.project), &changes);
        self.record_values(surface, changes).inspect_err(|_| self.invalidate(surface.target(), area))
    }

    fn invalidate(&mut self, target: Target, area: Option<Rect>) {
        let Some(area) = area else { return };
        let id = target.id(&self.project);
        let before = self.dirty.filter(|&(changed, _)| changed == id);
        self.dirty = Some((id, before.map_or(area, |(_, before)| union(before, area))));
    }

    pub(crate) fn history_target(&self) -> Option<TargetId> {
        self.history.target().map(|target| target.id(&self.project))
    }

    pub(crate) fn require_idle(&self) -> Result<(), EditorError> {
        if self.preview.is_some() {
            return Err(EditorError::PreviewActive);
        }
        Ok(())
    }

    fn require_drawable<S: Surface>(&self, surface: S) -> Result<(), EditorError> {
        let (layer, _) = surface.layer(&self.project).ok_or(EditorError::InvalidReference)?;
        layer.require_unlocked()?;
        if !layer.visible {
            return Err(EditorError::LayerHidden);
        }
        Ok(())
    }

    fn draw<S: Surface>(&mut self, surface: S, drawing: Drawing<'_, S::Value>) -> Result<(ChangeSet, usize), EditorError> {
        let (changes, visits) = self.execute(surface, drawing)?;
        let area = changed_area(surface.target().rect(&self.project), &changes);
        let change = self.record_values(surface, changes)?;
        self.invalidate(surface.target(), area);
        Ok((change, visits))
    }

    fn execute<S: Surface>(&mut self, surface: S, drawing: Drawing<'_, S::Value>) -> Result<(Changes<S::Value>, usize), EditorError> {
        self.require_drawable(surface)?;
        let whole = surface.target().rect(&self.project);
        let visits = drawing.checked_visits(whole, surface.checker(&self.project)?)?;
        let values = surface.values_mut(&mut self.project);
        let touched = vec![0; values.len().div_ceil(VALUES_PER_WORD)];
        let mut batch = Batch { whole, values, touched, changes: Vec::new() };
        match drawing {
            Drawing::Draw(commands) => {
                for &command in commands {
                    batch.draw(command);
                }
            }
            Drawing::Region(region) => batch.region(region),
        }
        let Batch { values, mut changes, .. } = batch;
        changes.retain_mut(|change| {
            change.after = values[change.position as usize];
            change.before != change.after
        });
        Ok((changes.into_boxed_slice(), visits))
    }

    fn record_values<S: Surface>(&mut self, surface: S, changes: Changes<S::Value>) -> Result<ChangeSet, EditorError> {
        if changes.is_empty() {
            return Ok(self.change_set());
        }
        let bytes = |value: fn(&Change<S::Value>) -> S::Value| changes.iter().map(|change| S::json_bytes(value(change))).sum::<usize>();
        let [before, after] = [bytes(|change| change.before), bytes(|change| change.after)];
        let room = match (self.least_json_room + before).checked_sub(after) {
            Some(room) => room,
            None => self.project.json_room().inspect_err(|_| replay_values(surface.values_mut(&mut self.project), &changes, Direction::Undo))?,
        };
        self.history.record(S::RECORD(surface, changes));
        let change = self.advance_revision();
        self.least_json_room = room;
        Ok(change)
    }

    fn layer_change<L: LayerStack>(&self, stack: &L, index: usize, op: LayerEdit<'_>) -> Result<Option<LayerChangeAt<L::Contents>>, EditorError> {
        let layers = stack.layers();
        let layer = layers.get(index).ok_or(EditorError::InvalidReference)?;
        let mut changed = index;
        let (change, payload) = match op {
            LayerEdit::AddAbove { id, name } => {
                if id.is_some_and(|id| self.project.has_layer(id)) {
                    return Err(EditorError::InvalidReference);
                }
                if layers.len() == LIMITS.layers {
                    return Err(EditorError::ResourceLimit);
                }
                let pair = stack.blank_layer(id, name)?;
                changed += 1;
                let bytes = stack.layer_payload(&pair.0);
                (LayerChange::Presence(Some(pair)), bytes)
            }
            LayerEdit::Visible(value) if value == layer.visible => return Ok(None),
            LayerEdit::Locked(value) if value == layer.locked => return Ok(None),
            LayerEdit::Visible(_) => (LayerChange::Visibility, 0),
            LayerEdit::Locked(_) => (LayerChange::Lock, 0),
            LayerEdit::Rename(name) => {
                Layer::validate_name(name)?;
                if name == layer.name {
                    return Ok(None);
                }
                (LayerChange::Rename(name.into()), name.len() + layer.name.len())
            }
            LayerEdit::Reorder(to) => {
                if to >= layers.len() {
                    return Err(EditorError::InvalidReference);
                }
                if to == index {
                    return Ok(None);
                }
                (LayerChange::Move(to), 0)
            }
            LayerEdit::Delete => {
                layer.require_unlocked()?;
                if layers.len() == 1 {
                    return Err(EditorError::LastLayer);
                }
                (LayerChange::Presence(None), stack.layer_payload(layer))
            }
        };
        Ok(Some((changed, Box::new(change), size_of::<(Layer, Cel)>() + payload)))
    }

    fn edit_frame(&mut self, image_index: usize, index: usize, op: FrameEdit) -> Result<(ChangeSet, usize), EditorError> {
        let image = &self.project.images[image_index];
        let frame = image.frames.get(index).ok_or(EditorError::InvalidReference)?;
        let (index, change, payload, visits) = match op {
            FrameEdit::AddAfter { id, duration_ms, content } => {
                if id.is_some_and(|id| self.project.has_frame(id)) {
                    return Err(EditorError::InvalidReference);
                }
                if image.frames.len() == LIMITS.frames {
                    return Err(EditorError::ResourceLimit);
                }
                duration_ms.map(Frame::validate_duration).transpose()?;
                let layers = image.layers();
                let id = id.unwrap_or_else(FrameId::random);
                let mut added = match content {
                    NewFrame::Empty => Frame::blank(id, layers, image.pixel_count()),
                    NewFrame::Copy => frame.clone(),
                    NewFrame::FlippedCopy => frame.flipped_x(image.width() as usize),
                };
                added.id = id;
                added.duration_ms = duration_ms.unwrap_or(added.duration_ms);
                (index + 1, FrameChange::Presence(Some(Box::new(added))), frame.payload(), layers.len() * image.pixel_count())
            }
            FrameEdit::Delete => {
                if image.frames.len() == 1 {
                    return Err(EditorError::LastFrame);
                }
                image.layers().iter().try_for_each(Layer::require_unlocked)?;
                if image.ranges_ending_at(frame.id).next().is_some() {
                    return Err(EditorError::InvalidReference);
                }
                (index, FrameChange::Presence(None), frame.payload(), 0)
            }
            FrameEdit::Reorder(to) => {
                if to >= image.frames.len() || image.ranges_broken_by_move(index, to).next().is_some() {
                    return Err(EditorError::InvalidReference);
                }
                if to == index {
                    return Ok((self.change_set(), 0));
                }
                let ends = image.range_ends_after_move(index, to);
                let payload = size_of_val(ends.as_ref());
                (index, FrameChange::Move { to, ends }, payload, 0)
            }
            FrameEdit::Duration { through, duration_ms } => {
                Frame::validate_duration(duration_ms)?;
                let frames = image.frames.get(index..=through).filter(|frames| !frames.is_empty()).ok_or(EditorError::InvalidReference)?;
                if frames.iter().all(|frame| frame.duration_ms == duration_ms) {
                    return Ok((self.change_set(), 0));
                }
                let durations_ms = vec![duration_ms; frames.len()].into_boxed_slice();
                let payload = size_of_val(durations_ms.as_ref());
                (index, FrameChange::Durations(durations_ms), payload, 0)
            }
        };
        Ok((self.commit_structure(image_index, StructureChange::Frame { index, change }, size_of::<Frame>() + payload)?, visits))
    }

    fn edit_range(&mut self, image_index: usize, index: usize, op: RangeEdit<'_>) -> Result<ChangeSet, EditorError> {
        let image = &self.project.images[image_index];
        if index > image.ranges.len() {
            return Err(EditorError::InvalidReference);
        }
        let before = image.ranges.get(index);
        let name_bytes = before.map_or(0, |range| range.name.len());
        let (change, payload) = match op {
            RangeEdit::Set { name, from, to } => {
                let range = FrameRange { name: name.into(), from, to };
                image.check_range_at(index, &range)?;
                if before == Some(&range) {
                    return Ok(self.change_set());
                }
                let range = Box::new(range);
                (if before.is_some() { RangeChange::Value(range) } else { RangeChange::Presence(Some(range)) }, name.len().max(name_bytes))
            }
            RangeEdit::Delete => {
                before.ok_or(EditorError::InvalidReference)?;
                (RangeChange::Presence(None), name_bytes)
            }
        };
        self.commit_structure(image_index, StructureChange::Range { index, change }, size_of::<FrameRange>() + payload)
    }

    fn commit_structure(&mut self, image_index: usize, change: StructureChange, bytes: usize) -> Result<ChangeSet, EditorError> {
        self.commit_record(Record::Structure { image_index, change, bytes })
    }

    fn commit_record(&mut self, mut record: Record) -> Result<ChangeSet, EditorError> {
        let color_change = record.color_change();
        let added = record.replay(&mut self.project, Direction::Redo);
        if let Err(error) = self.project.json_room() {
            record.replay(&mut self.project, Direction::Undo);
            return Err(error);
        }
        self.invalidate(record.target(), record.area(&self.project));
        self.history.record(record);
        Ok(ChangeSet { added, color_change, ..self.advance_revision() })
    }

    fn advance_revision(&mut self) -> ChangeSet {
        self.revision += 1;
        self.least_json_room = 0;
        self.change_set()
    }
}

type LayerChangeAt<C> = (usize, Box<LayerChange<C>>, usize);

struct Batch<'a, V> {
    whole: Rect,
    values: &'a mut [V],
    touched: Vec<u64>,
    changes: Vec<Change<V>>,
}

impl<V: Copy + Eq> Batch<'_, V> {
    fn draw(&mut self, Command { shape, from, to, value }: Command<V>) {
        if shape == Tool::Fill {
            return self.fill(from, value);
        }
        shape.visit(wide(from), wide(to), |(x, y)| {
            self.paint(self.whole.position((x as u32, y as u32)), value);
        });
    }

    fn fill(&mut self, start: (u32, u32), value: V) {
        let Some(source) = self.paint(self.whole.position(start), value) else {
            return;
        };
        let mut pending = vec![start];
        while let Some((x, y)) = pending.pop() {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (Some(nx), Some(ny)) = (x.checked_add_signed(dx), y.checked_add_signed(dy)) else { continue };
                let neighbor = (nx, ny);
                if !self.whole.contains(neighbor) {
                    continue;
                }
                let position = self.whole.position(neighbor);
                if self.values[position as usize] == source {
                    self.paint(position, value);
                    pending.push(neighbor);
                }
            }
        }
    }

    fn paint(&mut self, position: u32, value: V) -> Option<V> {
        let index = position as usize;
        let painted = &mut self.values[index];
        if *painted == value {
            return None;
        }
        let before = std::mem::replace(painted, value);
        let word = &mut self.touched[index / VALUES_PER_WORD];
        let bit = 1_u64 << (index % VALUES_PER_WORD);
        if *word & bit == 0 {
            *word |= bit;
            self.changes.push(Change { position, before, after: value });
        }
        Some(before)
    }
}

/// `value` is a palette index, or a tile number on a map. Either way 0 erases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command<V = u8> {
    shape: Tool,
    from: (u32, u32),
    to: (u32, u32),
    value: V,
}

impl<V: Copy> Command<V> {
    pub const fn point(at: (u32, u32), value: V) -> Self {
        Self::line(at, at, value)
    }

    pub const fn line(from: (u32, u32), to: (u32, u32), value: V) -> Self {
        Self { shape: Tool::Line, from, to, value }
    }

    pub const fn rectangle(from: (u32, u32), to: (u32, u32), value: V) -> Self {
        Self { shape: Tool::Rectangle, from, to, value }
    }

    pub const fn fill(start: (u32, u32), value: V) -> Self {
        Self { shape: Tool::Fill, from: start, to: start, value }
    }

    fn checked_visits(self, whole: Rect, check: impl Fn(V) -> Result<(), EditorError>) -> Result<usize, EditorError> {
        check(self.value)?;
        if !whole.contains(self.from) || !whole.contains(self.to) {
            return Err(EditorError::OutsideImage);
        }
        if self.shape == Tool::Fill {
            return whole.area(whole);
        }
        Ok(self.shape.visits(wide(self.from), wide(self.to)) as usize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeSet {
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub added: Option<Added>,
    pub color_change: Option<ColorChange>,
}

fn wide((x, y): (u32, u32)) -> Point {
    (i64::from(x), i64::from(y))
}

fn line(from: Point, to: Point, mut visit: impl FnMut(Point)) {
    let (mut x, mut y) = from.min(to);
    let (end_x, end_y) = from.max(to);
    let dx = end_x - x;
    let dy = -(end_y - y).abs();
    let mut error = dx + dy;
    loop {
        visit((x, y));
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

pub(crate) fn bounds(width: u32, positions: impl Iterator<Item = u32>) -> Option<Rect> {
    positions.map(|p| Rect { x: p % width, y: p / width, width: 1, height: 1 }).reduce(union)
}

fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect { x, y, width: (a.x + a.width).max(b.x + b.width) - x, height: (a.y + a.height).max(b.y + b.height) - y }
}

pub(crate) fn remaining_visits(budget: usize, visits: usize) -> Result<usize, EditorError> {
    budget.checked_sub(visits).ok_or(EditorError::ResourceLimit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewMap;

    const FIRST_CEL: ImageCel = ImageCel { image_index: 0, cel: CelPosition::FIRST };

    pub(super) fn blank_editor(width: u32, height: u32) -> Editor {
        Editor::new(Project::with_image("Star", width, height, &[[0; 4], [255; 4]]))
    }

    fn editor_with_json_room(bytes: usize, colors: &[[u8; 4]]) -> Editor {
        let mut editor = Editor::new(Project::with_image("Star", 1001, 931, colors));
        for _ in 1..9 {
            editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("nine layers of 931,931 pixels");
        }
        let used = editor.project.to_json().expect("measure").len() - editor.project.images[0].layers()[8].name.len();
        let filler = 16 * 1024 * 1024 - bytes - used;
        let name = "\0".repeat(filler / r"\u0000".len()) + &"x".repeat(filler % r"\u0000".len());
        editor.apply(0, Edit::Layer(8, LayerEdit::Rename(&name))).expect("one name fills what the pixels leave");
        Editor::new(editor.project)
    }

    pub(super) fn assert_rejected(editor: &mut Editor, edit: Edit<'_>, error: EditorError) {
        let before = editor.project.clone();
        let history = editor.history.clone();
        let revision = editor.revision;
        assert!(history.can_undo(), "there is a prior edit");
        assert!(history.clone().step(Direction::Redo).is_ok(), "there is a redo");
        assert_eq!(editor.apply(0, edit), Err(error), "the invalid operation fails");
        assert_eq!(editor.project, before, "project unchanged");
        assert_eq!(editor.history, history, "both history directions unchanged");
        assert_eq!(editor.revision, revision, "revision unchanged");
    }

    fn assert_drawing(width: u32, height: u32, command: Command, expected: &[u8]) {
        let mut editor = blank_editor(width, height);
        let change = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[command])).expect("a valid drawing command");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), expected, "exact pixels for {command:?}");
        assert_eq!(change.revision, 1, "one revision for the entire drawing");
    }

    fn assert_outside_image(command: Command) {
        let mut editor = blank_editor(2, 1);
        let result = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[command]));
        assert_eq!(result, Err(EditorError::OutsideImage), "{command:?} is outside");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 0], "no pixels were drawn");
        assert_eq!(editor.revision(), 0, "rejection keeps the revision");
        assert_eq!(editor.history, History::new(LIMITS.history_bytes), "rejection keeps the history");
    }

    #[test]
    fn a_batch_records_each_net_pixel_change_once() {
        let mut editor = blank_editor(2, 1);
        let fill = Command::fill((0, 0), 1);
        let clear = Command::fill((1, 0), 0);
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[fill, clear, Command::point((1, 0), 1)])).expect("overlapping writes");
        assert_eq!(
            editor.history.step(Direction::Undo).expect("one recorded batch"),
            &Record::Pixels(FIRST_CEL, Box::new([Change { position: 1, before: 0, after: 1 }])),
            "only the final change survives"
        );
    }

    #[test]
    fn a_single_pixel_history_batch_costs_64_bytes_plus_its_eight_byte_record() {
        for (budget, retained) in [(71, false), (72, true)] {
            let mut editor = blank_editor(1, 1);
            editor.history = History::new(budget);
            let edit = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("the point is applied");
            assert_eq!(edit.can_undo, retained, "one batch needs exactly 72 bytes with a {budget}-byte budget");
            assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [1], "the edit survives eviction");
        }
    }

    #[test]
    fn req_005_a_cell_of_a_map_costs_twelve_bytes_of_history_when_drawn_and_four_in_an_added_layer() {
        let two_tiles = [Command::line((0, 0), (1, 0), 1)];
        let added_layer = size_of::<(Layer, Cel)>() + "Layer 2".len() + 2 * 4;
        for (edit, bytes) in [(MapEdit::Draw(0, &two_tiles), 2 * 12), (MapEdit::Layer(0, LayerEdit::AddAbove { id: None, name: None }), added_layer)] {
            for (budget, retained) in [(64 + bytes - 1, false), (64 + bytes, true)] {
                let mut editor = blank_editor(1, 1);
                editor.set_tile_size(0, Some((1, 1))).expect("tiles");
                editor.add_map(NewMap { name: "Village", width: 2, height: 1, tile_size: (1, 1), id: None, layer: None }).expect("a map");
                editor.history = History::new(budget);
                let edited = editor.apply_to_map(0, edit).expect("an edit of the map");
                assert_eq!(edited.can_undo, retained, "with a {budget}-byte budget");
            }
        }
    }

    #[test]
    fn the_history_budget_evicts_whole_batches_oldest_first() {
        let mut editor = blank_editor(3, 1);
        editor.history = History::new(2 * 64 + 3 * 8);
        let first = Command::line((0, 0), (1, 0), 1);
        let second = Command::point((2, 0), 1);
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[first])).expect("two records");
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[second])).expect("exactly three records");
        editor.step(Direction::Undo).expect("undo the second batch");
        editor.step(Direction::Undo).expect("the first batch fits at the exact limit");
        editor.step(Direction::Redo).expect("redo the first batch");
        editor.step(Direction::Redo).expect("redo the second batch");
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 0)])).expect("evict the oldest batch");
        editor.step(Direction::Undo).expect("the newest batch is retained");
        editor.step(Direction::Undo).expect("the second batch is retained");
        assert_eq!(editor.step(Direction::Undo), Err(EditorError::HistoryEmpty), "the entire oldest batch was evicted");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [1, 1, 0], "eviction preserves the first batch's effect");
    }

    #[test]
    fn a_batch_over_the_history_budget_applies_but_reports_undo_unavailable_and_clears_both_directions() {
        let mut editor = blank_editor(12, 1);
        editor.history = History::new(2 * 72);
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("one undo record");
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((11, 0), 1)])).expect("a second record");
        let (before, ..) = editor.step(Direction::Undo).expect("one undo and one redo record");
        assert!(before.can_undo, "the first edit remains available before the fill");

        let applied = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((1, 0), 1)])).expect("a 152-byte batch exceeds the 144-byte budget");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [1; 12], "the oversized fill is applied");
        assert_eq!(applied.revision, before.revision + 1, "the fill counts as a successful edit");
        assert!(!applied.can_undo, "the result tells the caller the fill cannot be undone");
        assert_eq!(editor.step(Direction::Undo), Err(EditorError::HistoryEmpty), "the prior undo was discarded");
        assert_eq!(editor.step(Direction::Redo), Err(EditorError::HistoryEmpty), "the prior redo was discarded");
    }

    #[test]
    fn replacing_redo_releases_its_bytes_before_evicting_undo() {
        let mut editor = blank_editor(3, 1);
        editor.history = History::new(2 * 72);
        for x in [0, 1] {
            editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((x, 0), 1)])).expect("one record");
        }
        editor.step(Direction::Undo).expect("leave the second edit in redo");
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((2, 0), 1)])).expect("replace the second edit");
        editor.step(Direction::Undo).expect("undo the replacement");
        editor.step(Direction::Undo).expect("the original first edit still fits");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 0, 0], "both retained batches were undone");
    }

    #[test]
    fn req_033_clearing_the_history_keeps_the_project_and_revision_and_frees_the_whole_budget() {
        let mut editor = blank_editor(3, 1);
        editor.history = History::new(2 * 72);
        let draw_twice = |editor: &mut Editor| {
            for (x, color) in [(0, 1), (1, 1), (0, 0), (1, 0)] {
                editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((x, 0), color)])).expect("one 72-byte record");
            }
        };
        draw_twice(&mut editor);
        editor.step(Direction::Undo).expect("leave one record on each side");
        let before = (editor.project.clone(), editor.revision_token());

        editor.clear_history();

        assert_eq!((editor.project.clone(), editor.revision_token()), before, "only the history changed");
        assert_eq!(
            (editor.step(Direction::Undo), editor.step(Direction::Redo)),
            (Err(EditorError::HistoryEmpty), Err(EditorError::HistoryEmpty)),
            "both directions are gone"
        );
        assert_eq!(editor.history, History::new(2 * 72), "nothing is still counted against the budget");
        draw_twice(&mut editor);
        editor.step(Direction::Undo).expect("the newest edit");
        editor.step(Direction::Undo).expect("as many edits fit as in a new history");
        assert_eq!(editor.step(Direction::Undo), Err(EditorError::HistoryEmpty), "the budget itself did not grow");
    }

    #[test]
    fn req_033_clearing_the_history_leaves_a_preview_in_progress_to_be_committed() {
        let mut editor = blank_editor(3, 1);
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("an edit to forget");
        editor.begin(0, CelPosition::FIRST, Tool::Pencil, (1, 0), 1).expect("start");

        editor.clear_history();

        assert_eq!(editor.rgba(0, 0, editor.project.images[0].rect()).expect("shown"), [[255; 4], [255; 4], [0; 4]].concat(), "still previewed");
        editor.drag((1, 0)).expect("the stroke goes on");
        assert!(editor.commit().expect("commit").can_undo, "the stroke is the only edit to undo");
        assert_eq!(editor.project.images[0].pixels(CelPosition::FIRST).expect("layer"), [1, 1, 1], "committed whole");
    }

    #[test]
    fn drawing_a_point_changes_only_the_requested_pixel() {
        assert_drawing(3, 2, Command::point((1, 1), 1), &[0, 0, 0, 0, 1, 0]);
    }

    #[test]
    fn points_and_fills_outside_the_image_are_rejected_without_changes() {
        for (x, y) in [(2, 0), (0, 1), (u32::MAX, u32::MAX)] {
            assert_outside_image(Command::point((x, y), 1));
            assert_outside_image(Command::fill((x, y), 1));
        }
    }

    #[test]
    fn a_line_includes_both_endpoints_and_breaks_ties_the_same_way_in_reverse() {
        for (from, to) in [((0, 0), (4, 2)), ((4, 2), (0, 0))] {
            assert_drawing(5, 3, Command::line(from, to, 1), &[1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 1]);
        }
    }

    #[test]
    fn lines_and_rectangles_with_either_endpoint_outside_the_image_are_rejected_without_changes() {
        for (from, to) in [((0, 0), (2, 0)), ((0, 1), (0, 0)), ((1, 0), (u32::MAX, u32::MAX))] {
            assert_outside_image(Command::line(from, to, 1));
            assert_outside_image(Command::rectangle(from, to, 1));
        }
    }

    #[test]
    fn a_flat_rectangle_draws_its_inclusive_line() {
        assert_drawing(3, 3, Command::rectangle((0, 1), (2, 1), 1), &[0, 0, 0, 1, 1, 1, 0, 0, 0]);
    }

    #[test]
    fn a_rectangle_draws_only_its_inclusive_outline_in_any_corner_order() {
        for (from, to) in [((1, 0), (3, 2)), ((3, 2), (1, 0)), ((1, 2), (3, 0)), ((3, 0), (1, 2))] {
            assert_drawing(4, 3, Command::rectangle(from, to, 1), &[0, 1, 1, 1, 0, 1, 0, 1, 0, 1, 1, 1]);
        }
    }

    #[test]
    fn a_fill_changes_only_the_four_connected_region_of_the_starting_index() {
        let mut editor = blank_editor(4, 3);
        for (x, y) in [(1, 0), (2, 1), (1, 2)] {
            editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((x, y), 1)])).expect("a boundary pixel");
        }
        let change = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((1, 1), 1)])).expect("a fill inside the image");
        assert_eq!(
            editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"),
            [1, 1, 0, 0, 1, 1, 1, 0, 1, 1, 0, 0],
            "the fill cannot cross a diagonal gap"
        );
        assert_eq!(change.revision, 4, "the fill advances the revision once");
    }

    #[test]
    fn drawing_the_same_color_again_keeps_the_revision_and_history() {
        for command in [Command::point((1, 1), 1), Command::line((0, 2), (1, 0), 1), Command::rectangle((1, 2), (0, 0), 1), Command::fill((0, 0), 1)] {
            let mut editor = blank_editor(2, 3);
            let change = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[command])).expect("a valid drawing command");
            let before = editor.project().clone();
            let history = editor.history.clone();
            let repeated = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[command])).expect("a same-color overwrite succeeds");
            assert_eq!(editor.project(), &before, "{command:?} leaves the image unchanged");
            assert_eq!(repeated.revision, change.revision, "{command:?} keeps the revision");
            assert_eq!(editor.history, history, "{command:?} keeps the history");
        }
    }

    #[test]
    fn a_steep_descending_line_reaches_both_image_edges_in_either_direction() {
        for (from, to) in [((0, 4), (2, 0)), ((2, 0), (0, 4))] {
            assert_drawing(3, 5, Command::line(from, to, 1), &[0, 0, 1, 0, 0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 0]);
        }
    }

    #[test]
    fn a_fill_reaches_every_pixel_of_the_largest_empty_image() {
        let mut editor = blank_editor(1024, 1024);
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((0, 0), 1)])).expect("a full-size fill");
        assert!(
            editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer").iter().all(|&index| index == 1),
            "every pixel is connected to the starting corner"
        );
        let Record::Pixels(FIRST_CEL, changes) = editor.history.step(Direction::Undo).expect("the fill is recorded") else { panic!("expected a pixel batch") };
        assert_eq!(changes.len(), editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer").len(), "each pixel changes once");
    }

    #[test]
    fn a_fill_stops_at_a_different_index_even_when_the_rgba_values_match() {
        let project = Project::with_image("Star", 3, 1, &[[0; 4], [0; 4], [255; 4]]);
        let mut editor = Editor::new(project);
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((1, 0), 1)])).expect("a transparent boundary");
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((0, 0), 2)])).expect("a fill beside the boundary");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [2, 1, 0], "index 1 separates the two regions of index 0");
    }

    #[test]
    fn drawing_with_an_index_outside_the_palette_leaves_the_project_unchanged() {
        let mut editor = blank_editor(2, 2);
        let change = editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((1, 0), 1)])).expect("a valid edit");
        assert_eq!(change.revision, 1, "the first edit advanced the revision");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 1, 0, 0], "the prior edit is visible");
        let before = editor.project().clone();
        let history = editor.history.clone();
        assert!(matches!(history.clone().step(Direction::Undo), Ok(Record::Pixels(FIRST_CEL, changes)) if changes.len() == 1), "one recorded pixel");

        for command in [Command::point((1, 0), 2), Command::line((0, 0), (1, 0), 2), Command::rectangle((0, 0), (1, 1), 2), Command::fill((0, 0), 2)] {
            assert_eq!(editor.apply(0, Edit::Draw(CelPosition::FIRST, &[command])), Err(EditorError::IndexOutsidePalette), "{command:?} has no palette entry");
            assert_eq!(editor.project(), &before, "the entire project is unchanged");
            assert_eq!(editor.revision(), change.revision, "a rejected edit does not advance the revision");
            assert_eq!(editor.history, history, "the prior history is intact");
        }
    }

    #[test]
    fn req_010_protected_layers_reject_writes_without_losing_undo_or_redo() {
        for (op, error) in [(LayerEdit::Locked(true), EditorError::LayerLocked), (LayerEdit::Visible(false), EditorError::LayerHidden)] {
            let mut e = blank_editor(1, 1);
            e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add");
            e.apply(0, Edit::Layer(1, op)).expect("protect");
            e.apply(0, Edit::Layer(1, LayerEdit::Rename("Sky"))).expect("can rename");
            e.step(Direction::Undo).expect("leave redo");
            assert_rejected(&mut e, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[Command::point((0, 0), 1)]), error);
            if error == EditorError::LayerLocked {
                assert_rejected(&mut e, Edit::Layer(1, LayerEdit::Delete), error);
            } else {
                e.apply(0, Edit::Layer(1, LayerEdit::Delete)).expect("hidden layer can be deleted");
                e.step(Direction::Undo).expect("restore");
                assert!(!e.project.images[0].layers()[1].visible, "still hidden");
            }
        }
    }

    #[test]
    fn req_010_invalid_layer_edits_preserve_both_history_directions() {
        let mut e = blank_editor(1, 1);
        e.apply(0, Edit::Layer(0, LayerEdit::Rename("A"))).expect("rename");
        e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("second");
        e.step(Direction::Undo).expect("one layer and redo");
        for (op, error) in [
            (LayerEdit::Delete, EditorError::LastLayer),
            (LayerEdit::Rename(""), EditorError::InvalidLayerName),
            (LayerEdit::Rename(" \t　"), EditorError::InvalidLayerName),
            (LayerEdit::Reorder(1), EditorError::InvalidReference),
        ] {
            assert_rejected(&mut e, Edit::Layer(0, op), error);
        }
        for op in [
            LayerEdit::AddAbove { id: None, name: None },
            LayerEdit::Delete,
            LayerEdit::Reorder(0),
            LayerEdit::Rename("A"),
            LayerEdit::Visible(false),
            LayerEdit::Locked(true),
        ] {
            assert_rejected(&mut e, Edit::Layer(1, op), EditorError::InvalidReference);
        }
        assert_rejected(&mut e, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[]), EditorError::InvalidReference);
        assert_eq!(e.apply(0, Edit::Layer(0, LayerEdit::Reorder(0))), Ok(e.change_set()), "same position is unchanged");
        e.step(Direction::Redo).expect("the original redo remains");
        for _ in 2..16 {
            e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("up to the layer limit");
        }
        e.apply(0, Edit::Layer(0, LayerEdit::Delete)).expect("remove");
        e.step(Direction::Undo).expect("restore at limit");
        assert_eq!(e.project.images[0].layers().len(), 16, "inclusive limit");
        assert_eq!(Project::from_json(e.project.to_json().expect("save sixteen layers")), Ok(e.project.clone()), "the maximum layer count reloads");
        assert_rejected(&mut e, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None }), EditorError::ResourceLimit);
    }

    #[test]
    fn req_010_oversized_layer_edits_preserve_the_project_revision_undo_and_redo() {
        let mut e = editor_with_json_room(0, &[[0; 4], [255; 4]]);
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("draw");
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 0)])).expect("erase");
        e.step(Direction::Undo).expect("keep redo");
        for op in [LayerEdit::AddAbove { id: None, name: None }, LayerEdit::Rename("Layer 12"), LayerEdit::Rename("\0\0"), LayerEdit::Visible(false)] {
            assert_rejected(&mut e, Edit::Layer(0, op), EditorError::ResourceLimit);
        }
        e.apply(0, Edit::Layer(0, LayerEdit::Locked(true))).expect("true takes one byte less than false");
        e.apply(0, Edit::Layer(0, LayerEdit::Rename("Layer 12"))).expect("use the remaining byte");
        e.apply(0, Edit::Layer(0, LayerEdit::Rename("A"))).expect("shorten");
        e.step(Direction::Undo).expect("restore exact limit with redo");
        assert_rejected(&mut e, Edit::Layer(0, LayerEdit::Locked(false)), EditorError::ResourceLimit);
    }

    #[test]
    fn req_005_mixed_history_fits_exactly_and_evicts_the_oldest_batch_one_byte_over() {
        let fixed = 64 + size_of::<(Layer, crate::model::Cel)>();
        let name = "星";
        let rename = fixed + "Layer 2".len() + name.len();
        for (frames, excess) in [(1, 0), (1, 1), (2, 0), (2, 1)] {
            let cels = 3 * frames + (frames - 1) * size_of::<crate::model::Cel>();
            let (add, delete) = (fixed + "Layer 2".len() + cels, fixed + name.len() + cels);
            let mut e = blank_editor(3, 1);
            for _ in 1..frames {
                e.apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty })).expect("another frame");
            }
            e.history = History::new(add + 72 + rename + delete - excess);
            e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add");
            e.apply(0, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[Command::point((0, 0), 1)])).expect("one pixel");
            for visible in [false, true] {
                e.apply(0, Edit::Layer(1, LayerEdit::Visible(visible))).expect("a pair of toggles costs nothing");
            }
            e.apply(0, Edit::Layer(1, LayerEdit::Rename(name))).expect("rename");
            e.apply(0, Edit::Layer(1, LayerEdit::Delete)).expect("delete");
            e.step(Direction::Undo).expect("restore layer");
            assert_eq!(e.project.images[0].pixels(CelPosition { frame: 0, layer: 1 }), Some([1, 0, 0].as_slice()), "deleted pixels survive");
            e.step(Direction::Undo).expect("undo rename");
            e.step(Direction::Undo).expect("undo drawing");
            assert_eq!(e.step(Direction::Undo).is_ok(), excess == 0, "only the exact fit retains the addition");
        }
    }

    #[test]
    fn req_017_frames_in_the_history_cost_their_cels_and_pixels_and_evict_the_oldest_first() {
        let cel = size_of::<crate::model::Cel>() + 3;
        let frame = 64 + size_of::<crate::model::Frame>() + 2 * cel;
        for (content, excess) in [(NewFrame::Copy, 0), (NewFrame::Copy, 1), (NewFrame::FlippedCopy, 0), (NewFrame::FlippedCopy, 1)] {
            let mut e = blank_editor(3, 1);
            e.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("two layers");
            e.history = History::new(3 * frame - excess);
            e.apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty })).expect("an empty frame");
            e.apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: None, duration_ms: None, content })).expect("a copy");
            e.apply(0, Edit::Frame(1, FrameEdit::Delete)).expect("delete");
            e.step(Direction::Undo).expect("restore the copy");
            e.step(Direction::Undo).expect("remove the copy");
            assert_eq!(e.step(Direction::Undo).is_ok(), excess == 0, "only the exact fit retains the first addition");
        }
    }

    #[test]
    fn req_017_a_move_in_the_history_also_costs_the_range_ends_it_changed() {
        let mut e = blank_editor(1, 1);
        e.apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty })).expect("a second frame");
        let ids: Vec<_> = e.project().images()[0].frame_ids().collect();
        e.apply(0, Edit::Range(0, RangeEdit::Set { name: "walk", from: ids[0], to: ids[1] })).expect("a range of both frames");
        let project = e.project;
        let fixed = 64 + size_of::<crate::model::Frame>();
        let ends = size_of::<crate::model::RangeEnds>();
        for excess in [0, 1] {
            let mut e = Editor::new(project.clone());
            e.history = History::new(2 * fixed + size_of::<u32>() + ends - excess);
            e.apply(0, Edit::Frame(0, FrameEdit::Duration { through: 0, duration_ms: 80 })).expect("a time");
            e.apply(0, Edit::Frame(0, FrameEdit::Reorder(1))).expect("a move");
            e.step(Direction::Undo).expect("the move");
            assert_eq!(e.step(Direction::Undo).is_ok(), excess == 0, "only the exact fit retains the time");
        }
    }

    #[test]
    fn req_017_a_range_in_the_history_costs_the_longer_of_its_names_whichever_way_it_was_last_swapped() {
        let fixed = 64 + size_of::<crate::model::FrameRange>();
        for excess in [0, 1] {
            let mut e = blank_editor(1, 1);
            let end = e.project().images()[0].frame_ids().next().expect("a frame");
            let set = |name| Edit::Range(0, RangeEdit::Set { name, from: end, to: end });
            e.history = History::new(4 * fixed + "walk".len() + 2 * "walking".len() + "run".len() - excess);
            e.apply(0, set("walk")).expect("add");
            e.apply(0, set("walking")).expect("a longer name");
            e.step(Direction::Undo).expect("the shorter name");
            e.step(Direction::Redo).expect("the longer name");
            e.apply(0, set("run")).expect("a shorter name");
            e.apply(0, Edit::Range(0, RangeEdit::Delete)).expect("delete");
            for _ in 0..3 {
                e.step(Direction::Undo).expect("a retained edit");
            }
            assert_eq!(e.step(Direction::Undo).is_ok(), excess == 0, "only the exact fit retains the addition");
        }
    }

    #[test]
    fn req_017_a_range_edit_past_the_end_of_the_list_is_refused() {
        let mut e = blank_editor(1, 1);
        let end = e.project().images()[0].frame_ids().next().expect("a frame");
        for (index, edit) in [(1, RangeEdit::Set { name: "walk", from: end, to: end }), (0, RangeEdit::Delete)] {
            assert_eq!(e.apply(0, Edit::Range(index, edit)), Err(EditorError::InvalidReference));
            assert_eq!(e.revision(), 0);
        }
    }

    #[test]
    fn req_017_frame_and_range_edits_wait_for_the_preview_to_end() {
        let mut e = blank_editor(1, 1);
        e.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("preview");
        for edit in [
            FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Copy },
            FrameEdit::Delete,
            FrameEdit::Reorder(0),
            FrameEdit::Duration { through: 0, duration_ms: 1 },
        ] {
            assert_eq!(e.apply(0, Edit::Frame(0, edit)), Err(EditorError::PreviewActive));
        }
        assert_eq!(e.apply(0, Edit::Range(0, RangeEdit::Delete)), Err(EditorError::PreviewActive));
    }

    #[test]
    fn req_031_rejects_changes_to_entry_zero_without_altering_the_project_revision_or_history() {
        let mut editor = blank_editor(1, 1);
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("draw");
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 0)])).expect("erase");
        editor.step(Direction::Undo).expect("keep redo");
        assert_rejected(&mut editor, Edit::SetColor(2, [5; 4]), EditorError::IndexOutsidePalette);
        for color in [[1, 2, 3, 0], [255; 4], [0; 4]] {
            assert_rejected(&mut editor, Edit::SetColor(0, color), EditorError::InvalidPalette);
        }
    }

    #[test]
    fn req_031_rejects_a_257th_color_without_altering_the_project_revision_or_history() {
        let mut editor = Editor::new(Project::with_image("Star", 1, 1, &[[0; 4]; 255]));
        editor.apply(0, Edit::AppendColor([255; 4])).expect("fill palette");
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 255)])).expect("use the last color");
        editor.step(Direction::Undo).expect("leave a drawing to redo");
        assert_rejected(&mut editor, Edit::AppendColor([3; 4]), EditorError::ResourceLimit);
        editor.step(Direction::Redo).expect("draw again");
        assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST), Some([255].as_slice()), "redo still uses the last color");
    }

    #[test]
    fn req_031_appending_a_color_checks_the_exact_json_size_before_committing() {
        let entry = r##","#03030303""##.len();
        for extra in [0, 1] {
            let mut editor = editor_with_json_room(entry - extra, &[[0; 4]; 2]);
            editor.apply(0, Edit::SetColor(1, [1; 4])).expect("edit");
            editor.apply(0, Edit::SetColor(1, [2; 4])).expect("another edit");
            editor.step(Direction::Undo).expect("leave redo");
            let append = Edit::AppendColor([3; 4]);
            if extra == 0 {
                editor.apply(0, append).expect("the exact limit fits");
                let saved = editor.project().to_json().expect("save");
                assert_eq!(saved.len(), 16 * 1024 * 1024, "the last byte is used");
                assert_eq!(Project::from_json(&saved).as_ref(), Ok(editor.project()), "the full project reloads");
            } else {
                assert_rejected(&mut editor, append, EditorError::ResourceLimit);
                editor.step(Direction::Redo).expect("the rejected append preserves redo");
                assert_eq!(editor.project().images()[0].colors(), [[0; 4], [2; 4]], "no extra entry survives");
            }
        }
    }

    #[test]
    fn req_031_palette_and_drawing_records_share_the_history_budget() {
        for excess in [0, 1] {
            let mut editor = blank_editor(1, 1);
            editor.history = History::new(2 * (64 + 4) + 64 + 8 - excess);
            editor.apply(0, Edit::SetColor(1, [1; 4])).expect("change");
            editor.apply(0, Edit::AppendColor([2; 4])).expect("append");
            editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 2)])).expect("draw");
            editor.step(Direction::Undo).expect("undo drawing");
            editor.step(Direction::Undo).expect("undo append");
            assert_eq!(editor.project.images[0].colors(), [[0; 4], [1; 4]], "only the first edit remains applied");
            assert_eq!(editor.step(Direction::Undo).is_ok(), excess == 0, "one byte over evicts the first edit");
        }
    }

    #[test]
    fn req_008_composites_a_rectangular_preview_before_committing_one_point() {
        let mut e = blank_editor(3, 2);
        let rect = Rect { x: 1, y: 0, width: 2, height: 2 };
        e.begin(0, CelPosition::FIRST, Tool::Pencil, (2, 1), 1).expect("start");
        assert_eq!(e.rgba(0, 0, rect).expect("crop"), [[0; 4], [0; 4], [0; 4], [255; 4]].concat(), "two rows");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("layer"), [0; 6], "still floating");
        assert_eq!(e.commit().expect("commit").revision, 1, "commit once");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("layer"), [0, 0, 0, 0, 0, 1], "committed");
    }

    #[test]
    fn req_008_pencil_updates_only_the_new_segment_and_undo_restores_the_whole_stroke() {
        let mut e = blank_editor(4, 2);
        let image = Target::Image(0).id(&e.project);
        e.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("start");
        e.drag((3, 0)).expect("across");
        e.take_dirty();
        e.drag((3, 1)).expect("down");
        let dirty = e.take_dirty();
        assert_eq!(dirty, Some((image, Rect { x: 3, y: 1, width: 1, height: 1 })), "new pixel only");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("committed"), [0; 8], "floating");
        let change = e.commit().expect("commit");
        assert_eq!(change.revision, 1, "one edit");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [1, 1, 1, 1, 0, 0, 0, 1], "connected");
        e.take_dirty();
        let (undo, ..) = e.step(Direction::Undo).expect("undo");
        assert_eq!(e.take_dirty(), Some((image, Rect { x: 0, y: 0, width: 4, height: 2 })), "whole stroke");
        assert!(undo.can_redo, "one redo");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("undone"), [0; 8], "all restored");
        assert!(!e.step(Direction::Redo).expect("redo").0.can_redo, "redo consumed");
    }

    #[test]
    fn req_008_clips_each_segment_even_when_both_ends_are_outside() {
        let mut e = blank_editor(4, 3);
        e.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("start");
        for offset in [(-2, 1), (5, 1), (5, 3), (2, 2)] {
            e.drag(offset).expect("captured pointer");
        }
        e.commit().expect("commit");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("layer"), [1, 0, 0, 0, 1, 1, 1, 1, 0, 0, 1, 1], "no line along the right edge");
    }

    #[test]
    fn req_008_replaces_the_previous_outline_with_the_clipped_shape_from_the_start() {
        for (tool, expected) in [(Tool::Line, [1, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1]), (Tool::Rectangle, [1, 1, 1, 1, 1, 0, 0, 1, 1, 1, 1, 1])] {
            let mut e = blank_editor(4, 3);
            e.begin(0, CelPosition::FIRST, tool, (0, 0), 1).expect("start");
            e.drag((0, 2)).expect("first");
            e.take_dirty();
            e.drag((3, 2)).expect("reshape");
            assert_eq!(e.take_dirty(), Some((Target::Image(0).id(&e.project), e.project.images[0].rect())), "clear previous outline");
            e.drag((0, 0)).expect("shrink");
            assert_eq!(e.take_dirty(), Some((Target::Image(0).id(&e.project), e.project.images[0].rect())), "repaint everything the longer shape covered");
            e.drag((3, 2)).expect("reshape again");
            e.commit().expect("commit");
            assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("layer"), expected, "{tool:?}");
        }
    }

    #[test]
    fn req_008_rejected_segments_leave_the_current_preview_and_both_history_directions_intact() {
        let mut e = blank_editor(2, 1);
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("first");
        e.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((1, 0), 1)])).expect("second");
        e.step(Direction::Undo).expect("create redo");
        let history = e.history.clone();
        let before = e.project.clone();
        e.begin(0, CelPosition::FIRST, Tool::Pencil, (1, 0), 1).expect("start");
        assert_eq!(e.begin(0, CelPosition::FIRST, Tool::Fill, (0, 0), 0), Err(EditorError::PreviewActive), "one stroke at a time");
        assert_eq!(e.drag((i32::MAX, i32::MIN)), Err(EditorError::ResourceLimit), "bounded work");
        assert_eq!(e.rgba(0, 0, e.project.images[0].rect()).expect("preview"), [255; 8], "unchanged preview");
        assert_eq!(e.rgba(0, 0, Rect { x: u32::MAX, y: 0, width: 2, height: 1 }), Err(EditorError::OutsideImage), "checked before indexing");
        e.cancel();
        assert_eq!(e.project, before, "no changes");
        assert_eq!(e.history, history, "history unchanged");
        assert_eq!(e.revision(), 3, "revision unchanged");
    }

    #[test]
    fn req_008_limits_visits_over_a_whole_pencil_stroke_but_per_line_or_rectangle() {
        let limit = 8_388_608;
        for (tool, longest, next) in
            [(Tool::Pencil, vec![limit / 2 - 2, 0], 1), (Tool::Line, vec![limit - 1, 0, limit - 1], limit), (Tool::Rectangle, vec![limit - 1], limit)]
        {
            let mut e = blank_editor(2, 1);
            e.begin(0, CelPosition::FIRST, tool, (0, 0), 1).expect("start");
            for x in longest {
                e.drag((x, 0)).expect("within the limit");
            }
            assert_eq!(e.drag((next, 0)), Err(EditorError::ResourceLimit), "{tool:?} is one visit over");
        }
    }

    #[test]
    fn req_008_more_than_ten_thousand_moves_commit_as_one_stroke() {
        let mut e = blank_editor(3, 1);
        e.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("start");
        for i in 0..10_001 {
            e.drag((1 - i % 2, 0)).expect("short segment");
        }
        e.drag((2, 0)).expect("final pixel");
        assert_eq!(e.commit().expect("commit").revision, 1, "one commit");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [1, 1, 1], "first and last pixels retained");
        assert!(!e.step(Direction::Undo).expect("undo stroke").0.can_undo, "one history entry");
        assert_eq!(e.project().images()[0].pixels(CelPosition::FIRST).expect("row"), [0, 0, 0], "blank again");
    }
}
