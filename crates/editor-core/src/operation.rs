use std::marker::PhantomData;

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeOwned, Error},
};
use serde_json::{Map, Value, value::RawValue};

use crate::{
    ChangeSet, Command, Edit, Editor, EditorError, FrameEdit, FrameId, Image, ImageId, Layer, LayerEdit, LayerId, NewImage, Project, RangeEdit, Rect, Region,
    Transform,
    command::remaining_visits,
    model::{
        FrameRange, LIMITS,
        json::{Entries, Object, colors, pixels::index},
    },
};

/// One edit received as JSON. Applying it makes at most one undo step, and none when it adds, renames or deletes an image.
/// `image` may be `None` while the project has only one image. A layer or a frame decides its image by itself.
/// A `None` in `rows`, written as `..`, leaves the pixel as it is.
/// AI agents read the documentation of the variants and fields as the description of each tool.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Write a block of pixels on one layer, up to 10000 pixels (100x100) in one call. Best for anything detailed.
    SetPixels {
        frame: Option<FrameId>,
        layer: LayerId,
        /// Left edge of the block; 0 is the leftmost column
        x: u32,
        /// Top edge of the block; 0 is the top row
        y: u32,
        /// One string per row, top to bottom, all of the same length. Each pixel is two hex digits of its palette index: 00 erases to transparent, and .. keeps the pixel as it is
        #[serde(deserialize_with = "rows")]
        #[cfg_attr(feature = "schemars", schemars(with = "Vec<String>"))]
        rows: Vec<Vec<Option<u8>>>,
    },
    /// Draw a line one pixel wide, both ends included. Equal ends draw a single pixel.
    DrawLine {
        frame: Option<FrameId>,
        layer: LayerId,
        /// One end as [x, y]; [0, 0] is the top-left pixel
        from: [u32; 2],
        /// The other end as [x, y]
        to: [u32; 2],
        /// Palette index; 0 erases to transparent
        color: u8,
    },
    /// Draw a rectangle, both corners included: its outline one pixel wide, or the whole area when filled.
    DrawRectangle {
        frame: Option<FrameId>,
        layer: LayerId,
        /// One corner as [x, y]; [0, 0] is the top-left pixel
        from: [u32; 2],
        /// The opposite corner as [x, y]
        to: [u32; 2],
        /// Palette index; 0 erases to transparent
        color: u8,
        /// true fills the inside too; only the outline if omitted
        #[serde(default)]
        filled: bool,
    },
    /// Recolor the pixel at a point and all pixels of the same index joined to it up, down, left or right. Only this layer is looked at.
    FloodFill {
        frame: Option<FrameId>,
        layer: LayerId,
        /// Starting point as [x, y]; [0, 0] is the top-left pixel
        at: [u32; 2],
        /// Palette index; 0 erases to transparent
        color: u8,
    },
    /// Copy an area to another place on the same layer in the same frame, flipped or rotated if wanted. Source pixels of index 0 leave the destination as it is; every other index is copied, even one whose color is fully transparent. Parts outside the image are cut off. With erase_source it becomes a move, and with `to` at the source's own top-left corner it flips or rotates in place.
    CopyRegion {
        frame: Option<FrameId>,
        layer: LayerId,
        /// Left edge of the source; 0 is the leftmost column
        x: u32,
        /// Top edge of the source; 0 is the top row
        y: u32,
        /// Width of the source in pixels
        width: u32,
        /// Height of the source in pixels
        height: u32,
        /// Top-left corner of the result as [x, y]; may be negative
        to: [i32; 2],
        /// flip_x mirrors left and right, flip_y mirrors top and bottom, rotate_right turns a quarter clockwise and swaps width and height
        transform: Option<Transform>,
        /// true clears the source first; it stays if omitted
        #[serde(default)]
        erase_source: bool,
    },
    /// Add a frame directly after another one: an empty one shown for 100 ms, or with duplicate a copy to change on its own.
    AddFrame {
        /// ID of the frame before the new one, and the one to copy
        after: FrameId,
        /// true copies the pixels of every layer and the duration; the new frame is empty if omitted
        #[serde(default)]
        duplicate: bool,
        /// UUID for the new frame, not used by any other frame; a random one if omitted. The answer gives it as frame_id
        id: Option<FrameId>,
    },
    /// Delete a frame with its pixels on every layer. The only frame, a frame at either end of a named range, and any frame while a layer is locked cannot be deleted.
    DeleteFrame {
        /// ID of the frame
        frame: FrameId,
    },
    /// Change one property of a frame: position or duration_ms. A frame moved within a named range stays in it, and the range keeps its place; one moved in between its ends joins it. A frame at an end of a longer range cannot be moved out.
    UpdateFrame {
        /// ID of the frame
        frame: FrameId,
        /// Exactly one property with its new value, such as {"position": 0}
        #[serde(deserialize_with = "one_property")]
        change: FrameProperty,
    },
    /// Name a run of frames, such as one walking direction, to be played as a loop; or with previous_name change the name and both ends of an existing range at once. Ranges may overlap.
    SetRange {
        /// Name not used by any other range, up to 300 bytes
        name: String,
        /// ID of the first frame of the range
        from: FrameId,
        /// ID of the last frame, which is included; the same as from for a range of one frame
        to: FrameId,
        /// Present name of the range to change; adds a new range if omitted
        previous_name: Option<String>,
    },
    /// Delete a named range. Its frames stay.
    DeleteRange {
        image: Option<ImageId>,
        /// Name of the range
        name: String,
    },
    /// Add an empty, visible layer directly above another one.
    AddLayer {
        /// ID of the layer below the new one
        above: LayerId,
        /// UUID for the new layer, not used by any other layer; a random one if omitted. The answer gives it as layer_id
        id: Option<LayerId>,
    },
    /// Delete a layer with its pixels. A locked layer and the last layer cannot be deleted.
    DeleteLayer { layer: LayerId },
    /// Change one property of a layer: name, visible, locked or position. Hidden and locked layers refuse drawing. Changing visible, or locked, of the same layer several times in a row counts as one step, and as none once it is back as it was; undo then takes back the edit before.
    UpdateLayer {
        layer: LayerId,
        /// Exactly one property with its new value, such as {"visible": false}
        #[serde(deserialize_with = "one_property")]
        change: LayerProperty,
    },
    /// Change an existing color in the palette of one image, and with it every pixel of that index there. Index 0 is always transparent and cannot be changed.
    SetColor {
        image: Option<ImageId>,
        /// Palette index, 1 or more
        index: u8,
        /// The new color as #RRGGBBAA
        #[serde(deserialize_with = "colors::deserialize_one")]
        #[cfg_attr(feature = "schemars", schemars(with = "String"))]
        rgba: [u8; 4],
    },
    /// Add a color to the end of the palette of one image, which holds up to 256 colors.
    AddColor {
        image: Option<ImageId>,
        /// The color as #RRGGBBAA
        #[serde(deserialize_with = "colors::deserialize_one")]
        #[cfg_attr(feature = "schemars", schemars(with = "String"))]
        rgba: [u8; 4],
    },
    /// Add an image to the project, with one empty layer, one frame and a palette of its own. The other images stay as they are. This is not an undo step and clears the undo steps; delete_image removes the image again.
    AddImage {
        /// Name of the image, up to 300 bytes; several images may have the same one
        name: String,
        /// Width in pixels, 1 to 1024
        width: u32,
        /// Height in pixels, 1 to 1024
        height: u32,
        /// 1 to 256 colors as #RRGGBBAA. The first is index 0, the transparent one, and must have alpha 00, such as #00000000
        #[serde(deserialize_with = "colors::deserialize")]
        #[cfg_attr(feature = "schemars", schemars(with = "Vec<String>"))]
        palette: Vec<[u8; 4]>,
        /// UUID for the new image, not used by any other image; a random one if omitted. The answer gives it as image_id
        id: Option<ImageId>,
        /// UUID for its layer, likewise; the answer gives it as layer_id
        layer_id: Option<LayerId>,
        /// UUID for its frame, likewise; the answer gives it as frame_id
        frame_id: Option<FrameId>,
    },
    /// Rename an image. This is not an undo step and clears the undo steps; giving it the name it has changes nothing.
    RenameImage {
        /// ID of the image
        image: ImageId,
        /// New name, up to 300 bytes
        name: String,
    },
    /// Delete an image with its layers, frames, ranges and palette. The only image, and one with a locked layer, cannot be deleted. This cannot be undone and clears the undo steps. Until the project is saved again, the saved file still has the image.
    DeleteImage {
        /// ID of the image
        image: ImageId,
    },
}

