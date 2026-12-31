use std::ops::Range;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use super::{EditorError, Image, LIMITS, Layer, LayerId, LayerStack, Limits, Project, check_sides, json};
use crate::{Rect, Rejection};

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
    /// Whether a map can have a size in tiles with tiles of a size in pixels.
    pub fn check_size((width, height): (u32, u32), (tile_width, tile_height): (u32, u32)) -> Result<(), Rejection> {
        let Limits { map_side_tiles, side_px, picture_side_px: side, .. } = LIMITS;
        let tile = check_sides(tile_width, tile_height, side_px);
        let checked = check_sides(width, height, map_side_tiles).and(tile).and_then(|()| check_sides(width * tile_width, height * tile_height, side));
        checked.map_err(|error| {
            let message = if width.min(height) == 0 || tile.is_err() {
                format!("the width and the height must be from 1 to {map_side_tiles} tiles, and those of a tile from 1 to {side_px} pixels")
            } else {
                let [(width_px, columns), (height_px, rows)] =
                    [(width, tile_width), (height, tile_height)].map(|(count, px)| (u64::from(count) * u64::from(px), map_side_tiles.min(side / px)));
                format!(
                    "the map would be {width_px} × {height_px} pixels; a side is at most {map_side_tiles} tiles and {side} pixels, so at most {columns} × {rows} tiles of {tile_width} × {tile_height} pixels fit"
                )
            };
            Rejection::new(error, message)
        })
    }

    pub(crate) fn new(NewMap { name, width, height, tile_size: (tile_width, tile_height), id, layer }: NewMap<'_>) -> Result<Self, Rejection> {
        Self::check_size((width, height), (tile_width, tile_height))?;
        let id = id.unwrap_or_else(|| TilemapId(Uuid::new_v4()));
        let layer = Layer::new(layer, None, &[])?;
        let cells = vec![LayerCells::blank(layer.id, Rect::whole(width, height))];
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

    /// The tile numbers of a layer row by row, with 0 for none.
    pub fn cells(&self, layer: usize) -> Option<&[u32]> {
        self.cells.get(layer).map(|cells| cells.rows.tiles.as_slice())
    }

    pub(crate) fn cells_mut(&mut self, layer: usize) -> &mut [u32] {
        &mut self.cells[layer].rows.tiles
    }

    /// The whole map in tiles.
    pub const fn rect(&self) -> Rect {
        Rect::whole(self.width, self.height)
    }

    /// The width and the height of a tile in pixels.
    pub const fn tile_size(&self) -> (u32, u32) {
        (self.tile_width, self.tile_height)
    }

    pub(crate) const fn area_px(&self, tiles: Rect) -> Rect {
        let (width, height) = self.tile_size();
        Rect { x: tiles.x * width, y: tiles.y * height, width: tiles.width * width, height: tiles.height * height }
    }

    pub(crate) fn tile_checker(&self, images: &[Image]) -> Result<impl Fn(u32) -> Result<(), EditorError> + use<>, EditorError> {
        let is_same_size = |tiles: Tileset| (tiles.width, tiles.height) == self.tile_size();
        let placeable = numbers_in_order(images.iter().filter(|image| image.tiles.is_some_and(is_same_size)))?;
        Ok(move |tile| {
            if tile != 0 && !placeable.iter().any(|numbers| numbers.contains(&tile)) {
                return Err(EditorError::InvalidReference);
            }
            Ok(())
        })
    }

    pub(crate) fn uses(&self, numbers: &Range<u32>) -> impl Iterator<Item = TileUse<'_>> {
        self.layers.iter().zip(&self.cells).filter_map(|(layer, cells)| {
            let mut used = (0..).zip(&cells.rows.tiles).filter(|(_, tile)| numbers.contains(tile)).map(|(position, _)| position);
            let first: u32 = used.next()?;
            Some(TileUse { layer: &layer.name, first: (first % self.width, first / self.width), count: 1 + used.count() })
        })
    }
}

