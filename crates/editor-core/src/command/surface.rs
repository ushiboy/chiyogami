use serde::Serialize;

use super::{
    Block, Rect,
    preview::{Overlay, Preview},
};
use crate::{
    CelPosition, EditorError, ImageId, Layer, Project, TilemapId,
    history::{Changes, Record},
    model::palette_entry,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum TargetId {
    #[serde(rename = "image_id")]
    Image(ImageId),
    #[serde(rename = "map_id")]
    Map(TilemapId),
}

/// The position of an image or of a map in the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Image(usize),
    Map(usize),
}

impl Target {
    pub fn id(self, project: &Project) -> TargetId {
        match self {
            Self::Image(index) => TargetId::Image(project.images[index].id()),
            Self::Map(index) => TargetId::Map(project.maps[index].id()),
        }
    }

    pub(crate) fn rect(self, project: &Project) -> Rect {
        match self {
            Self::Image(index) => project.images[index].rect(),
            Self::Map(index) => project.maps[index].rect(),
        }
    }

    /// From the bottom up.
    pub fn layers(self, project: &Project) -> &[Layer] {
        match self {
            Self::Image(index) => project.images[index].layers(),
            Self::Map(index) => project.maps[index].layers(),
        }
    }

    pub(crate) const fn kind_and_unit(self) -> (&'static str, &'static str) {
        match self {
            Self::Image(_) => ("image", "pixels"),
            Self::Map(_) => ("map", "tiles"),
        }
    }
}

pub(crate) trait Surface: Copy {
    type Value: Copy + Default + Eq;
    const RECORD: fn(Self, Changes<Self::Value>) -> Record;
    const PREVIEW: fn(Overlay<Self>) -> Preview;

    fn target(self) -> Target;
    fn layer(self, project: &Project) -> Option<(&Layer, &[Self::Value])>;
    fn values_mut(self, project: &mut Project) -> &mut [Self::Value];
    fn checker(self, project: &Project) -> Result<impl Fn(Self::Value) -> Result<(), EditorError>, EditorError>;
    fn json_bytes(value: Self::Value) -> usize;

    fn copy(self, project: &Project, rect: Rect) -> Result<Block<Self::Value>, EditorError> {
        let (_, values) = self.layer(project).ok_or(EditorError::InvalidReference)?;
        let whole = self.target().rect(project);
        rect.area(whole)?;
        Block::new(rect.width, rect.positions(whole).map(|position| values[position as usize]).collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ImageCel {
    pub(crate) image_index: usize,
    pub(crate) cel: CelPosition,
}

impl Surface for ImageCel {
    type Value = u8;
    const RECORD: fn(Self, Changes<u8>) -> Record = Record::Pixels;
    const PREVIEW: fn(Overlay<Self>) -> Preview = Preview::Pixels;

    fn target(self) -> Target {
        Target::Image(self.image_index)
    }

    fn layer(self, project: &Project) -> Option<(&Layer, &[u8])> {
        let image = &project.images[self.image_index];
        Some((image.layers().get(self.cel.layer)?, image.pixels(self.cel)?))
    }

    fn values_mut(self, project: &mut Project) -> &mut [u8] {
        project.images[self.image_index].pixels_mut(self.cel)
    }

    fn checker(self, project: &Project) -> Result<impl Fn(u8) -> Result<(), EditorError>, EditorError> {
        let colors = project.images[self.image_index].colors();
        Ok(|color| palette_entry(colors, color).map(|_| ()))
    }

    fn json_bytes(_: u8) -> usize {
        "00".len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MapLayer {
    pub(crate) map_index: usize,
    pub(crate) layer: usize,
}

impl Surface for MapLayer {
    type Value = u32;
    const RECORD: fn(Self, Changes<u32>) -> Record = Record::Cells;
    const PREVIEW: fn(Overlay<Self>) -> Preview = Preview::Cells;

    fn target(self) -> Target {
        Target::Map(self.map_index)
    }

    fn layer(self, project: &Project) -> Option<(&Layer, &[u32])> {
        let map = &project.maps[self.map_index];
        Some((map.layers().get(self.layer)?, map.cells(self.layer)?))
    }

    fn values_mut(self, project: &mut Project) -> &mut [u32] {
        project.maps[self.map_index].cells_mut(self.layer)
    }

    fn checker(self, project: &Project) -> Result<impl Fn(u32) -> Result<(), EditorError>, EditorError> {
        project.maps[self.map_index].tile_checker(&project.images)
    }

    fn json_bytes(tile: u32) -> usize {
        tile.checked_ilog10().map_or(1, |tens| tens as usize + 1)
    }
}