impl Operation {
    pub fn apply(self, editor: &mut Editor) -> Result<ChangeSet, Rejection> {
        self.apply_with_visits(editor).map(|(change, _)| change)
    }

    fn apply_with_visits(self, editor: &mut Editor) -> Result<(ChangeSet, usize), Rejection> {
        let project = editor.project();
        let (commands, mut block, property, range_name): (Vec<_>, _, _, String);
        let (image_index, edit) = match self {
            Self::SetPixels { frame, layer, x, y, rows } => {
                let (image_index, cel) = project.cel_position(frame, layer)?;
                let image = &project.images[image_index];
                commands = (0..)
                    .zip(rows)
                    .flat_map(|(dy, row)| (0..).zip(row).map(move |(dx, color)| ((x.saturating_add(dx), y.saturating_add(dy)), color)))
                    .take(LIMITS.batch_commands + 1)
                    .map(|(point, color)| Command::point(point, color.or_else(|| image.pixel(cel, point)).unwrap_or(0)))
                    .collect();
                (image_index, Edit::Draw(cel, &commands))
            }
            Self::DrawLine { frame, layer, from, to, color } => {
                commands = vec![Command::line(from.into(), to.into(), color)];
                in_image(project.cel_position(frame, layer)?, |cel| Edit::Draw(cel, &commands))
            }
            Self::DrawRectangle { frame, layer, from, to, color, filled: false } => {
                commands = vec![Command::rectangle(from.into(), to.into(), color)];
                in_image(project.cel_position(frame, layer)?, |cel| Edit::Draw(cel, &commands))
            }
            Self::DrawRectangle { frame, layer, from, to, color, filled: true } => {
                in_image(project.cel_position(frame, layer)?, |cel| Edit::Region(cel, Region::Fill(spanning(from, to), color)))
            }
            Self::FloodFill { frame, layer, at, color } => {
                commands = vec![Command::fill(at.into(), color)];
                in_image(project.cel_position(frame, layer)?, |cel| Edit::Draw(cel, &commands))
            }
            Self::CopyRegion { frame, layer, x, y, width, height, to, transform, erase_source } => {
                let (image_index, cel) = project.cel_position(frame, layer)?;
                let source = Rect { x, y, width, height };
                block = project.images[image_index].copy(cel, source)?;
                if let Some(transform) = transform {
                    block.transform(transform);
                }
                let region = if erase_source { Region::Move(source, to.into(), &block) } else { Region::Paste(to.into(), &block) };
                (image_index, Edit::Region(cel, region))
            }
            Self::AddFrame { after, duplicate, id } => {
                in_image(project.frame_position(None, Some(after))?, |index| Edit::Frame(index, FrameEdit::AddAfter { id, duplicate }))
            }
            Self::DeleteFrame { frame } => in_image(project.frame_position(None, Some(frame))?, |index| Edit::Frame(index, FrameEdit::Delete)),
            Self::UpdateFrame { frame, change } => {
                let edit = match change {
                    FrameProperty::Position(position) => FrameEdit::Reorder(position),
                    FrameProperty::DurationMs(duration_ms) => FrameEdit::Duration(duration_ms),
                };
                in_image(project.frame_position(None, Some(frame))?, |index| Edit::Frame(index, edit))
            }
            Self::SetRange { name, from, to, previous_name } => {
                let (image_index, _) = project.frame_position(None, Some(from))?;
                let image = &project.images[image_index];
                project.frame_position(Some(image.id()), Some(to))?;
                let index = previous_name.map_or(Ok(image.ranges.len()), |previous| image.range_position(&previous))?;
                range_name = name;
                (image_index, Edit::Range(index, RangeEdit::Set { name: &range_name, from, to }))
            }
            Self::DeleteRange { image, name } => {
                let image_index = project.image_position(image)?;
                (image_index, Edit::Range(project.images[image_index].range_position(&name)?, RangeEdit::Delete))
            }
            Self::AddLayer { above, id } => in_image(project.layer_position(above)?, |index| Edit::Layer(index, LayerEdit::AddAbove(id))),
            Self::DeleteLayer { layer } => in_image(project.layer_position(layer)?, |index| Edit::Layer(index, LayerEdit::Delete)),
            Self::UpdateLayer { layer, change } => {
                property = change;
                in_image(project.layer_position(layer)?, |index| Edit::Layer(index, property.edit()))
            }
            Self::SetColor { image, index, rgba } => (project.image_position(image)?, Edit::SetColor(index, rgba)),
            Self::AddColor { image, rgba } => (project.image_position(image)?, Edit::AppendColor(rgba)),
            Self::AddImage { name, width, height, palette, id, layer_id, frame_id } => {
                let image = NewImage { name: &name, width, height, colors: &palette, id, layer: layer_id, frame: frame_id };
                return Ok((editor.add_image(image)?, (width * height) as usize));
            }
            Self::RenameImage { image, name } => return Ok((editor.rename_image(project.image_position(Some(image))?, &name)?, 0)),
            Self::DeleteImage { image } => return Ok((editor.delete_image(project.image_position(Some(image))?)?, 0)),
        };
        editor.apply_with_visits(image_index, edit).map_err(|error| Rejection::new(error, reason(edit, error, &editor.project().images()[image_index])))
    }
}