impl LayerStack for Tilemap {
    type Contents = LayerCells;

    fn layers(&self) -> &[Layer] {
        &self.layers
    }

    fn layer_mut(&mut self, index: usize) -> &mut Layer {
        &mut self.layers[index]
    }

    fn blank_layer(&self, id: Option<LayerId>, name: Option<&str>) -> Result<(Layer, LayerCells), EditorError> {
        let layer = Layer::new(id, name, &self.layers)?;
        let cells = LayerCells::blank(layer.id, self.rect());
        Ok((layer, cells))
    }

    fn layer_payload(&self, layer: &Layer) -> usize {
        layer.name.len() + (self.width * self.height) as usize * size_of::<u32>()
    }

    fn insert(&mut self, index: usize, (layer, cells): (Layer, LayerCells)) {
        self.layers.insert(index, layer);
        self.cells.insert(index, cells);
    }

    fn remove(&mut self, index: usize) -> (Layer, LayerCells) {
        (self.layers.remove(index), self.cells.remove(index))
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
pub(crate) struct LayerCells {
    pub(super) layer_id: LayerId,
    pub(super) rows: Rows,
}

impl LayerCells {
    fn blank(layer_id: LayerId, map: Rect) -> Self {
        Self { layer_id, rows: Rows { width: map.width, tiles: vec![0; (map.width * map.height) as usize] } }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rows {
    pub(super) width: u32,
    pub(super) tiles: Vec<u32>,
}

impl Serialize for Rows {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.tiles.chunks(self.width as usize))
    }
}

impl<'de> Deserialize<'de> for Rows {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        const FITS_NO_MAP: usize = 0;
        let rows = Vec::<Vec<u32>>::deserialize(deserializer)?;
        let first = rows.first().map_or(FITS_NO_MAP, Vec::len);
        let width = if rows.iter().all(|row| row.len() == first) { first } else { FITS_NO_MAP };
        Ok(Self { width: width as u32, tiles: rows.concat() })
    }
}

pub(crate) struct TileUse<'a> {
    pub(crate) layer: &'a str,
    pub(crate) first: (u32, u32),
    pub(crate) count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schemars", schemars(description = "Map ID from get_project"))]
pub struct TilemapId(pub(crate) Uuid);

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

    pub(crate) fn tile_grid(&self, (width, height): (u32, u32)) -> Result<(u32, u32), EditorError> {
        let columns = self.width.checked_div(width).unwrap_or(0);
        let rows = self.height.checked_div(height).unwrap_or(0);
        if columns * rows == 0 {
            return Err(EditorError::InvalidDimensions);
        }
        Ok((columns, rows))
    }

    pub(crate) fn tile_numbers(&self) -> Result<Option<Range<u32>>, EditorError> {
        let Some(Tileset { first, width, height }) = self.tiles else { return Ok(None) };
        let (columns, rows) = self.tile_grid((width, height))?;
        let count = columns * rows;
        if first == 0 || first > LIMITS.tile_number || LIMITS.tile_number - first < count - 1 {
            return Err(EditorError::InvalidReference);
        }
        Ok(Some(first..first + count))
    }

    pub(crate) fn numbers_used_on(&self, map: &Tilemap) -> Result<Option<Range<u32>>, EditorError> {
        Ok(self.tile_numbers()?.filter(|numbers| map.uses(numbers).next().is_some()))
    }
}

impl Project {
    pub fn maps(&self) -> &[Tilemap] {
        &self.maps
    }

    pub(crate) fn tile(&self, number: u32) -> Result<(usize, Rect), EditorError> {
        for (image_index, image) in self.images.iter().enumerate() {
            if let Some(Tileset { first, width, height }) = image.tiles
                && image.tile_numbers()?.is_some_and(|numbers| numbers.contains(&number))
            {
                let (index, columns) = (number - first, image.width / width);
                return Ok((image_index, Rect { x: index % columns * width, y: index / columns * height, width, height }));
            }
        }
        Err(EditorError::InvalidReference)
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
