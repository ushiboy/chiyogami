use super::{
    Block, ChangeSet, Command, Drawing, Editor, LayerEdit, MapLayer, Region, Tool,
    image::{check_room, check_unlocked, refused_name},
};
use crate::{
    Added, EditorError, Image, Layer, NewMap, Project, Rect, Rejection, Tilemap, Tileset,
    history::Record,
    model::{LIMITS, TileUse, numbers_in_order},
};

const LISTED_USES: usize = 3;

impl Editor {
    /// Cuts an image into tiles of a width and a height in pixels, or with `None` makes it no tiles. Refused while a map uses a tile of the image.
    pub fn set_tile_size(&mut self, image_index: usize, size: Option<(u32, u32)>) -> Result<ChangeSet, Rejection> {
        self.require_idle()?;
        let current = self.project.images[image_index].tiles;
        if current.map(|tiles| (tiles.width, tiles.height)) == size {
            return Ok(self.change_set());
        }
        self.project.check_unused(image_index)?;
        let tiles = size.map(|size| self.project.numbered_tiles(image_index, size)).transpose()?;
        self.project.images[image_index].tiles = tiles;
        self.project.keep_if_it_fits("these tiles", |project| project.images[image_index].tiles = current)?;
        Ok(self.commit_project())
    }

    /// Adds an empty map after the others.
    pub fn add_map(&mut self, map: NewMap<'_>) -> Result<ChangeSet, Rejection> {
        self.require_idle()?;
        Layer::validate_name(map.name).map_err(|error| refused_name("a map", error))?;
        let map = Tilemap::new(map)?;
        let added = Added::Map { map_id: map.id(), layer_id: map.layers()[0].id };
        self.project.insert_map(self.project.maps.len(), map, "another map")?;
        Ok(ChangeSet { added: Some(added), ..self.commit_project() })
    }

    pub fn rename_map(&mut self, map_index: usize, name: &str) -> Result<ChangeSet, Rejection> {
        self.rename("a map", name, |project| &mut project.maps[map_index].name)
    }

    pub fn delete_map(&mut self, map_index: usize) -> Result<ChangeSet, Rejection> {
        self.check_map_deletion(map_index)?;
        self.project.maps.remove(map_index);
        Ok(self.commit_project())
    }

    pub fn check_map_deletion(&self, map_index: usize) -> Result<(), Rejection> {
        self.require_idle()?;
        check_unlocked("a map", self.project.maps[map_index].layers())
    }

    /// `map_index`, here and in the other functions for maps, must be the position of a map in the project.
    pub fn apply_to_map(&mut self, map_index: usize, edit: MapEdit<'_>) -> Result<ChangeSet, EditorError> {
        self.apply_to_map_with_visits(map_index, edit).map(|(change, _)| change)
    }

    pub(crate) fn apply_to_map_with_visits(&mut self, map_index: usize, edit: MapEdit<'_>) -> Result<(ChangeSet, usize), EditorError> {
        self.require_idle()?;
        match edit {
            MapEdit::Draw(layer, commands) => self.draw(MapLayer { map_index, layer }, Drawing::Draw(commands)),
            MapEdit::Region(layer, region) => self.draw(MapLayer { map_index, layer }, Drawing::Region(region)),
            MapEdit::Layer(index, op) => {
                let Some((layer, change, bytes)) = self.layer_change(&self.project.maps[map_index], index, op)? else { return Ok((self.change_set(), 0)) };
                Ok((self.commit_record(Record::MapStructure { at: MapLayer { map_index, layer }, change, bytes })?, 0))
            }
        }
    }

    /// Puts the top left of the tiles on the cell `at`. A drag repeats them side by side, and what reaches over the edge of the map is left out. The eraser
    /// takes one cell, and a fill spreads the first tile.
    pub fn begin_on_map(&mut self, map_index: usize, layer: usize, tool: Tool, at: (u32, u32), tiles: Block<u32>) -> Result<(), EditorError> {
        self.begin_on(MapLayer { map_index, layer }, tool, at, tiles)
    }

    pub fn preview_on_map(&mut self, map_index: usize, layer: usize, region: Region<'_, u32>) -> Result<(), EditorError> {
        self.stage(MapLayer { map_index, layer }, Drawing::Region(region), region.floating())
    }
}