impl Project {
    /// Applies `{"operations": [...]}` in order, all or nothing.
    pub fn apply_patch(self, json: impl AsRef<[u8]>) -> Result<Self, Rejection> {
        Self::check_json_size_bytes(json.as_ref().len())?;
        let Object(Patch { operations }) = serde_json::from_slice(json.as_ref())?;
        if operations.len() > LIMITS.batch_commands {
            return Err(EditorError::ResourceLimit.into());
        }
        let mut editor = Editor::new(self);
        let mut remaining = LIMITS.batch_pixel_visits;
        for (number, operation) in operations.into_iter().enumerate() {
            remaining = apply_json(operation, &mut editor, remaining).map_err(|rejection| Rejection { operation: Some(number), ..rejection })?;
        }
        Ok(editor.into_project())
    }
}

impl Image {
    /// The position among all frames of the one shown `elapsed_ms` after playback of the named range, or of every frame, began. Playback repeats.
    pub fn frame_at(&self, range: Option<&str>, elapsed_ms: u64) -> Result<usize, Rejection> {
        let span = match range {
            Some(name) => self.span(&self.ranges[self.range_position(name)?]),
            None => 0..=self.frames.len() - 1,
        };
        let first = *span.start();
        let durations = self.frames[span].iter().map(|frame| u64::from(frame.duration_ms));
        let elapsed_in_loop = elapsed_ms % durations.clone().sum::<u64>();
        let mut end = 0;
        let is_over = |duration: &u64| {
            end += duration;
            end <= elapsed_in_loop
        };
        Ok(first + durations.take_while(is_over).count())
    }

