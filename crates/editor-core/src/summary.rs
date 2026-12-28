use serde::Serialize;

use crate::{
    ChangeSet, Editor, FrameId, Image, ImageId, Layer, Rect, Tilemap, TilemapId, Tileset,
    model::{FrameRange, json::colors},
};

#[derive(Debug, Serialize)]
pub struct ProjectSummary {
    name: String,
    images: Vec<ImageSummary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    maps: Vec<MapSummary>,
}

/// The layers run from the bottom up.
#[derive(Debug, Serialize)]
struct ImageSummary {
    id: ImageId,
    name: String,
    width: u32,
    height: u32,
    #[serde(serialize_with = "colors::serialize")]
    palette: Vec<[u8; 4]>,
    layers: Vec<Layer>,
    frames: Vec<FrameSummary>,
    ranges: Vec<FrameRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tiles: Option<TilesSummary>,
}

impl From<&Image> for ImageSummary {
    fn from(image: &Image) -> Self {
        Self {
            id: image.id(),
            name: image.name().to_owned(),
            width: image.width(),
            height: image.height(),
            palette: image.colors().to_vec(),
            layers: image.layers().to_vec(),
            frames: image.frames.iter().map(|frame| FrameSummary { id: frame.id, duration_ms: frame.duration_ms }).collect(),
            ranges: image.ranges().to_vec(),
            tiles: image.tiles().map(|Tileset { first, width, height }| {
                let [columns, rows] = [image.width() / width, image.height() / height];
                TilesSummary { first, columns, count: columns * rows, tile_size: (width, height) }
            }),
        }
    }
}

/// The numbers of the tiles run from `first` row by row. A tile is measured in pixels.
#[derive(Debug, Serialize)]
struct TilesSummary {
    first: u32,
    columns: u32,
    count: u32,
    tile_size: (u32, u32),
}

/// The size is in tiles. The layers run from the bottom up.
#[derive(Debug, Serialize)]
struct MapSummary {
    id: TilemapId,
    name: String,
    width: u32,
    height: u32,
    tile_size: (u32, u32),
    layers: Vec<Layer>,
}

impl From<&Tilemap> for MapSummary {
    fn from(map: &Tilemap) -> Self {
        let Rect { width, height, .. } = map.rect();
        Self { id: map.id(), name: map.name().to_owned(), width, height, tile_size: map.tile_size(), layers: map.layers().to_vec() }
    }
}

#[derive(Debug, Serialize)]
struct FrameSummary {
    id: FrameId,
    duration_ms: u32,
}

/// What a caller needs to know after every step: the revision to send next and which way the history can go.
#[derive(Debug, Serialize)]
pub struct EditorState {
    revision: String,
    can_undo: bool,
    can_redo: bool,
}

impl Editor {
    pub fn state(&self) -> EditorState {
        let ChangeSet { can_undo, can_redo, .. } = self.change_set();
        EditorState { revision: self.revision_token(), can_undo, can_redo }
    }

    pub fn summary(&self) -> ProjectSummary {
        let project = self.project();
        ProjectSummary {
            name: project.name().to_owned(),
            images: project.images().iter().map(ImageSummary::from).collect(),
            maps: project.maps().iter().map(MapSummary::from).collect(),
        }
    }
}
