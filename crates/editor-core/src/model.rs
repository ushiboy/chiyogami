pub(crate) mod json;
mod tilemap;

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(crate) use tilemap::{LayerCells, TileUse, numbers_in_order};
pub use tilemap::{NewMap, Tilemap, TilemapId, Tileset};

use crate::Rect;

const SIDE_PX: u32 = 1024;
const DEFAULT_DURATION_MS: u32 = 100;
pub(crate) const LIMITS: Limits = Limits {
    side_px: SIDE_PX,
    preview_side_px: 1024,
    listed_notices: 100,
    picture_side_px: 4096,
    pixels: (SIDE_PX * SIDE_PX) as usize,
    palette_entries: 256,
    images: 64,
    maps: 64,
    map_side_tiles: 1024,
    tile_number: (1 << 28) - 1,
    layers: 16,
    frames: 256,
    ranges: 64,
    duration_ms: 1..=60_000,
    batch_commands: 10_000,
    batch_pixel_visits: 8_388_608,
    history_bytes: 64 * 1024 * 1024,
    history_batch_overhead_bytes: 64,
    name_bytes: 300,
    json_bytes: 16 * 1024 * 1024,
    png_bytes: 16 * 1024 * 1024,
    png_decoder_bytes: 16 * 1024 * 1024,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub(crate) id: ProjectId,
    pub(crate) name: String,
    pub(crate) images: Vec<Image>,
    pub(crate) maps: Vec<Tilemap>,
}

impl Project {
    pub fn new(name: &str) -> Result<Self, EditorError> {
        check_name_size(name)?;
        Ok(Self { id: ProjectId(Uuid::new_v4()), name: name.to_owned(), images: Vec::new(), maps: Vec::new() })
    }

    pub const fn id(&self) -> Uuid {
        self.id.0
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn images(&self) -> &[Image] {
        &self.images
    }

    pub(crate) fn has_layer(&self, id: LayerId) -> bool {
        self.images.iter().flat_map(Image::layers).chain(self.maps.iter().flat_map(Tilemap::layers)).any(|layer| layer.id == id)
    }

    pub(crate) fn has_frame(&self, id: FrameId) -> bool {
        self.images.iter().flat_map(Image::frame_ids).any(|frame| frame == id)
    }
}

/// An image to add, with one empty layer and one frame. The IDs are those of the image, its layer and its frame, or `None` for random ones.
#[derive(Clone, Copy)]
pub struct NewImage<'a> {
    pub name: &'a str,
    pub width: u32,
    pub height: u32,
    pub colors: &'a [[u8; 4]],
    pub id: Option<ImageId>,
    pub layer: Option<LayerId>,
    pub frame: Option<FrameId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CelPosition {
    pub frame: usize,
    pub layer: usize,
}

impl CelPosition {
    pub const FIRST: Self = Self { frame: 0, layer: 0 };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum EditorError {
    LayerLocked,
    LayerHidden,
    InvalidLayerName,
    NameTooLong,
    LastLayer,
    LastFrame,
    InvalidDimensions,
    InvalidJson,
    InvalidReference,
    UnsupportedFormat,
    InvalidPalette,
    IndexOutsidePalette,
    OutsideImage,
    PreviewActive,
    HistoryEmpty,
    RevisionConflict,
    NotOpenInPage,
    InvalidInput,
    ResourceLimit,
    InvalidPng,
    TooManyColors,
    PaletteFull,
    PngTooLarge,
    PngDimensions,
    AnimatedPng,
    PngEncoding,
}

impl std::fmt::Display for EditorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::LayerLocked => "the layer is locked",
            Self::LayerHidden => "the layer is hidden",
            Self::InvalidLayerName => "a name needs non-whitespace text",
            Self::NameTooLong => return write!(f, "the name is too long (at most {} UTF-8 bytes)", LIMITS.name_bytes),
            Self::LastLayer => "the last layer cannot be removed",
            Self::LastFrame => "the only frame cannot be removed",
            Self::InvalidDimensions => "width and height must be positive and pixels must fill rows of the given width",
            Self::InvalidJson => "the project JSON is invalid",
            Self::InvalidReference => "a project reference is invalid",
            Self::UnsupportedFormat => {
                return write!(f, "the project was saved in another format version; only schema_version {} can be opened", json::SCHEMA_VERSION);
            }
            Self::InvalidPalette => "a palette needs at least one entry and its transparent first entry is fixed in a project",
            Self::IndexOutsidePalette => "a pixel's index is outside the palette",
            Self::OutsideImage => "a coordinate is outside the image",
            Self::PreviewActive => "commit or cancel the current preview first",
            Self::HistoryEmpty => "there is no edit to undo or redo in that direction",
            Self::RevisionConflict => "the project is not at that revision; read it again before editing",
            Self::NotOpenInPage => "the connected page does not show what the edit would change",
            Self::InvalidInput => "the input does not have the expected form",
            Self::ResourceLimit => "the input exceeds a resource limit",
            Self::InvalidPng => "the PNG is corrupt or incomplete",
            Self::TooManyColors => "too many colors for the project palette",
            Self::PaletteFull => "all 256 palette entries are used, leaving no room for transparency",
            Self::PngTooLarge => "the PNG file is too large",
            Self::PngDimensions => "the PNG dimensions exceed the image limit",
            Self::AnimatedPng => "animated PNG is unsupported",
            Self::PngEncoding => "the image could not be encoded as PNG",
        })
    }
}