    fn range_position(&self, name: &str) -> Result<usize, Rejection> {
        self.ranges.iter().position(|range| range.name == name).ok_or_else(|| {
            let message = format!("no range has the name {}; use a range name of the same image from get_project or validate", quoted(name));
            Rejection::new(EditorError::InvalidReference, message)
        })
    }
}

/// Why an operation or a patch was refused. `operation` counts from zero and is absent when the refusal is not about one operation of a patch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Rejection {
    pub error: EditorError,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<usize>,
}

impl Rejection {
    pub fn new(error: EditorError, message: impl Into<String>) -> Self {
        Self { error, message: message.into(), operation: None }
    }
}

impl From<EditorError> for Rejection {
    fn from(error: EditorError) -> Self {
        Self::new(error, error.to_string())
    }
}

impl From<serde_json::Error> for Rejection {
    fn from(error: serde_json::Error) -> Self {
        Self::new(EditorError::InvalidInput, error.to_string())
    }
}

/// The JSON answer to a refused tool call. `revision` is that of the open project, or `None` when none is open.
#[derive(Serialize)]
pub struct Refusal<R> {
    #[serde(flatten)]
    pub reason: R,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch<'a> {
    #[serde(borrow, deserialize_with = "operations")]
    operations: Vec<&'a RawValue>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LayerProperty {
    /// New name, up to 300 bytes
    Name(String),
    /// false hides the layer from previews and exports
    Visible(bool),
    /// true protects the layer from drawing and deletion
    Locked(bool),
    /// Final place in the stack, counted from 0 at the bottom
    Position(usize),
}