/// Layer positions start at zero at the bottom of the map, and a drawn value is the number of a tile of its size, or 0 for none.
#[derive(Clone, Copy)]
pub enum MapEdit<'a> {
    Draw(usize, &'a [Command<u32>]),
    Region(usize, Region<'a, u32>),
    Layer(usize, LayerEdit<'a>),
}

impl Project {
    /// The position of the image whose tile is seen at a cell of a map, on top of the others, with the column and the row of the tile in that image. `None`
    /// for a cell that is empty on every visible layer.
    pub fn pick_tile(&self, map_index: usize, at: (u32, u32)) -> Result<Option<(usize, u32, u32)>, EditorError> {
        let map = &self.maps[map_index];
        if !map.rect().contains(at) {
            return Err(EditorError::OutsideImage);
        }
        let position = map.rect().position(at) as usize;
        let visible = map.layers().iter().enumerate().rev().filter(|(_, layer)| layer.visible);
        let Some(tile) = visible.filter_map(|(index, _)| Some(map.cells(index)?[position])).find(|&tile| tile != 0) else { return Ok(None) };
        let (image_index, Rect { x, y, width, height }) = self.tile(tile)?;
        Ok(Some((image_index, x / width, y / height)))
    }

    /// The numbers of the tiles in an area of an image, whose sides are in tiles.
    pub fn tiles_in(&self, image_index: usize, area: Rect) -> Result<Block<u32>, EditorError> {
        let image = &self.images[image_index];
        let Tileset { first, width, height } = image.tiles.ok_or(EditorError::InvalidReference)?;
        let (columns, rows) = image.tile_grid((width, height))?;
        let whole = Rect::whole(columns, rows);
        area.area(whole)?;
        Block::new(area.width, area.positions(whole).map(|position| first + position).collect())
    }

    pub(super) fn insert_map(&mut self, position: usize, map: Tilemap, growth: &str) -> Result<(), Rejection> {
        check_room("maps", self.maps.len(), LIMITS.maps)?;
        self.check_ids(map.id().0, map.layers())?;
        self.maps.insert(position, map);
        self.keep_if_it_fits(growth, |project| {
            project.maps.remove(position);
        })
    }

    pub(super) fn has_tiles_of(&self, map: &Tilemap, other: &Self) -> Result<bool, EditorError> {
        for image in &other.images {
            if image.numbers_used_on(map)?.is_some() && !self.has_tiles_as_in(image) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn has_tiles_as_in(&self, image: &Image) -> bool {
        image.tiles.is_none() || self.images.iter().any(|here| here.id() == image.id() && here.tiles == image.tiles)
    }

    pub(super) fn check_unused(&self, image_index: usize) -> Result<(), Rejection> {
        let image = &self.images[image_index];
        let Some(numbers) = image.tile_numbers()? else { return Ok(()) };
        let mut listed = Vec::new();
        let mut count = 0;
        for map in &self.maps {
            let uses: Vec<_> = map.uses(&numbers).collect();
            if let [others @ .., last] = &uses[..uses.len().min(LISTED_USES.saturating_sub(count))] {
                let others = others.iter().map(described).collect::<Vec<_>>().join(", ");
                let joint = if others.is_empty() { "" } else { " and " };
                listed.push(format!("map {}: {others}{joint}{}", map.name(), described(last)));
            }
            count += uses.len();
        }
        let rest = match count.saturating_sub(LISTED_USES) {
            0 if count == 0 => return Ok(()),
            0 => String::new(),
            1 => ", and 1 more layer".into(),
            more => format!(", and {more} more layers"),
        };
        let message = format!("{} is used on {}{rest}. Erase them or delete the map first", image.name(), listed.join("; "));
        Err(Rejection::new(EditorError::InvalidReference, message))
    }

    /// The columns and the rows of tiles of a width and a height in pixels that an image holds.
    pub fn tile_grid(&self, image_index: usize, size: (u32, u32)) -> Result<(u32, u32), Rejection> {
        let image = &self.images[image_index];
        image.tile_grid(size).map_err(|error| {
            let message = format!("a tile of this image is at least 1 × 1 and at most {} × {} pixels", image.width(), image.height());
            Rejection::new(error, message)
        })
    }

    fn numbered_tiles(&self, image_index: usize, (width, height): (u32, u32)) -> Result<Tileset, Rejection> {
        let (columns, rows) = self.tile_grid(image_index, (width, height))?;
        let others = self.images.iter().enumerate().filter(|&(index, _)| index != image_index).map(|(_, other)| other);
        let mut first = 1;
        for taken in numbers_in_order(others)? {
            if first + columns * rows <= taken.start {
                break;
            }
            first = taken.end;
        }
        Ok(Tileset { first, width, height })
    }
}

fn described(TileUse { layer, first: (x, y), count }: &TileUse<'_>) -> String {
    let cells = if *count == 1 { "cell" } else { "cells" };
    format!("{count} {cells} of layer {layer} (first at {x}, {y})")
}
