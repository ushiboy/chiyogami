use std::ops::Range;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{EditorError, Image, LIMITS, Layer, LayerId, Project, check_sides, json};

/// The layers run from the bottom up. The size is in tiles, and a tile is measured in pixels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tilemap {
    pub(super) id: TilemapId,
    pub(crate) name: String,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) tile_width: u32,
    pub(super) tile_height: u32,
    #[serde(deserialize_with = "json::entries::<{ LIMITS.layers }, _, _>")]
    pub(super) layers: Vec<Layer>,
    #[serde(deserialize_with = "json::entries::<{ LIMITS.layers }, _, _>")]
    pub(super) cells: Vec<LayerCells>,
}

impl Tilemap {
    pub(crate) fn new(NewMap { name, width, height, tile_size: (tile_width, tile_height), id, layer }: NewMap<'_>) -> Result<Self, EditorError> {
        check_sides(width, height, LIMITS.map_side_tiles)?;
        check_sides(tile_width, tile_height, LIMITS.side_px)?;
        Layer::validate_name(name)?;
        let id = id.unwrap_or_else(|| TilemapId(Uuid::new_v4()));
        let layer = Layer::new(layer, &[]);
        let cells = vec![LayerCells { layer_id: layer.id, rows: vec![vec![0; width as usize]; height as usize] }];
        Ok(Self { id, name: name.to_owned(), width, height, tile_width, tile_height, layers: vec![layer], cells })
    }

    pub const fn id(&self) -> TilemapId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub(crate) fn uses(&self, numbers: &Range<u32>) -> impl Iterator<Item = TileUse<'_>> {
        self.layers.iter().zip(&self.cells).filter_map(|(layer, cells)| {
            let rows = (0..).zip(&cells.rows);
            let mut used = rows.flat_map(|(y, row)| (0..).zip(row).filter(|(_, tile)| numbers.contains(tile)).map(move |(x, _)| (x, y)));
            let first = used.next()?;
            Some(TileUse { layer: &layer.name, first, count: 1 + used.count() })
        })
    }
}

/// A map to add, with one empty layer. The size is in tiles, and `tile_size` is the width and the height of a tile in pixels. The IDs are those of the map and
/// its layer, or `None` for random ones.
#[derive(Clone, Copy)]
pub struct NewMap<'a> {
    pub name: &'a str,
    pub width: u32,
    pub height: u32,
    pub tile_size: (u32, u32),
    pub id: Option<TilemapId>,
    pub layer: Option<LayerId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LayerCells {
    pub(super) layer_id: LayerId,
    pub(super) rows: Vec<Vec<u32>>,
}

pub(crate) struct TileUse<'a> {
    pub(crate) layer: &'a str,
    pub(crate) first: (u32, u32),
    pub(crate) count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TilemapId(pub(crate) Uuid);

impl std::fmt::Display for TilemapId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// How an image is cut into tiles: from the top left, row by row, leaving out the pixels over at the right and bottom. The tiles have consecutive numbers from
/// `first`, which no other image of the project uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tileset {
    pub first: u32,
    pub width: u32,
    pub height: u32,
}

impl Image {
    pub const fn tiles(&self) -> Option<Tileset> {
        self.tiles
    }

    pub(crate) fn tile_count(&self, width: u32, height: u32) -> Result<u32, EditorError> {
        let columns = self.width.checked_div(width).unwrap_or(0);
        let rows = self.height.checked_div(height).unwrap_or(0);
        if columns * rows == 0 {
            return Err(EditorError::InvalidDimensions);
        }
        Ok(columns * rows)
    }

    pub(crate) fn tile_numbers(&self) -> Result<Option<Range<u32>>, EditorError> {
        let Some(Tileset { first, width, height }) = self.tiles else { return Ok(None) };
        let count = self.tile_count(width, height)?;
        if first == 0 || first > LIMITS.tile_number || LIMITS.tile_number - first < count - 1 {
            return Err(EditorError::InvalidReference);
        }
        Ok(Some(first..first + count))
    }
}

impl Project {
    pub fn maps(&self) -> &[Tilemap] {
        &self.maps
    }
}

pub(crate) fn numbers_in_order<'a>(images: impl Iterator<Item = &'a Image>) -> Result<Vec<Range<u32>>, EditorError> {
    let mut taken = Vec::new();
    for image in images {
        taken.extend(image.tile_numbers()?);
    }
    taken.sort_unstable_by_key(|numbers| numbers.start);
    Ok(taken)
}