impl LayerProperty {
    fn edit(&self) -> LayerEdit<'_> {
        match self {
            Self::Name(name) => LayerEdit::Rename(name),
            Self::Visible(visible) => LayerEdit::Visible(*visible),
            Self::Locked(locked) => LayerEdit::Locked(*locked),
            Self::Position(position) => LayerEdit::Reorder(*position),
        }
    }
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FrameProperty {
    /// Final place in playing order, counted from 0 for the first frame
    Position(usize),
    /// How long the frame is shown in milliseconds, 1 to 60000
    DurationMs(u32),
}

/// Reads the arguments of a call to `tool` as the enum whose `op` holds the names of the tools.
pub fn parse_call<T: DeserializeOwned>(tool: &str, mut arguments: Map<String, Value>) -> Result<T, Rejection> {
    if arguments.insert("op".into(), tool.into()).is_some() {
        return Err(Rejection::new(EditorError::InvalidInput, "unknown field `op`"));
    }
    Ok(serde_json::from_value(arguments.into())?)
}

fn apply_json(operation: &RawValue, editor: &mut Editor, remaining: usize) -> Result<usize, Rejection> {
    let Object(operation) = serde_json::from_str::<Object<Operation>>(operation.get())?;
    let (_, visits) = operation.apply_with_visits(editor)?;
    Ok(remaining_visits(remaining, visits)?)
}

fn operations<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<&'de RawValue>, D::Error> {
    deserializer.deserialize_seq(Entries(LIMITS.batch_commands, PhantomData))
}

fn reason(edit: Edit<'_>, error: EditorError, image: &Image) -> String {
    match (edit, error) {
        (Edit::Layer(_, LayerEdit::Reorder(to)), EditorError::InvalidReference) => {
            format!("position {to} is out of range; use 0 (bottom) to {} (top)", image.layers().len() - 1)
        }
        (Edit::Layer(_, LayerEdit::AddAbove(Some(LayerId(id)))), EditorError::InvalidReference) => taken_id("a layer", "id", &id),
        (Edit::Frame(_, FrameEdit::AddAfter { id: Some(id), .. }), EditorError::InvalidReference) => taken_id("a frame", "id", &id),
        (Edit::Frame(_, FrameEdit::AddAfter { .. }), EditorError::ResourceLimit) if image.frames.len() == LIMITS.frames => {
            format!("an image holds at most {} frames; delete one first", LIMITS.frames)
        }
        (Edit::Frame(_, FrameEdit::AddAfter { .. }), EditorError::ResourceLimit) => over_file_size("another frame"),
        (Edit::Frame(_, FrameEdit::Delete), EditorError::LayerLocked) => while_locked("a frame", image.layers()),
        (Edit::Frame(index, FrameEdit::Delete), EditorError::InvalidReference) => held_by(image.ranges_ending_at(image.frames[index].id)),
        (Edit::Frame(_, FrameEdit::Reorder(to)), EditorError::InvalidReference) if to >= image.frames.len() => {
            format!("position {to} is out of range; use 0 (first) to {} (last)", image.frames.len() - 1)
        }
        (Edit::Frame(index, FrameEdit::Reorder(to)), EditorError::InvalidReference) => held_by(image.ranges_broken_by_move(index, to)),
        (Edit::Frame(_, FrameEdit::Duration(_)), EditorError::InvalidInput) => {
            format!("the duration must be a whole number of milliseconds from {} to {}", LIMITS.duration_ms.start(), LIMITS.duration_ms.end())
        }
        (Edit::Frame(_, FrameEdit::Duration(_)), EditorError::ResourceLimit) => over_file_size("a longer number"),
        (Edit::Range(_, RangeEdit::Set { name, .. }), EditorError::InvalidInput) => {
            format!("a range already has the name {}; use another name, or change that range", quoted(name))
        }
        (Edit::Range(..), EditorError::InvalidLayerName) => "a range name needs non-whitespace text".into(),
        (Edit::Range(index, _), EditorError::ResourceLimit) if index == LIMITS.ranges => {
            format!("an image holds at most {index} named ranges; delete one first")
        }
        (Edit::Range(..), EditorError::ResourceLimit) => over_file_size("this range"),
        (Edit::Range(_, RangeEdit::Set { .. }), EditorError::InvalidReference) => "the range starts after it ends; swap its two ends".into(),
        _ => error.to_string(),
    }
}