impl std::error::Error for EditorError {}

pub(crate) struct Limits {
    pub(crate) side_px: u32,
    pub(crate) preview_side_px: u32,
    pub(crate) listed_notices: usize,
    pub(crate) picture_side_px: u32,
    pub(crate) pixels: usize,
    pub(crate) palette_entries: usize,
    pub(crate) images: usize,
    pub(crate) maps: usize,
    pub(crate) map_side_tiles: u32,
    tile_number: u32,
    pub(crate) layers: usize,
    pub(crate) frames: usize,
    pub(crate) ranges: usize,
    pub(crate) duration_ms: RangeInclusive<u32>,
    pub(crate) batch_commands: usize,
    pub(crate) batch_pixel_visits: usize,
    pub(crate) history_bytes: usize,
    pub(crate) history_batch_overhead_bytes: usize,
    name_bytes: usize,
    pub(crate) json_bytes: usize,
    pub(crate) png_bytes: usize,
    pub(crate) png_decoder_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    id: ImageId,
    pub(crate) name: String,
    width: u32,
    height: u32,
    #[serde(with = "json::colors")]
    palette: Vec<[u8; 4]>,
    #[serde(deserialize_with = "json::entries::<{ LIMITS.layers }, _, _>")]
    layers: Vec<Layer>,
    #[serde(deserialize_with = "json::entries::<{ LIMITS.frames }, _, _>")]
    pub(crate) frames: Vec<Frame>,
    #[serde(deserialize_with = "json::entries::<{ LIMITS.ranges }, _, _>")]
    pub(crate) ranges: Vec<FrameRange>,
    #[serde(deserialize_with = "json::tiles")]
    pub(crate) tiles: Option<Tileset>,
}

impl Image {
    pub(crate) fn new(NewImage { name, width, height, colors, id, layer, frame }: NewImage<'_>) -> Result<Self, EditorError> {
        let pixels = pixel_count(width, height)?;
        Layer::validate_name(name)?;
        validate_palette(colors)?;
        let layers = vec![Layer::new(layer, None, &[])?];
        let frames = vec![Frame::blank(frame.unwrap_or_else(FrameId::random), &layers, pixels)];
        let id = id.unwrap_or_else(|| ImageId(Uuid::new_v4()));
        Ok(Self { id, name: name.to_owned(), width, height, palette: colors.to_vec(), layers, frames, ranges: Vec::new(), tiles: None })
    }

    pub const fn id(&self) -> ImageId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub fn colors(&self) -> &[[u8; 4]] {
        &self.palette
    }

    pub fn frame_ids(&self) -> impl ExactSizeIterator<Item = FrameId> {
        self.frames.iter().map(|frame| frame.id)
    }

    pub fn durations_ms(&self) -> impl ExactSizeIterator<Item = u32> {
        self.frames.iter().map(|frame| frame.duration_ms)
    }

    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub fn ranges(&self) -> &[FrameRange] {
        &self.ranges
    }

    pub fn pixels(&self, index: CelPosition) -> Option<&[u8]> {
        self.frames.get(index.frame)?.cels.get(index.layer).map(|cel| cel.pixels.as_slice())
    }

    pub(crate) fn pixel(&self, index: CelPosition, point: (u32, u32)) -> Option<u8> {
        let pixels = self.pixels(index)?;
        self.rect().contains(point).then(|| pixels[self.rect().position(point) as usize])
    }

    pub(crate) const fn rect(&self) -> Rect {
        Rect::whole(self.width, self.height)
    }

    pub(crate) fn pixel_count(&self) -> usize {
        (self.width * self.height) as usize
    }

