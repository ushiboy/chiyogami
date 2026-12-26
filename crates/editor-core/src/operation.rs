use std::marker::PhantomData;

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeOwned, Error},
};
use serde_json::{Map, Value, value::RawValue};

use crate::{
    CelPosition, ChangeSet, Command, Edit, Editor, EditorError, FrameEdit, FrameId, LayerEdit, LayerId, Project, RangeEdit, Rect, Region, Transform,
    command::remaining_visits,
    model::{
        FrameRange, LIMITS,
        json::{Entries, Object, colors, pixels::index},
    },
};

/// One edit received as JSON. Applying it makes at most one undo step.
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
    /// Change an existing palette color, and with it every pixel of that index. Index 0 is always transparent and cannot be changed.
    SetColor {
        /// Palette index, 1 or more
        index: u8,
        /// The new color as #RRGGBBAA
        #[serde(deserialize_with = "colors::deserialize_one")]
        #[cfg_attr(feature = "schemars", schemars(with = "String"))]
        rgba: [u8; 4],
    },
    /// Add a color to the end of the palette, which holds up to 256 colors.
    AddColor {
        /// The color as #RRGGBBAA
        #[serde(deserialize_with = "colors::deserialize_one")]
        #[cfg_attr(feature = "schemars", schemars(with = "String"))]
        rgba: [u8; 4],
    },
}

impl Operation {
    pub fn apply(self, editor: &mut Editor) -> Result<ChangeSet, Rejection> {
        self.apply_with_visits(editor).map(|(change, _)| change)
    }

