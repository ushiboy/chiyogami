use std::{marker::PhantomData, num::NonZeroU32};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeOwned, Error},
};
use serde_json::{Map, Value, value::RawValue};

use crate::{
    Added, ChangeSet, ColorChange, Command, Edit, EditScope, Editor, EditorError, FrameEdit, FrameId, Image, ImageId, Layer, LayerEdit, LayerId, MapEdit,
    NewFrame, NewImage, NewMap, Project, RangeEdit, Rect, Region, TilemapId, Transform,
    command::{MapLayer, Surface, Target, remaining_visits},
    model::{
        FrameRange, LIMITS,
        json::{Entries, Object, colors, pixels::index},
    },
};

/// One edit received as JSON. Applying it makes at most one undo step, and none when it adds, renames or deletes an image or a map, or cuts an image into
/// tiles. `image` may be `None` while the project has only one image. A layer or a frame decides its image, or its map, by itself.
/// A `None` in `rows`, written as `..` for a pixel and as `null` for a tile, leaves what is there.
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
    /// Copy an area to another place on the same layer: pixels of an image in the same frame, flipped or rotated if wanted, or tiles on a map, where transform and frame are refused. Source pixels of index 0 and empty cells leave the destination as it is, unlike 0 in set_tiles, which erases; every other index is copied, even one whose color is fully transparent. Parts outside the image or map are cut off. With erase_source it becomes a move, and with `to` at the source's own top-left corner it flips or rotates in place.
    CopyRegion {
        frame: Option<FrameId>,
        layer: LayerId,
        /// Left edge of the source; 0 is the leftmost column
        x: u32,
        /// Top edge of the source; 0 is the top row
        y: u32,
        /// Width of the source in pixels, or in tiles on a map
        width: u32,
        /// Height of the source in pixels, or in tiles on a map
        height: u32,
        /// Top-left corner of the result as [x, y]; may be negative
        to: [i32; 2],
        /// flip_x mirrors left and right, flip_y mirrors top and bottom, rotate_right turns a quarter clockwise and swaps width and height
        transform: Option<Transform>,
        /// true clears the source first; it stays if omitted
        #[serde(default)]
        erase_source: bool,
    },
    /// Add a frame directly after another one: an empty one, or with duplicate a copy to change on its own.
    AddFrame {
        /// ID of the frame before the new one, and the one to copy
        after: FrameId,
        /// true copies the pixels of every layer, and the duration unless duration_ms is given; the new frame is empty if omitted
        #[serde(default)]
        duplicate: bool,
        /// How long the new frame is shown, 1 to 60000 milliseconds; if omitted, 100, or as long as the copied frame
        duration_ms: Option<u32>,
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
    /// Place or erase a block of tiles on one layer of a map, up to 10000 tiles (100x100) in one call. The number of a tile is `first` of its image in get_project + column + row * `columns`, counting from 0 at the top left of the image. A map takes the tiles of every image with its tile_size.
    SetTiles {
        layer: LayerId,
        /// Left edge of the block in tiles; 0 is the leftmost column of the map
        x: u32,
        /// Top edge of the block in tiles; 0 is the top row of the map
        y: u32,
        /// Rows of tile numbers, top to bottom, all of the same length, such as [[1, 2], [5, 6]]. 0 erases, and null keeps the tile that is there. get_tiles answers in the same form
        #[serde(deserialize_with = "tile_rows")]
        rows: Vec<Vec<Option<u32>>>,
        /// Width of the area to fill in tiles, repeating rows from its top left; that of rows if omitted
        width: Option<NonZeroU32>,
        /// Height of that area, likewise
        height: Option<NonZeroU32>,
    },
    /// Add an empty, visible layer directly above another one of an image or a map.
    AddLayer {
        /// ID of the layer below the new one
        above: LayerId,
        /// Name of the new layer, up to 300 bytes; Layer and the next free number if omitted
        name: Option<String>,
        /// UUID for the new layer, not used by any other layer; a random one if omitted. The answer gives it as layer_id
        id: Option<LayerId>,
    },
    /// Delete a layer of an image or a map with its pixels or tiles. A locked layer and the last layer cannot be deleted.
    DeleteLayer { layer: LayerId },
    /// Change one property of a layer of an image or a map: name, visible, locked or position. Hidden and locked layers refuse drawing. Changing visible, or locked, of the same layer several times in a row counts as one step, and as none once it is back as it was; undo then takes back the edit before.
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
    /// Delete a color no pixel uses from the palette of one image. Every later color moves down by one index, and its pixels follow, so the image looks the same; use the new indices from then on. Index 0 and a color used in any frame or layer, hidden and locked ones too, cannot be deleted.
    DeleteColor {
        image: Option<ImageId>,
        /// Palette index, 1 or more
        index: u8,
    },
    /// Rename the project. This is not an undo step and clears the undo steps; giving it the name it has changes nothing.
    RenameProject {
        /// New name, up to 300 bytes
        name: String,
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
    /// Delete an image with its layers, frames, ranges and palette. An image with a locked layer, or one whose tiles are on a map, cannot be deleted. This cannot be undone and clears the undo steps. Until the project is saved again, the saved file still has the image. Refused while a page is connected; the user can delete it in the page.
    DeleteImage {
        /// ID of the image
        image: ImageId,
    },
    /// Cut an image into tiles of one size, row by row from the top left, to place them on maps of that tile size. get_project then lists them as `tiles` of the image. The pixels stay, and drawing in the image changes its tiles on every map. Refused while a map has tiles of the image, unless it already has this size. This is not an undo step and clears the undo steps.
    SetTileSize {
        /// ID of the image
        image: ImageId,
        /// Size of a tile in pixels as [width, height], such as [16, 16]; null or leaving it out makes it an image without tiles again
        tile_size: Option<[u32; 2]>,
    },
    /// Add a map with one empty layer to the project, at most 4096 pixels on each side, to be filled with set_tiles. This is not an undo step and clears the undo steps; delete_map removes the map again.
    AddMap {
        /// Name of the map, up to 300 bytes; several maps may have the same one
        name: String,
        /// Width in tiles, 1 to 1024
        width: u32,
        /// Height in tiles, 1 to 1024
        height: u32,
        /// Size of a tile in pixels as [width, height]. It cannot be changed later. The map takes tiles of the images cut to this size with set_tile_size
        tile_size: [u32; 2],
        /// UUID for the new map, not used by any other map or image; a random one if omitted. The answer gives it as map_id
        id: Option<TilemapId>,
        /// UUID for its layer, not used by any other layer; a random one if omitted. The answer gives it as layer_id
        layer_id: Option<LayerId>,
    },
    /// Rename a map. This is not an undo step and clears the undo steps; giving it the name it has changes nothing.
    RenameMap {
        /// ID of the map
        map: TilemapId,
        /// New name, up to 300 bytes
        name: String,
    },
    /// Delete a map with its layers. The images with its tiles stay. A map with a locked layer cannot be deleted. This cannot be undone and clears the undo steps. Until the project is saved again, the saved file still has the map. Refused while a page is connected; the user can delete it in the page.
    DeleteMap {
        /// ID of the map
        map: TilemapId,
    },
}

impl Operation {
    pub fn apply(self, editor: &mut Editor) -> Result<ChangeSet, Rejection> {
        self.apply_within(editor, EditScope::Project).map(|(change, _)| change)
    }

    pub(crate) fn target(&self, project: &Project) -> Result<Option<Target>, Rejection> {
        let image_index = match *self {
            Self::SetPixels { layer, .. }
            | Self::DrawLine { layer, .. }
            | Self::DrawRectangle { layer, .. }
            | Self::FloodFill { layer, .. }
            | Self::CopyRegion { layer, .. }
            | Self::SetTiles { layer, .. }
            | Self::AddLayer { above: layer, .. }
            | Self::DeleteLayer { layer }
            | Self::UpdateLayer { layer, .. } => return Ok(Some(project.layer_position(layer)?.0)),
            Self::AddFrame { after: frame, .. } | Self::DeleteFrame { frame } | Self::UpdateFrame { frame, .. } | Self::SetRange { from: frame, .. } => {
                project.frame_position(None, Some(frame))?.0
            }
            Self::DeleteRange { image, .. } | Self::SetColor { image, .. } | Self::AddColor { image, .. } | Self::DeleteColor { image, .. } => {
                project.image_position(image)?
            }
            Self::RenameProject { .. }
            | Self::AddImage { .. }
            | Self::RenameImage { .. }
            | Self::DeleteImage { .. }
            | Self::SetTileSize { .. }
            | Self::AddMap { .. }
            | Self::RenameMap { .. }
            | Self::DeleteMap { .. } => return Ok(None),
        };
        Ok(Some(Target::Image(image_index)))
    }

    pub(crate) fn apply_within(self, editor: &mut Editor, scope: EditScope) -> Result<(ChangeSet, usize), Rejection> {
        let project = editor.project();
        scope.check(&self, project)?;
        let (commands, mut block, range_name): (Vec<_>, _, String);
        let (image_index, edit) = match self {
            Self::SetPixels { frame, layer, x, y, rows } => {
                let (image_index, cel) = project.cel_position(frame, layer)?;
                project.check_block(Target::Image(image_index), block_at(x, y, &rows))?;
                let image = &project.images[image_index];
                commands = (y..)
                    .zip(rows)
                    .flat_map(|(y, row)| (x..).zip(row).map(move |(x, color)| ((x, y), color)))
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
                let source = Rect { x, y, width, height };
                let cleared = erase_source.then_some(source);
                if let (Target::Map(map_index), layer) = project.layer_position(layer)? {
                    if frame.is_some() || transform.is_some() {
                        let message = "tiles on a map cannot be flipped or rotated, and a map has no frames; leave out transform and frame";
                        return Err(Rejection::new(EditorError::InvalidInput, message));
                    }
                    return copy_tiles(editor, MapLayer { map_index, layer }, source, to.into(), cleared);
                }
                let (image_index, cel) = project.cel_position(frame, layer)?;
                block = project.copy(image_index, cel, source)?;
                if let Some(transform) = transform {
                    block.transform(transform);
                }
                (image_index, Edit::Region(cel, Region::placing(&block, to.into(), cleared)))
            }
            Self::AddFrame { after, duplicate, duration_ms, id } => {
                let content = if duplicate { NewFrame::Copy } else { NewFrame::Empty };
                in_image(project.frame_position(None, Some(after))?, |index| Edit::Frame(index, FrameEdit::AddAfter { id, duration_ms, content }))
            }
            Self::DeleteFrame { frame } => in_image(project.frame_position(None, Some(frame))?, |index| Edit::Frame(index, FrameEdit::Delete)),
            Self::UpdateFrame { frame, change } => in_image(project.frame_position(None, Some(frame))?, |index| {
                let edit = match change {
                    FrameProperty::Position(position) => FrameEdit::Reorder(position),
                    FrameProperty::DurationMs(duration_ms) => FrameEdit::Duration { through: index, duration_ms },
                };
                Edit::Frame(index, edit)
            }),
            Self::SetRange { name, from, to, previous_name } => {
                let (image_index, _, _) = project.frame_span(from, to)?;
                let image = &project.images[image_index];
                let index = previous_name.map_or(Ok(image.ranges.len()), |previous| image.range_position(&previous))?;
                range_name = name;
                (image_index, Edit::Range(index, RangeEdit::Set { name: &range_name, from, to }))
            }
            Self::DeleteRange { image, name } => {
                let image_index = project.image_position(image)?;
                (image_index, Edit::Range(project.images[image_index].range_position(&name)?, RangeEdit::Delete))
            }
            Self::SetTiles { layer, x, y, rows, width, height } => {
                let block = block_at(x, y, &rows);
                let area = Rect { width: width.map_or(block.width, NonZeroU32::get), height: height.map_or(block.height, NonZeroU32::get), ..block };
                return set_tiles(editor, layer, &rows, area);
            }
            Self::AddLayer { above, name, id } => return edit_layer(editor, above, LayerEdit::AddAbove { id, name: name.as_deref() }),
            Self::DeleteLayer { layer } => return edit_layer(editor, layer, LayerEdit::Delete),
            Self::UpdateLayer { layer, change } => return edit_layer(editor, layer, change.edit()),
            Self::SetColor { image, index, rgba } => (project.image_position(image)?, Edit::SetColor(index, rgba)),
            Self::AddColor { image, rgba } => (project.image_position(image)?, Edit::AppendColor(rgba)),
            Self::DeleteColor { image, index } => (project.image_position(image)?, Edit::DeleteColor(index)),
            Self::RenameProject { name } => return Ok((editor.rename_project(&name)?, 0)),
            Self::AddImage { name, width, height, palette, id, layer_id, frame_id } => {
                let image = NewImage { name: &name, width, height, colors: &palette, id, layer: layer_id, frame: frame_id };
                return Ok((editor.add_image(image)?, (width * height) as usize));
            }
            Self::RenameImage { image, name } => return Ok((editor.rename_image(project.image_position(Some(image))?, &name)?, 0)),
            Self::DeleteImage { image } => return Ok((editor.delete_image(project.image_position(Some(image))?)?, 0)),
            Self::SetTileSize { image, tile_size } => {
                return Ok((editor.set_tile_size(project.image_position(Some(image))?, tile_size.map(Into::into))?, 0));
            }
            Self::AddMap { name, width, height, tile_size, id, layer_id } => {
                let map = NewMap { name: &name, width, height, tile_size: tile_size.into(), id, layer: layer_id };
                return Ok((editor.add_map(map)?, (width * height) as usize));
            }
            Self::RenameMap { map, name } => return Ok((editor.rename_map(project.map_position(Some(map))?, &name)?, 0)),
            Self::DeleteMap { map } => return Ok((editor.delete_map(project.map_position(Some(map))?)?, 0)),
        };
        editor.apply_with_reason(image_index, edit)
    }
}

impl Editor {
    /// Applies an edit no operation stands for, and says why it was refused as an operation does. Also gives how many pixels were visited.
    pub fn apply_with_reason(&mut self, image_index: usize, edit: Edit<'_>) -> Result<(ChangeSet, usize), Rejection> {
        self.apply_with_visits(image_index, edit).map_err(|error| Rejection::new(error, reason(edit, error, &self.project().images()[image_index])))
    }

    /// Applies the operations in order, each as an edit of its own. A refusal drops the editor with those already applied, so pass a clone to go on from here.
    pub fn apply_patch(mut self, patch: Patch, scope: EditScope) -> Result<(Self, Vec<Addition>, Vec<ColorChange>), Rejection> {
        let mut remaining = LIMITS.batch_pixel_visits;
        let (mut additions, mut color_changes) = (Vec::new(), Vec::new());
        for (operation, json) in patch.operations.into_iter().enumerate() {
            let (ChangeSet { added, color_change, .. }, left) =
                apply_json(&json, &mut self, scope, remaining).map_err(|rejection| Rejection { operation: Some(operation), ..rejection })?;
            remaining = left;
            additions.extend(added.map(|added| Addition { operation, added }));
            color_changes.extend(color_change);
        }
        Ok((self, additions, color_changes))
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

/// Operations to apply together. The arguments of each are read when its turn comes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    #[serde(deserialize_with = "operations")]
    operations: Vec<Box<RawValue>>,
}

impl Patch {
    /// Reads `{"operations": [...]}`.
    pub fn from_json(json: impl AsRef<[u8]>) -> Result<Self, Rejection> {
        Project::check_json_size_bytes(json.as_ref().len())?;
        let Object(patch) = serde_json::from_slice::<Object<Self>>(json.as_ref())?;
        if patch.operations.len() > LIMITS.batch_commands {
            return Err(EditorError::ResourceLimit.into());
        }
        Ok(patch)
    }
}

/// What the operation of a patch with this number, counted from zero, added.
#[derive(Serialize)]
pub struct Addition {
    operation: usize,
    #[serde(flatten)]
    added: Added,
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

fn apply_json(operation: &RawValue, editor: &mut Editor, scope: EditScope, remaining: usize) -> Result<(ChangeSet, usize), Rejection> {
    let Object(operation) = serde_json::from_str::<Object<Operation>>(operation.get())?;
    let (change, visits) = operation.apply_within(editor, scope)?;
    Ok((change, remaining_visits(remaining, visits)?))
}

fn operations<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Box<RawValue>>, D::Error> {
    deserializer.deserialize_seq(Entries(LIMITS.batch_commands, PhantomData))
}

fn edit_layer(editor: &mut Editor, layer: LayerId, edit: LayerEdit<'_>) -> Result<(ChangeSet, usize), Rejection> {
    let (target, index) = editor.project().layer_position(layer)?;
    let change = editor.edit_layer(target, index, edit);
    change.map(|change| (change, 0)).map_err(|error| Rejection::new(error, layer_reason(edit, error, target.layers(editor.project()).len())))
}

fn layer_reason(edit: LayerEdit<'_>, error: EditorError, layer_count: usize) -> String {
    match (edit, error) {
        (LayerEdit::Reorder(to), EditorError::InvalidReference) => format!("position {to} is out of range; use 0 (bottom) to {} (top)", layer_count - 1),
        (LayerEdit::AddAbove { id: Some(LayerId(id)), .. }, EditorError::InvalidReference) => taken_id("a layer", "id", &id),
        (LayerEdit::AddAbove { .. }, EditorError::ResourceLimit) if layer_count == LIMITS.layers => {
            format!("at most {layer_count} layers can be stacked; delete one first")
        }
        (LayerEdit::AddAbove { .. }, EditorError::ResourceLimit) => over_file_size("another layer"),
        (LayerEdit::Rename(_), EditorError::ResourceLimit) => over_file_size("a longer name"),
        _ => plain_reason(error),
    }
}

fn block_at<T>(x: u32, y: u32, rows: &[Vec<T>]) -> Rect {
    Rect { x, y, width: rows.first().map_or(0, Vec::len) as u32, height: rows.len() as u32 }
}

fn set_tiles(editor: &mut Editor, layer: LayerId, rows: &[Vec<Option<u32>>], area: Rect) -> Result<(ChangeSet, usize), Rejection> {
    let project = editor.project();
    let MapLayer { map_index, layer } = project.map_layer(layer)?;
    project.check_block(Target::Map(map_index), area)?;
    let map = &project.maps[map_index];
    let present = map.cells(layer).ok_or(EditorError::InvalidReference)?;
    let check = map.tile_checker(&project.images)?;
    let mut commands = Vec::new();
    for (y, row) in (area.y..area.y + area.height).zip(rows.iter().cycle()) {
        for (x, tile) in (area.x..area.x + area.width).zip(row.iter().cycle()) {
            let tile = tile.unwrap_or_else(|| present[map.rect().position((x, y)) as usize]);
            check(tile).map_err(|error| {
                let (width, height) = map.tile_size();
                let message = format!(
                    "no image cut into tiles of {width} × {height} pixels has the tile {tile} for [{x}, {y}] on the map; take the numbers from `tiles` in get_project or validate, or use 0 to erase and null to keep a tile"
                );
                Rejection::new(error, message)
            })?;
            commands.push(Command::point((x, y), tile));
        }
    }
    edit_tiles(editor, map_index, MapEdit::Draw(layer, &commands))
}

fn copy_tiles(editor: &mut Editor, surface: MapLayer, source: Rect, to: (i32, i32), cleared: Option<Rect>) -> Result<(ChangeSet, usize), Rejection> {
    let project = editor.project();
    let tiles = surface.copy(project, source).map_err(|error| project.misplaced(surface.target(), error))?;
    edit_tiles(editor, surface.map_index, MapEdit::Region(surface.layer, Region::placing(&tiles, to, cleared)))
}

fn edit_tiles(editor: &mut Editor, map_index: usize, edit: MapEdit<'_>) -> Result<(ChangeSet, usize), Rejection> {
    editor.apply_to_map_with_visits(map_index, edit).map_err(|error| {
        let message = if error == EditorError::ResourceLimit { over_file_size("these tiles") } else { plain_reason(error) };
        Rejection::new(error, message)
    })
}

fn plain_reason(error: EditorError) -> String {
    match error {
        EditorError::LayerLocked => r#"the layer is locked; unlock it first with update_layer and {"locked": false}"#.into(),
        EditorError::LayerHidden => r#"the layer is hidden; show it first with update_layer and {"visible": true}"#.into(),
        _ => error.to_string(),
    }
}

fn reason(edit: Edit<'_>, error: EditorError, image: &Image) -> String {
    match (edit, error) {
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
        (Edit::Frame(_, FrameEdit::AddAfter { .. } | FrameEdit::Duration { .. }), EditorError::InvalidInput) => {
            format!("the duration must be a whole number of milliseconds from {} to {}", LIMITS.duration_ms.start(), LIMITS.duration_ms.end())
        }
        (Edit::Frame(_, FrameEdit::Duration { .. }), EditorError::ResourceLimit) => over_file_size("a longer number"),
        (Edit::Range(_, RangeEdit::Set { name, .. }), EditorError::InvalidInput) => {
            format!("a range already has the name {}; use another name, or change that range", quoted(name))
        }
        (Edit::Range(..), EditorError::InvalidLayerName) => "a range name needs non-whitespace text".into(),
        (Edit::Range(index, _), EditorError::ResourceLimit) if index == LIMITS.ranges => {
            format!("an image holds at most {index} named ranges; delete one first")
        }
        (Edit::Range(..), EditorError::ResourceLimit) => over_file_size("this range"),
        (Edit::Range(_, RangeEdit::Set { .. }), EditorError::InvalidReference) => "the range starts after it ends; swap its two ends".into(),
        (Edit::DeleteColor(index), EditorError::InvalidReference) => while_used(index, image),
        _ => plain_reason(error),
    }
}

fn while_used(color: u8, image: &Image) -> String {
    let uses: Vec<_> = image.cels_using(color).collect();
    let layers = image.layers().iter().enumerate().filter(|(layer, _)| uses.iter().any(|cel| cel.layer == *layer));
    let names = listed(layers.map(|(_, layer)| &layer.name));
    let first = uses.first().map_or(0, |cel| cel.frame) + 1;
    format!("color {color} is used on {names}, first in frame {first} of {}; repaint those pixels before deleting it", image.frames.len())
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
    if first == 0 {
        return Err(D::Error::custom("rows needs at least one pixel"));
    }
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

fn tile_rows<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Vec<Option<u32>>>, D::Error> {
    let rows = Vec::<Vec<Option<u32>>>::deserialize(deserializer)?;
    let first = rows.first().map_or(0, Vec::len);
    if first == 0 {
        return Err(D::Error::custom("rows needs at least one tile"));
    }
    match (0..).zip(&rows).find(|(_, row)| row.len() != first) {
        Some((row, tiles)) => {
            Err(D::Error::custom(format!("rows[{row}] has {} tiles but rows[0] has {first}; every row needs the same number of tiles", tiles.len())))
        }
        None => Ok(rows),
    }
}

fn one_property<'de, T: Deserialize<'de>, D: Deserializer<'de>>(deserializer: D) -> Result<T, D::Error> {
    T::deserialize(deserializer).map_err(|error| D::Error::custom(format!("change takes exactly one property: {error}")))
}