pub(crate) fn over_file_size(addition: &str) -> String {
    format!("with {addition} the project would exceed the {} MiB limit of its file", LIMITS.json_bytes >> 20)
}

pub(crate) fn while_locked(deleted: &str, layers: &[Layer]) -> String {
    let locked = listed(layers.iter().filter(|layer| layer.locked).map(|layer| &layer.name));
    format!("{deleted} cannot be deleted while a layer is locked ({locked}); unlock it first")
}

pub(crate) fn taken_id(owner: &str, argument: &str, id: &impl std::fmt::Display) -> String {
    format!("{owner} already has the ID \"{id}\"; leave {argument} out or use a new UUID")
}

fn in_image<'a, T>((image_index, position): (usize, T), edit: impl FnOnce(T) -> Edit<'a>) -> (usize, Edit<'a>) {
    (image_index, edit(position))
}

fn held_by<'a>(ranges: impl Iterator<Item = &'a FrameRange>) -> String {
    let names = listed(ranges.map(|range| &range.name));
    format!("the frame is at an end of a named range ({names}); change the ends of that range or delete it first")
}

fn listed<'a>(names: impl Iterator<Item = &'a String>) -> String {
    names.map(|name| quoted(name)).collect::<Vec<_>>().join(", ")
}

fn quoted(name: &str) -> String {
    Value::from(name).to_string()
}

fn spanning(a: [u32; 2], b: [u32; 2]) -> Rect {
    let side = |axis: usize| a[axis].abs_diff(b[axis]).saturating_add(1);
    Rect { x: a[0].min(b[0]), y: a[1].min(b[1]), width: side(0), height: side(1) }
}

fn rows<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Vec<Option<u8>>>, D::Error> {
    let texts = Vec::<String>::deserialize(deserializer)?;
    let first = texts.first().map_or(0, |text| text.chars().count());
    let pixel = |row: usize, column: usize, pair: &[u8]| match pair {
        b".." => Ok(None),
        _ => index(pair).map(Some).ok_or_else(|| {
            let found = String::from_utf8_lossy(pair);
            D::Error::custom(format!("rows[{row}] has {found:?} as pixel {column}, counting from 0; write two hex digits, or .. to keep the pixel"))
        }),
    };
    (0..)
        .zip(&texts)
        .map(|(row, text)| match text.chars().count() {
            length if length != first => Err(D::Error::custom(format!(
                "rows[{row}] is {length} characters long but rows[0] is {first}; every row needs the same number of pixels, two characters each"
            ))),
            _ => (0..).zip(text.as_bytes().chunks(2)).map(|(column, pair)| pixel(row, column, pair)).collect(),
        })
        .collect()
}

fn one_property<'de, T: Deserialize<'de>, D: Deserializer<'de>>(deserializer: D) -> Result<T, D::Error> {
    T::deserialize(deserializer).map_err(|error| D::Error::custom(format!("change takes exactly one property: {error}")))
}