    pub(crate) fn check_range_at(&self, index: usize, range: &FrameRange) -> Result<(), EditorError> {
        if index >= LIMITS.ranges {
            return Err(EditorError::ResourceLimit);
        }
        Layer::validate_name(&range.name)?;
        if self.ranges.iter().enumerate().any(|(other, taken)| other != index && taken.name == range.name) {
            return Err(EditorError::InvalidInput);
        }
        let span = self.span(range);
        if span.is_empty() || *span.end() == self.frames.len() {
            return Err(EditorError::InvalidReference);
        }
        Ok(())
    }

    pub(crate) fn ranges_ending_at(&self, frame: FrameId) -> impl Iterator<Item = &FrameRange> {
        self.ranges.iter().filter(move |range| [range.from, range.to].contains(&frame))
    }

    pub(crate) fn ranges_broken_by_move(&self, index: usize, to: usize) -> impl Iterator<Item = &FrameRange> {
        self.ranges_ending_at(self.frames[index].id).filter(move |range| range.from != range.to && !self.span(range).contains(&to))
    }

    pub(crate) fn range_ends_after_move(&self, index: usize, to: usize) -> Box<[RangeEnds]> {
        let mut order: Vec<_> = self.frames.iter().map(|frame| frame.id).collect();
        let moved = order.remove(index);
        order.insert(to, moved);
        let spans = self.ranges.iter().map(|range| self.span(range)).enumerate();
        spans
            .filter(|(_, span)| span.contains(&index) && span.contains(&to))
            .map(|(range, span)| RangeEnds { range, from: order[*span.start()], to: order[*span.end()] })
            .collect()
    }

    pub(crate) fn span(&self, range: &FrameRange) -> RangeInclusive<usize> {
        let [from, to] = [range.from, range.to].map(|end| self.frames.iter().take_while(|frame| frame.id != end).count());
        from..=to
    }

    pub(crate) fn pixels_mut(&mut self, index: CelPosition) -> &mut [u8] {
        &mut self.frames[index.frame].cels[index.layer].pixels
    }

    pub(crate) fn cels_using(&self, color: u8) -> impl Iterator<Item = CelPosition> {
        let cels = self.frames.iter().enumerate().flat_map(|(frame, Frame { cels, .. })| cels.iter().enumerate().map(move |(layer, cel)| (frame, layer, cel)));
        cels.filter(move |(.., cel)| cel.pixels.contains(&color)).map(|(frame, layer, _)| CelPosition { frame, layer })
    }

    pub(crate) fn visible_cels(&self, frame: usize) -> Result<impl DoubleEndedIterator<Item = (usize, &[u8])>, EditorError> {
        let frame = self.frames.get(frame).ok_or(EditorError::InvalidReference)?;
        Ok(self.layers.iter().zip(&frame.cels).enumerate().filter(|(_, (layer, _))| layer.visible).map(|(i, (_, cel))| (i, cel.pixels.as_slice())))
    }
}

impl LayerStack for Image {
    type Contents = Vec<Cel>;

    fn layers(&self) -> &[Layer] {
        &self.layers
    }

    fn layer_mut(&mut self, index: usize) -> &mut Layer {
        &mut self.layers[index]
    }

    fn blank_layer(&self, id: Option<LayerId>, name: Option<&str>) -> Result<(Layer, Vec<Cel>), EditorError> {
        let layer = Layer::new(id, name, &self.layers)?;
        let cel = Cel { layer_id: layer.id, pixels: vec![0; self.pixel_count()] };
        Ok((layer, vec![cel; self.frames.len()]))
    }

    fn layer_payload(&self, layer: &Layer) -> usize {
        layer.name.len() + self.frames.len() * self.pixel_count() + (self.frames.len() - 1) * size_of::<Cel>()
    }

    fn insert(&mut self, index: usize, (layer, cels): (Layer, Vec<Cel>)) {
        self.layers.insert(index, layer);
        for (frame, cel) in self.frames.iter_mut().zip(cels) {
            frame.cels.insert(index, cel);
        }
    }

    fn remove(&mut self, index: usize) -> (Layer, Vec<Cel>) {
        (self.layers.remove(index), self.frames.iter_mut().map(|frame| frame.cels.remove(index)).collect())
    }
}

pub(crate) trait LayerStack {
    type Contents;

