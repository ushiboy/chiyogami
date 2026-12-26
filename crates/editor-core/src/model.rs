pub(crate) mod json;

use serde::{Deserialize, Serialize};

const SIDE_PX: u32 = 1024;
pub(crate) const LIMITS: Limits = Limits {
    side_px: SIDE_PX,
    preview_side_px: 1024,
    pixels: (SIDE_PX * SIDE_PX) as usize,
    palette_entries: 256,
    layers: 16,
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
    id: ProjectId,
    name: String,
    palette: Palette,
    image: Image,
}

impl Project {
    pub fn new(name: &str, width: u32, height: u32, colors: &[[u8; 4]]) -> Result<Self, EditorError> {
        let count = pixel_count(width, height)?;
        validate_project(name, colors)?;
        let palette = Palette { id: PaletteId("palette-1".into()), colors: colors.to_vec() };
        let (layer, cel) = Layer::blank(1, count);
        let frame = Frame { id: FrameId("frame-1".into()), cels: vec![cel] };
        let image = Image { id: ImageId("image-1".into()), width, height, palette_id: palette.id.clone(), layers: vec![layer], frame };
        Ok(Self { id: ProjectId("project-1".into()), name: name.to_owned(), palette, image })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn width(&self) -> u32 {
        self.image.width
    }

    pub const fn height(&self) -> u32 {
        self.image.height
    }

    pub fn colors(&self) -> &[[u8; 4]] {
        &self.palette.colors
    }

    pub(crate) fn pixel_count(&self) -> usize {
        (self.width() * self.height()) as usize
    }

    pub fn layers(&self) -> &[Layer] {
        &self.image.layers
    }

    pub fn pixels(&self, index: usize) -> Option<&[u8]> {
        self.image.frame.cels.get(index).map(|cel| cel.pixels.as_slice())
    }

    pub(crate) fn pixel(&self, index: usize, point: (u32, u32)) -> Option<u8> {
        let pixels = self.pixels(index)?;
        self.contains(point).then(|| pixels[self.position(point) as usize])
    }

    pub(crate) fn visible_cels(&self) -> impl DoubleEndedIterator<Item = (usize, &[u8])> {
        self.image.layers.iter().zip(&self.image.frame.cels).enumerate().filter(|(_, (layer, _))| layer.visible).map(|(i, (_, cel))| (i, cel.pixels.as_slice()))
    }

    fn remove(&mut self, index: usize) -> (Layer, Cel) {
        (self.image.layers.remove(index), self.image.frame.cels.remove(index))
    }

    fn insert(&mut self, index: usize, (layer, cel): (Layer, Cel)) {
        self.image.layers.insert(index, layer);
        self.image.frame.cels.insert(index, cel);
    }

    pub(crate) fn contains(&self, (x, y): (u32, u32)) -> bool {
        x < self.width() && y < self.height()
    }

    pub(crate) fn position(&self, (x, y): (u32, u32)) -> u32 {
        y * self.width() + x
    }

    pub(crate) fn pixels_mut(&mut self, index: usize) -> &mut [u8] {
        &mut self.image.frame.cels[index].pixels
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum EditorError {
    LayerLocked,
    LayerHidden,
    InvalidLayerName,
    NameTooLong,
    LastLayer,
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
            Self::InvalidLayerName => "a layer name needs non-whitespace text",
            Self::NameTooLong => return write!(f, "the name is too long (at most {} UTF-8 bytes)", LIMITS.name_bytes),
            Self::LastLayer => "the last layer cannot be removed",
            Self::InvalidDimensions => "width and height must be positive and pixels must fill rows of the given width",
            Self::InvalidJson => "the project JSON is invalid",
            Self::InvalidReference => "a project reference is invalid",
            Self::UnsupportedFormat => "the project format is unsupported",
            Self::InvalidPalette => "a palette needs at least one entry and its transparent first entry is fixed in a project",
            Self::IndexOutsidePalette => "a pixel's index is outside the palette",
            Self::OutsideImage => "a coordinate is outside the image",
            Self::PreviewActive => "commit or cancel the current preview first",
            Self::HistoryEmpty => "there is no edit to undo or redo in that direction",
            Self::RevisionConflict => "the project is not at that revision; read it again before editing",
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
    side_px: u32,
    pub(crate) preview_side_px: u32,
    pub(crate) pixels: usize,
    pub(crate) palette_entries: usize,
    pub(crate) layers: usize,
    pub(crate) batch_commands: usize,
    pub(crate) batch_pixel_visits: usize,
    pub(crate) history_bytes: usize,
    pub(crate) history_batch_overhead_bytes: usize,
    name_bytes: usize,
    json_bytes: usize,
    pub(crate) png_bytes: usize,
    pub(crate) png_decoder_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Palette {
    id: PaletteId,
    #[serde(with = "json::colors")]
    colors: Vec<[u8; 4]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    id: ImageId,
    width: u32,
    height: u32,
    palette_id: PaletteId,
    #[serde(deserialize_with = "json::layer_entries")]
    layers: Vec<Layer>,
    #[serde(rename = "frames", with = "json::one")]
    frame: Frame,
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
    pub(crate) fn blank(number: usize, count: usize) -> (Self, Cel) {
        let id = LayerId::numbered(number);
        let cel = Cel { layer_id: id.clone(), pixels: vec![0; count] };
        (Self { id, name: format!("Layer {number}"), visible: true, locked: false }, cel)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    id: FrameId,
    #[serde(deserialize_with = "json::layer_entries")]
    cels: Vec<Cel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cel {
    layer_id: LayerId,
    #[serde(with = "json::pixels")]
    pixels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectId(String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PaletteId(String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ImageId(String);
/// Layer ID from get_project, such as layer-1
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct LayerId(pub(crate) String);
impl LayerId {
    pub(crate) fn numbered(number: usize) -> Self {
        Self(format!("layer-{number}"))
    }
    pub(crate) fn number(&self) -> Option<usize> {
        let number = self.0.strip_prefix("layer-")?.parse().ok()?;
        (Self::numbered(number) == *self).then_some(number)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FrameId(String);

pub(crate) fn palette_entry(colors: &[[u8; 4]], index: u8) -> Result<[u8; 4], EditorError> {
    colors.get(usize::from(index)).copied().ok_or(EditorError::IndexOutsidePalette)
}

pub(crate) fn pixel_count(width: u32, height: u32) -> Result<usize, EditorError> {
    if width > LIMITS.side_px || height > LIMITS.side_px {
        return Err(EditorError::ResourceLimit);
    }
    if width == 0 || height == 0 {
        return Err(EditorError::InvalidDimensions);
    }
    Ok((width * height) as usize)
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
    if colors.is_empty() {
        return Err(EditorError::InvalidPalette);
    }
    Ok(())
}

fn validate_project(name: &str, colors: &[[u8; 4]]) -> Result<(), EditorError> {
    check_name_size(name)?;
    validate_palette(colors)?;
    if colors[0][3] != 0 {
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
    Layer { index: usize, change: Box<LayerChange>, payload: usize },
    Color(u8, [u8; 4]),
    Append(Option<[u8; 4]>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LayerChange {
    Visibility,
    Lock,
    Rename(String),
    Move(usize),
    Presence(Option<(Layer, Cel)>),
}

impl StructureChange {
    pub(crate) fn swap(&mut self, project: &mut Project) {
        match self {
            Self::Append(entry) => {
                if let Some(color) = entry.take() {
                    project.palette.colors.push(color);
                } else {
                    *entry = project.palette.colors.pop();
                }
            }
            Self::Color(index, color) => std::mem::swap(color, &mut project.palette.colors[usize::from(*index)]),
            Self::Layer { index, change, .. } => change.swap(project, index),
        }
    }
}

impl LayerChange {
    fn swap(&mut self, project: &mut Project, index: &mut usize) {
        match self {
            Self::Visibility => {
                let layer = &mut project.image.layers[*index];
                layer.visible = !layer.visible;
            }
            Self::Lock => {
                let layer = &mut project.image.layers[*index];
                layer.locked = !layer.locked;
            }
            Self::Rename(name) => std::mem::swap(name, &mut project.image.layers[*index].name),
            Self::Move(to) => {
                let pair = project.remove(*index);
                project.insert(*to, pair);
                std::mem::swap(index, to);
            }
            Self::Presence(stored) => {
                if let Some(pair) = stored.take() {
                    project.insert(*index, pair);
                } else {
                    *stored = Some(project.remove(*index));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: [[u8; 4]; 3] = [[1, 2, 3, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];

    #[test]
    fn creating_an_oversized_image_is_rejected_before_allocating_pixels() {
        for (width, height) in [(1025, 1), (1, 1025), (65536, 65536), (u32::MAX, u32::MAX)] {
            assert_eq!(Project::new("Star", width, height, &COLORS), Err(EditorError::ResourceLimit), "{width} by {height} exceeds the image limit");
        }
        let largest = Project::new("Star", 1024, 1024, &COLORS).expect("the maximum dimensions are inclusive");
        assert_eq!(largest.pixels(0).expect("first layer").len(), 1024 * 1024, "the entire image fits at the limit");
    }

    #[test]
    fn an_empty_image_requires_positive_width_and_height() {
        for (width, height) in [(0, 1), (1, 0), (0, 0)] {
            assert_eq!(Project::new("Star", width, height, &COLORS), Err(EditorError::InvalidDimensions), "{width} by {height} has no pixels");
        }
    }

    #[test]
    fn creating_a_project_requires_one_to_256_palette_entries() {
        for (count, error) in [(0, EditorError::InvalidPalette), (257, EditorError::ResourceLimit)] {
            assert_eq!(Project::new("Star", 1, 1, &vec![[0; 4]; count]), Err(error), "{count} colors are outside the allowed range");
        }
        for count in [1, 256] {
            let project = Project::new("Star", 1, 1, &vec![[0; 4]; count]).expect("a valid palette length");
            assert_eq!(project.colors().len(), count, "both palette limits are inclusive");
        }
    }

    #[test]
    fn creating_a_project_rejects_a_nontransparent_palette_entry_zero() {
        for alpha in [1, 128, 255] {
            let colors = [[0, 0, 0, alpha], [0; 4]];
            assert_eq!(Project::new("Star", 1, 1, &colors), Err(EditorError::InvalidPalette), "alpha {alpha} is not transparent");
        }
    }

    #[test]
    fn creating_a_project_makes_an_empty_image_of_the_requested_size_and_palette() {
        let project = Project::new("Star", 3, 2, &COLORS).expect("a valid project");
        let image = &project.image;

        assert_eq!(project.name, "Star", "the project keeps its name");
        assert_eq!((project.width(), project.height()), (3, 2), "the requested dimensions");
        assert_eq!(project.colors(), COLORS, "all supplied RGBA values are preserved");
        assert_eq!(project.pixels(0).expect("first layer"), [0; 6], "the entire image is transparent");
        assert_eq!(image.palette_id, project.palette.id, "the image refers to the project palette");
        assert_eq!(image.frame.cels[0].layer_id, image.layers[0].id, "the cel belongs to the image layer");
    }
}