    fn apply_with_visits(self, editor: &mut Editor) -> Result<(ChangeSet, usize), Rejection> {
        let project = editor.project();
        let (commands, mut block, property, range_name): (Vec<_>, _, _, String);
        let edit = match self {
            Self::SetPixels { frame, layer, x, y, rows } => {
                let cel = project.cel_position(frame, layer)?;
                commands = (0..)
                    .zip(rows)
                    .flat_map(|(dy, row)| (0..).zip(row).map(move |(dx, color)| ((x.saturating_add(dx), y.saturating_add(dy)), color)))
                    .take(LIMITS.batch_commands + 1)
                    .map(|(point, color)| Command::point(point, color.or_else(|| project.pixel(cel, point)).unwrap_or(0)))
                    .collect();
                Edit::Draw(cel, &commands)
            }
            Self::DrawLine { frame, layer, from, to, color } => {
                commands = vec![Command::line(from.into(), to.into(), color)];
                Edit::Draw(project.cel_position(frame, layer)?, &commands)
            }
            Self::DrawRectangle { frame, layer, from, to, color, filled: false } => {
                commands = vec![Command::rectangle(from.into(), to.into(), color)];
                Edit::Draw(project.cel_position(frame, layer)?, &commands)
            }
            Self::DrawRectangle { frame, layer, from, to, color, filled: true } => {
                Edit::Region(project.cel_position(frame, layer)?, Region::Fill(spanning(from, to), color))
            }
            Self::FloodFill { frame, layer, at, color } => {
                commands = vec![Command::fill(at.into(), color)];
                Edit::Draw(project.cel_position(frame, layer)?, &commands)
            }
            Self::CopyRegion { frame, layer, x, y, width, height, to, transform, erase_source } => {
                let cel = project.cel_position(frame, layer)?;
                let source = Rect { x, y, width, height };
                block = project.copy(cel, source)?;
                if let Some(transform) = transform {
                    block.transform(transform);
                }
                Edit::Region(cel, if erase_source { Region::Move(source, to.into(), &block) } else { Region::Paste(to.into(), &block) })
            }
            Self::AddFrame { after, duplicate, id } => Edit::Frame(project.frame_position(Some(after))?, FrameEdit::AddAfter { id, duplicate }),
            Self::DeleteFrame { frame } => Edit::Frame(project.frame_position(Some(frame))?, FrameEdit::Delete),
            Self::UpdateFrame { frame, change } => {
                let edit = match change {
                    FrameProperty::Position(position) => FrameEdit::Reorder(position),
                    FrameProperty::DurationMs(duration_ms) => FrameEdit::Duration(duration_ms),
                };
                Edit::Frame(project.frame_position(Some(frame))?, edit)
            }
            Self::SetRange { name, from, to, previous_name } => {
                let index = previous_name.map_or(Ok(project.image.ranges.len()), |previous| project.range_position(&previous))?;
                range_name = name;
                Edit::Range(index, RangeEdit::Set { name: &range_name, from, to })
            }
            Self::DeleteRange { name } => Edit::Range(project.range_position(&name)?, RangeEdit::Delete),
            Self::AddLayer { above, id } => Edit::Layer(project.layer_position(above)?, LayerEdit::AddAbove(id)),
            Self::DeleteLayer { layer } => Edit::Layer(project.layer_position(layer)?, LayerEdit::Delete),
            Self::UpdateLayer { layer, change } => {
                property = change;
                Edit::Layer(project.layer_position(layer)?, property.edit())
            }
            Self::SetColor { index, rgba } => Edit::SetColor(index, rgba),
            Self::AddColor { rgba } => Edit::AppendColor(rgba),
        };
        editor.apply_with_visits(edit).map_err(|error| Rejection::new(error, reason(edit, error, editor.project())))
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

    pub fn frame_position(&self, frame: Option<FrameId>) -> Result<usize, Rejection> {
        match frame {
            Some(id) => self.frame_ids().position(|other| other == id).ok_or_else(|| {
                Rejection::new(EditorError::InvalidReference, format!("no frame has the ID \"{id}\"; use a frame ID from get_project or validate"))
            }),
            None if self.frame_ids().len() == 1 => Ok(0),
            None => Err(Rejection::new(EditorError::InvalidInput, "specify a frame ID from get_project or validate")),
        }
    }

    /// The position among all frames of the one shown `elapsed_ms` after playback of the named range, or of every frame, began. Playback repeats.
    pub fn frame_at(&self, range: Option<&str>, elapsed_ms: u64) -> Result<usize, Rejection> {
        let span = match range {
            Some(name) => self.image.span(&self.image.ranges[self.range_position(name)?]),
            None => 0..=self.image.frames.len() - 1,
        };
        let first = *span.start();
        let durations = self.image.frames[span].iter().map(|frame| u64::from(frame.duration_ms));
        let elapsed_in_loop = elapsed_ms % durations.clone().sum::<u64>();
        let mut end = 0;
        let is_over = |duration: &u64| {
            end += duration;
            end <= elapsed_in_loop
        };
        Ok(first + durations.take_while(is_over).count())
    }

    pub(crate) fn cel_position(&self, frame: Option<FrameId>, layer: LayerId) -> Result<CelPosition, Rejection> {
        Ok(CelPosition { frame: self.frame_position(frame)?, layer: self.layer_position(layer)? })
    }

    fn range_position(&self, name: &str) -> Result<usize, Rejection> {
        self.image.ranges.iter().position(|range| range.name == name).ok_or_else(|| {
            Rejection::new(EditorError::InvalidReference, format!("no range has the name {}; use a range name from get_project or validate", quoted(name)))
        })
    }

    fn layer_position(&self, id: LayerId) -> Result<usize, Rejection> {
        self.layers()
            .iter()
            .position(|layer| layer.id == id)
            .ok_or_else(|| Rejection::new(EditorError::InvalidReference, format!("no layer has the ID \"{}\"; use an ID from the project's layer list", id.0)))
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

fn reason(edit: Edit<'_>, error: EditorError, project: &Project) -> String {
    let image = &project.image;
    match (edit, error) {
        (Edit::Layer(_, LayerEdit::Reorder(to)), EditorError::InvalidReference) => {
            format!("position {to} is out of range; use 0 (bottom) to {} (top)", project.layers().len() - 1)
        }
        (Edit::Layer(_, LayerEdit::AddAbove(Some(LayerId(id)))), EditorError::InvalidReference) => taken_id("layer", &id),
        (Edit::Frame(_, FrameEdit::AddAfter { id: Some(id), .. }), EditorError::InvalidReference) => taken_id("frame", &id),
        (Edit::Frame(_, FrameEdit::AddAfter { .. }), EditorError::ResourceLimit) if image.frames.len() == LIMITS.frames => {
            format!("an image holds at most {} frames; delete one first", LIMITS.frames)
        }
        (Edit::Frame(_, FrameEdit::AddAfter { .. }), EditorError::ResourceLimit) => over_file_size("another frame"),
        (Edit::Frame(_, FrameEdit::Delete), EditorError::LayerLocked) => {
            let locked = listed(image.locked_layers().map(|layer| &layer.name));
            format!("a frame cannot be deleted while a layer is locked ({locked}); unlock it first")
        }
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
        (Edit::Range(_, RangeEdit::Set { from, to, .. }), EditorError::InvalidReference) => {
            let unknown = [from, to].into_iter().find_map(|end| project.frame_position(Some(end)).err());
            unknown.map_or_else(|| "the range starts after it ends; swap its two ends".into(), |rejection| rejection.message)
        }
        _ => error.to_string(),
    }
}

fn over_file_size(addition: &str) -> String {
    format!("with {addition} the project would exceed the {} MiB limit of its file", LIMITS.json_bytes >> 20)
}

fn held_by<'a>(ranges: impl Iterator<Item = &'a FrameRange>) -> String {
    let names = listed(ranges.map(|range| &range.name));
    format!("the frame is at an end of a named range ({names}); change the ends of that range or delete it first")
}

fn taken_id(kind: &str, id: &impl std::fmt::Display) -> String {
    format!("a {kind} already has the ID \"{id}\"; leave id out or use a new UUID")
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