    fn layers(&self) -> &[Layer];
    fn layer_mut(&mut self, index: usize) -> &mut Layer;
    fn blank_layer(&self, id: Option<LayerId>, name: Option<&str>) -> Result<(Layer, Self::Contents), EditorError>;
    fn layer_payload(&self, layer: &Layer) -> usize;
    fn insert(&mut self, index: usize, layer: (Layer, Self::Contents));
    fn remove(&mut self, index: usize) -> (Layer, Self::Contents);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

impl Layer {
    pub(crate) fn require_unlocked(&self) -> Result<(), EditorError> {
        if self.locked {
            return Err(EditorError::LayerLocked);
        }
        Ok(())
    }

    pub(crate) fn validate_name(name: &str) -> Result<(), EditorError> {
        check_name_size(name)?;
        if name.trim().is_empty() {
            return Err(EditorError::InvalidLayerName);
        }
        Ok(())
    }

    fn new(id: Option<LayerId>, name: Option<&str>, others: &[Self]) -> Result<Self, EditorError> {
        let name = match name {
            Some(name) => {
                Self::validate_name(name)?;
                name.to_owned()
            }
            None => {
                let mut number = others.len() + 1;
                while others.iter().any(|other| other.name == format!("Layer {number}")) {
                    number += 1;
                }
                format!("Layer {number}")
            }
        };
        Ok(Self { id: id.unwrap_or_else(|| LayerId(Uuid::new_v4())), name, visible: true, locked: false })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Frame {
    pub(crate) id: FrameId,
    pub(crate) duration_ms: u32,
    #[serde(deserialize_with = "json::entries::<{ LIMITS.layers }, _, _>")]
    cels: Vec<Cel>,
}

impl Frame {
    pub(crate) fn blank(id: FrameId, layers: &[Layer], pixel_count: usize) -> Self {
        let cels = layers.iter().map(|layer| Cel { layer_id: layer.id, pixels: vec![0; pixel_count] }).collect();
        Self { id, duration_ms: DEFAULT_DURATION_MS, cels }
    }

    pub(crate) fn validate_duration(duration_ms: u32) -> Result<(), EditorError> {
        if !LIMITS.duration_ms.contains(&duration_ms) {
            return Err(EditorError::InvalidInput);
        }
        Ok(())
    }

    pub(crate) fn payload(&self) -> usize {
        self.cels.iter().map(|cel| size_of::<Cel>() + cel.pixels.len()).sum()
    }

    pub(crate) fn flipped_x(&self, width: usize) -> Self {
        let mut flipped = self.clone();
        for cel in &mut flipped.cels {
            cel.pixels.chunks_exact_mut(width).for_each(<[u8]>::reverse);
        }
        flipped
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameRange {
    pub name: String,
    pub from: FrameId,
    pub to: FrameId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cel {
    layer_id: LayerId,
    #[serde(with = "json::pixels")]
    pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProjectId(Uuid);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schemars", schemars(description = "Image ID from get_project. Required for multiple images."))]
pub struct ImageId(pub(crate) Uuid);
/// Layer ID from get_project, a UUID such as 7c9e6679-7425-40de-944b-e07fc1f90ae7
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct LayerId(pub(crate) Uuid);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schemars", schemars(description = "Frame ID from get_project. Required for multiple frames."))]
pub struct FrameId(Uuid);

impl FrameId {
    pub(crate) fn random() -> Self {
        Self(Uuid::new_v4())
    }
}

macro_rules! written_as_uuid {
    ($($id:ty),+) => {$(
        impl std::fmt::Display for $id {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }

        impl std::str::FromStr for $id {
            type Err = uuid::Error;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                text.parse().map(Self)
            }
        }
    )+};
}

written_as_uuid!(ImageId, FrameId, TilemapId);

pub(crate) fn palette_entry(colors: &[[u8; 4]], index: u8) -> Result<[u8; 4], EditorError> {
    colors.get(usize::from(index)).copied().ok_or(EditorError::IndexOutsidePalette)
}

pub(crate) fn pixel_count(width: u32, height: u32) -> Result<usize, EditorError> {
    check_sides(width, height, LIMITS.side_px)?;
    Ok((width * height) as usize)
}

fn check_sides(width: u32, height: u32, limit: u32) -> Result<(), EditorError> {
    if width > limit || height > limit {
        return Err(EditorError::ResourceLimit);
    }
    if width == 0 || height == 0 {
        return Err(EditorError::InvalidDimensions);
    }
    Ok(())
}

pub(crate) fn validate_pixels(width: u32, height: u32, pixels: &[u8]) -> Result<(), EditorError> {
    if pixels.len() > LIMITS.pixels {
        return Err(EditorError::ResourceLimit);
    }
    if pixels.is_empty() || pixel_count(width, height)? != pixels.len() {
        return Err(EditorError::InvalidDimensions);
    }
    Ok(())
}

fn validate_palette(colors: &[[u8; 4]]) -> Result<(), EditorError> {
    if colors.len() > LIMITS.palette_entries {
        return Err(EditorError::ResourceLimit);
    }
    if !matches!(colors, [[_, _, _, 0], ..]) {
        return Err(EditorError::InvalidPalette);
    }
    Ok(())
}

fn check_name_size(name: &str) -> Result<(), EditorError> {
    if name.len() > LIMITS.name_bytes {
        return Err(EditorError::NameTooLong);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StructureChange {
    Layer { index: usize, change: Box<LayerChange<Vec<Cel>>> },
    Frame { index: usize, change: FrameChange },
    Range { index: usize, change: RangeChange },
    Color(u8, [u8; 4]),
    ColorPresence(u8, Option<[u8; 4]>),
}

/// The number at which a color came into the palette or left it, by an edit or its undo or redo. The colors before it keep their numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorChange {
    Added(u8),
    Removed(u8),
}

impl ColorChange {
    pub const fn index(self) -> u8 {
        match self {
            Self::Added(index) | Self::Removed(index) => index,
        }
    }

    /// The new number of a color. The removed one gives the number of the color that took its place, which is outside the palette after the last one.
    pub const fn follow(self, color: u8) -> u8 {
        match self {
            Self::Added(index) if color >= index => color.saturating_add(1),
            Self::Removed(index) if color > index => color - 1,
            Self::Added(_) | Self::Removed(_) => color,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LayerChange<C> {
    Visibility,
    Lock,
    Rename(String),
    Move(usize),
    Presence(Option<(Layer, C)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FrameChange {
    Durations(Box<[u32]>),
    Move { to: usize, ends: Box<[RangeEnds]> },
    Presence(Option<Box<Frame>>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RangeEnds {
    range: usize,
    from: FrameId,
    to: FrameId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RangeChange {
    Value(Box<FrameRange>),
    Presence(Option<Box<FrameRange>>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Added {
    LayerId(LayerId),
    FrameId(FrameId),
    ColorIndex(usize),
    #[serde(untagged)]
    Image {
        image_id: ImageId,
        layer_id: LayerId,
        frame_id: FrameId,
    },
    #[serde(untagged)]
    Map {
        map_id: TilemapId,
        layer_id: LayerId,
    },
}

impl StructureChange {
    pub(crate) const fn color_change(&self) -> Option<ColorChange> {
        match self {
            Self::ColorPresence(index, None) => Some(ColorChange::Removed(*index)),
            Self::ColorPresence(index, Some(_)) => Some(ColorChange::Added(*index)),
            Self::Layer { .. } | Self::Frame { .. } | Self::Range { .. } | Self::Color(..) => None,
        }
    }

    pub(crate) fn swap(&mut self, image: &mut Image) -> Option<Added> {
        if let Some(change) = self.color_change() {
            let last = image.palette.len() - usize::from(matches!(change, ColorChange::Removed(_)));
            if usize::from(change.index()) < last {
                for pixel in image.frames.iter_mut().flat_map(|frame| &mut frame.cels).flat_map(|cel| &mut cel.pixels) {
                    *pixel = change.follow(*pixel);
                }
            }
        }
        match self {
            Self::ColorPresence(index, stored) => {
                let index = usize::from(*index);
                if let Some(color) = stored.take() {
                    image.palette.insert(index, color);
                    return Some(Added::ColorIndex(index));
                }
                *stored = Some(image.palette.remove(index));
            }
            Self::Color(index, color) => std::mem::swap(color, &mut image.palette[usize::from(*index)]),
            Self::Layer { index, change } => return change.swap(image, index),
            Self::Frame { index, change } => return change.swap(image, index),
            Self::Range { index, change } => change.swap(&mut image.ranges, *index),
        }
        None
    }
}

impl FrameChange {
    fn swap(&mut self, image: &mut Image, index: &mut usize) -> Option<Added> {
        let frames = &mut image.frames;
        match self {
            Self::Durations(durations_ms) => {
                for (duration_ms, frame) in durations_ms.iter_mut().zip(&mut frames[*index..]) {
                    std::mem::swap(duration_ms, &mut frame.duration_ms);
                }
            }
            Self::Move { to, ends } => {
                let frame = frames.remove(*index);
                frames.insert(*to, frame);
                std::mem::swap(index, to);
                for RangeEnds { range, from, to } in ends {
                    let range = &mut image.ranges[*range];
                    std::mem::swap(from, &mut range.from);
                    std::mem::swap(to, &mut range.to);
                }
            }
            Self::Presence(stored) => {
                if let Some(frame) = stored.take() {
                    let id = frame.id;
                    frames.insert(*index, *frame);
                    return Some(Added::FrameId(id));
                }
                *stored = Some(Box::new(frames.remove(*index)));
            }
        }
        None
    }
}

impl RangeChange {
    fn swap(&mut self, ranges: &mut Vec<FrameRange>, index: usize) {
        match self {
            Self::Value(range) => std::mem::swap(range.as_mut(), &mut ranges[index]),
            Self::Presence(stored) => match stored.take() {
                Some(range) => ranges.insert(index, *range),
                None => *stored = Some(Box::new(ranges.remove(index))),
            },
        }
    }
}

impl<C> LayerChange<C> {
    pub(crate) const fn is_toggle(&self) -> bool {
        matches!(self, Self::Visibility | Self::Lock)
    }

    pub(crate) fn swap(&mut self, stack: &mut impl LayerStack<Contents = C>, index: &mut usize) -> Option<Added> {
        match self {
            Self::Visibility => {
                let layer = stack.layer_mut(*index);
                layer.visible = !layer.visible;
            }
            Self::Lock => {
                let layer = stack.layer_mut(*index);
                layer.locked = !layer.locked;
            }
            Self::Rename(name) => std::mem::swap(name, &mut stack.layer_mut(*index).name),
            Self::Move(to) => {
                let pair = stack.remove(*index);
                stack.insert(*to, pair);
                std::mem::swap(index, to);
            }
            Self::Presence(stored) => {
                if let Some(pair) = stored.take() {
                    let id = pair.0.id;
                    stack.insert(*index, pair);
                    return Some(Added::LayerId(id));
                }
                *stored = Some(stack.remove(*index));
            }
        }
        None
    }
}

#[cfg(test)]
impl Project {
    pub(crate) fn with_image(name: &str, width: u32, height: u32, colors: &[[u8; 4]]) -> Self {
        let mut project = Self::new(name).expect("a valid project");
        project.images.push(Image::new(NewImage { name: "Image 1", width, height, colors, id: None, layer: None, frame: None }).expect("a valid image"));
        project
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Direction, Edit, Editor, LayerEdit};

    const COLORS: [[u8; 4]; 3] = [[1, 2, 3, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];

    fn new_image(width: u32, height: u32, colors: &[[u8; 4]]) -> Result<Image, EditorError> {
        Image::new(NewImage { name: "Image 1", width, height, colors, id: None, layer: None, frame: None })
    }

    #[test]
    fn req_001_creating_a_project_makes_an_empty_project_with_no_images() {
        let project = Project::new("Star").expect("a valid project");
        assert_eq!(project.name(), "Star", "the project keeps its name");
        assert!(project.images().is_empty(), "a new project starts with no images");
        assert!(project.maps().is_empty(), "a new project starts with no maps");
        assert_eq!(Project::new(&"a".repeat(301)), Err(EditorError::NameTooLong), "the name limit applies");
    }

    #[test]
    fn creating_an_oversized_image_is_rejected_before_allocating_pixels() {
        for (width, height) in [(1025, 1), (1, 1025), (65536, 65536), (u32::MAX, u32::MAX)] {
            assert_eq!(new_image(width, height, &COLORS), Err(EditorError::ResourceLimit), "{width} by {height} exceeds the image limit");
        }
        let largest = new_image(1024, 1024, &COLORS).expect("the maximum dimensions are inclusive");
        assert_eq!(largest.pixels(CelPosition::FIRST).expect("first layer").len(), 1024 * 1024, "the entire image fits at the limit");
    }

    #[test]
    fn an_empty_image_requires_positive_width_and_height() {
        for (width, height) in [(0, 1), (1, 0), (0, 0)] {
            assert_eq!(new_image(width, height, &COLORS), Err(EditorError::InvalidDimensions), "{width} by {height} has no pixels");
        }
    }

    #[test]
    fn creating_an_image_requires_one_to_256_palette_entries() {
        for (count, error) in [(0, EditorError::InvalidPalette), (257, EditorError::ResourceLimit)] {
            assert_eq!(new_image(1, 1, &vec![[0; 4]; count]), Err(error), "{count} colors are outside the allowed range");
        }
        for count in [1, 256] {
            let image = new_image(1, 1, &vec![[0; 4]; count]).expect("a valid palette length");
            assert_eq!(image.colors().len(), count, "both palette limits are inclusive");
        }
    }

    #[test]
    fn creating_an_image_rejects_a_nontransparent_palette_entry_zero() {
        for alpha in [1, 128, 255] {
            let colors = [[0, 0, 0, alpha], [0; 4]];
            assert_eq!(new_image(1, 1, &colors), Err(EditorError::InvalidPalette), "alpha {alpha} is not transparent");
        }
    }

    #[test]
    fn creating_an_image_makes_an_empty_image_of_the_requested_size_and_palette() {
        let image = new_image(3, 2, &COLORS).expect("a valid image");

        assert_eq!(image.name(), "Image 1", "the image keeps its name");
        assert_eq!((image.width(), image.height()), (3, 2), "the requested dimensions");
        assert_eq!(image.colors(), COLORS, "all supplied RGBA values are preserved");
        assert_eq!(image.pixels(CelPosition::FIRST).expect("first layer"), [0; 6], "the entire image is transparent");
        assert_eq!(image.frames[0].cels[0].layer_id, image.layers[0].id, "the cel belongs to the image layer");
    }

    fn two_frames(side: u32, layers: usize) -> Project {
        let mut project = Project::new("Walk").expect("project");
        project.images.push(new_image(side, side, &COLORS).expect("image"));
        let image = &mut project.images[0];
        for i in 1..layers {
            image.insert(i, image.blank_layer(None, None).expect("a layer"));
        }
        let mut second = image.frames[0].clone();
        second.id = FrameId(Uuid::new_v4());
        image.frames.push(second);
        for (frame, colors) in image.frames.iter_mut().zip([[1, 2, 1], [2, 1, 2]]) {
            for (cel, color) in frame.cels.iter_mut().zip(colors) {
                cel.pixels.fill(color);
            }
        }
        project
    }

    #[test]
    fn req_017_layer_edits_and_history_keep_cels_with_their_layers_in_every_frame() {
        for (edit, expected) in [
            (LayerEdit::AddAbove { id: None, name: None }, [&[1, 0, 2][..], &[2, 0, 1][..]]),
            (LayerEdit::Delete, [&[2][..], &[1][..]]),
            (LayerEdit::Reorder(1), [&[2, 1][..], &[1, 2][..]]),
        ] {
            let mut editor = Editor::new(two_frames(1, 2));
            let check = |editor: &Editor, pixels: [&[u8]; 2]| {
                let image = &editor.project().images[0];
                assert_eq!(image.frames.len(), pixels.len());
                for (frame, expected) in image.frames.iter().zip(pixels) {
                    assert_eq!(frame.cels.iter().map(|cel| cel.pixels[0]).collect::<Vec<_>>(), expected);
                    assert!(frame.cels.iter().map(|cel| cel.layer_id).eq(image.layers.iter().map(|layer| layer.id)));
                }
            };
            editor.apply(0, Edit::Layer(0, edit)).expect("edit");
            check(&editor, expected);
            assert_eq!(editor.step(Direction::Undo).expect("undo").2, None, "no single frame changed");
            check(&editor, [&[1, 2], &[2, 1]]);
            editor.step(Direction::Redo).expect("redo");
            check(&editor, expected);
        }
    }

    #[test]
    fn req_006_an_oversized_layer_is_rejected_and_restores_pixels_in_every_frame() {
        let before = two_frames(LIMITS.side_px, 3);
        let mut editor = Editor::new(before.clone());
        let state = editor.change_set();
        assert_eq!(editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })), Err(EditorError::ResourceLimit));
        assert_eq!(editor.project(), &before);
        assert_eq!(editor.change_set(), state);
    }

    #[test]
    fn req_017_get_pixels_resolves_the_requested_frame() {
        let editor = Editor::new(two_frames(1, 1));
        let project = editor.project();
        let read = |frame: Option<FrameId>| {
            let mut request = serde_json::json!({"op":"get_pixels","layer":project.images[0].layers()[0].id,"x":0,"y":0,"width":1,"height":1});
            if let Some(id) = frame {
                request["frame"] = serde_json::json!(id);
            }
            editor.read(serde_json::from_value(request).expect("get_pixels")).map(|value| serde_json::to_value(value).expect("rows")["rows"].clone())
        };
        assert_eq!(read(Some(project.images[0].frames[1].id)), Ok(serde_json::json!(["02"])));
        let missing = read(None).expect_err("ambiguous");
        assert_eq!(missing.error, EditorError::InvalidInput);
        assert!(missing.message.contains("get_project"));
        let unknown = FrameId(Uuid::nil());
        let invalid = read(Some(unknown)).expect_err("unknown");
        assert_eq!(invalid.error, EditorError::InvalidReference);
        assert!(invalid.message.contains(&unknown.0.to_string()) && invalid.message.contains("get_project"));
    }

    #[test]
    fn req_017_edits_and_history_target_only_the_requested_cel() {
        let mut editor = Editor::new(two_frames(2, 1));
        let layer = editor.project().images[0].layers()[0].id;
        let [first, second] = [0, 1].map(|i| editor.project().images[0].frames[i].id);
        let set = |editor: &mut Editor, frame, row| {
            let request = serde_json::json!({"op":"set_pixels","frame":frame,"layer":layer,"x":0,"y":0,"rows":[row]});
            serde_json::from_value::<crate::Operation>(request).expect("set_pixels").apply(editor)
        };
        let pixels = |editor: &Editor| [0, 1].map(|frame| editor.project().images[0].pixels(CelPosition { frame, layer: 0 }).expect("cel").to_vec());
        set(&mut editor, Some(second), "00..").expect("paint second");
        assert_eq!(pixels(&editor), [[1, 1, 1, 1], [0, 2, 2, 2]]);
        set(&mut editor, Some(first), "..02").expect("paint first");
        editor.step(Direction::Undo).expect("undo first");
        let before = editor.project().clone();
        let state = editor.change_set();
        for (frame, error) in [(None, EditorError::InvalidInput), (Some(FrameId(Uuid::nil())), EditorError::InvalidReference)] {
            assert_eq!(set(&mut editor, frame, "0000").expect_err("refused").error, error);
            assert_eq!(editor.project(), &before);
            assert_eq!(editor.change_set(), state);
        }
        assert_eq!(editor.step(Direction::Undo).expect("undo second").2, Some(1));
        assert_eq!(pixels(&editor), [[1, 1, 1, 1], [2, 2, 2, 2]]);
        assert_eq!(editor.step(Direction::Redo).expect("redo second").2, Some(1));
        assert_eq!(pixels(&editor), [[1, 1, 1, 1], [0, 2, 2, 2]]);
        editor.step(Direction::Redo).expect("redo first");
        assert_eq!(pixels(&editor), [[1, 2, 1, 1], [0, 2, 2, 2]]);
    }

    #[test]
    fn req_017_copy_region_moves_pixels_within_one_frame() {
        let mut project = two_frames(2, 1);
        project.images[0].frames[1].cels[0].pixels[1] = 0;
        let request = serde_json::json!({
            "op":"copy_region","frame":project.images[0].frames[1].id,"layer":project.images[0].layers()[0].id,
            "x":0,"y":0,"width":1,"height":1,"to":[1,0],"erase_source":true
        });
        let mut editor = Editor::new(project);
        serde_json::from_value::<crate::Operation>(request).expect("copy_region").apply(&mut editor).expect("move");
        assert_eq!(editor.project().images[0].frames[0].cels[0].pixels, [1, 1, 1, 1]);
        assert_eq!(editor.project().images[0].frames[1].cels[0].pixels, [0, 2, 2, 2]);
    }

    #[test]
    fn req_017_a_preview_only_overlays_its_frame_and_reads_stay_committed() {
        let mut editor = Editor::new(two_frames(1, 1));
        let frame = editor.project().images[0].frames[1].id;
        let preview = |editor: &Editor| {
            let request = serde_json::json!({"op":"preview_image","frame":frame,"scale":1});
            let crate::Reading::Image { png, .. } = editor.read(serde_json::from_value(request).expect("preview_image")).expect("image") else { panic!("PNG") };
            png
        };
        let before = preview(&editor);
        let png = editor.project().images[0].to_png(1).expect("second frame");
        assert_ne!(png, editor.project().images[0].to_png(0).expect("first frame"));
        editor.begin(0, CelPosition { frame: 1, layer: 0 }, crate::Tool::Pencil, (0, 0), 0).expect("preview");
        assert_eq!(editor.rgba(0, 0, editor.project().images[0].rect()), Ok(COLORS[1].to_vec()));
        assert_eq!(editor.rgba(0, 1, editor.project().images[0].rect()), Ok(COLORS[0].to_vec()));
        assert_eq!(editor.project().images[0].pick(1, (0, 0)), Ok(2));
        assert_eq!(preview(&editor), before);
        assert_eq!(editor.project().images[0].to_png(1).expect("committed"), png);
        assert_eq!(editor.project().images[0].pixels(CelPosition { frame: 1, layer: 0 }), Some(&[2][..]));
        editor.commit().expect("commit");
        assert_ne!(preview(&editor), before);
        assert_ne!(editor.project().images[0].to_png(1).expect("after commit"), png);
    }
}
