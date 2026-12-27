use super::{
    ChangeSet, Editor,
    image::{check_room, check_unlocked, refused_name},
};
use crate::{
    Added, EditorError, NewMap, Project, Rejection, Tilemap, Tileset,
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
        let map = Tilemap::new(map).map_err(refused)?;
        let added = Added::Map { map_id: map.id(), layer_id: map.layers()[0].id };
        check_room("maps", self.project.maps.len(), LIMITS.maps)?;
        self.project.check_ids(map.id().0, map.layers())?;
        self.project.maps.push(map);
        self.project.keep_if_it_fits("another map", |project| {
            project.maps.pop();
        })?;
        Ok(ChangeSet { added: Some(added), ..self.commit_project() })
    }

    /// `map_index`, here and in `delete_map`, must be the position of a map in the project.
    pub fn rename_map(&mut self, map_index: usize, name: &str) -> Result<ChangeSet, Rejection> {
        self.rename("a map", name, |project| &mut project.maps[map_index].name)
    }

    pub fn delete_map(&mut self, map_index: usize) -> Result<ChangeSet, Rejection> {
        self.require_idle()?;
        check_unlocked("a map", self.project.maps[map_index].layers())?;
        self.project.maps.remove(map_index);
        Ok(self.commit_project())
    }
}

impl Project {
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

    fn numbered_tiles(&self, image_index: usize, (width, height): (u32, u32)) -> Result<Tileset, Rejection> {
        let image = &self.images[image_index];
        let count = image.tile_count(width, height).map_err(|error| {
            let message = format!("a tile of this image is at least 1 × 1 and at most {} × {} pixels", image.width(), image.height());
            Rejection::new(error, message)
        })?;
        let mut first = 1;
        for taken in numbers_in_order(self.images.iter().filter(|other| other.id() != image.id()))? {
            if first + count <= taken.start {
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

fn refused(error: EditorError) -> Rejection {
    match error {
        EditorError::InvalidDimensions | EditorError::ResourceLimit => {
            let message =
                format!("the width and the height must be from 1 to {} tiles, and those of a tile from 1 to {} pixels", LIMITS.map_side_tiles, LIMITS.side_px);
            Rejection::new(error, message)
        }
        _ => refused_name("a map", error),
    }
}
