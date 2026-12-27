use std::ops::Range;

use serde::Serialize;

use crate::{EditorError, Image, Project, Rejection, Tilemap, codec::encode_png, model::LIMITS};

/// A map as files that lie side by side: its picture, the pictures of the images whose tiles are on it, and the map in the JSON form of Tiled (`.tmj`).
pub struct MapExport<'a> {
    project: &'a Project,
    map_index: usize,
    tilesets: Vec<UsedTiles<'a>>,
}

struct UsedTiles<'a> {
    image: &'a Image,
    numbers: Range<u32>,
}

impl Project {
    pub fn map_export(&self, map_index: usize) -> Result<MapExport<'_>, EditorError> {
        let mut tilesets = Vec::new();
        for image in &self.images {
            if let Some(numbers) = image.tile_numbers()?
                && self.maps[map_index].uses(&numbers).next().is_some()
            {
                tilesets.push(UsedTiles { image, numbers });
            }
        }
        tilesets.sort_unstable_by_key(|tiles| tiles.numbers.start);
        Ok(MapExport { project: self, map_index, tilesets })
    }
}

impl MapExport<'_> {
    /// The map comes last. `stem` is what all the names begin with, here and below.
    pub fn file_names(&self, stem: &str) -> Vec<String> {
        let tiles = (1..=self.tilesets.len()).map(|number| format!("{}.png", tileset_name(stem, number)));
        [format!("{stem}.png")].into_iter().chain(tiles).chain([format!("{stem}.tmj")]).collect()
    }

    /// The images whose tiles are on the map, in the order of their files.
    pub fn images(&self) -> impl Iterator<Item = &Image> {
        self.tilesets.iter().map(|tiles| tiles.image)
    }

    /// In the order of the names.
    pub fn contents(&self, stem: &str) -> Result<Vec<Vec<u8>>, Rejection> {
        let mut contents = vec![self.picture()?];
        for tiles in &self.tilesets {
            contents.push(tiles.image.to_png(0)?);
        }
        contents.push(self.to_json(stem)?.into_bytes());
        Ok(contents)
    }

    fn picture(&self) -> Result<Vec<u8>, Rejection> {
        let whole = self.map().rect();
        let size = self.map().area_px(whole);
        let rgba = self.project.composite_map(self.map_index, whole, None).map_err(|error| match error {
            EditorError::ResourceLimit => {
                let side = LIMITS.sheet_side_px;
                let message = format!("the map is {}x{} pixels, and only a map of at most {side} pixels on each side can be exported", size.width, size.height);
                Rejection::new(error, message)
            }
            _ => error.into(),
        })?;
        Ok(encode_png(size.width, size.height, &rgba)?)
    }

    fn to_json(&self, stem: &str) -> Result<String, EditorError> {
        let map = self.map();
        let (width, height) = (map.rect().width, map.rect().height);
        let (tilewidth, tileheight) = map.tile_size();
        let mut next = 1;
        let mut tilesets = Vec::new();
        for (UsedTiles { image, numbers }, number) in self.tilesets.iter().zip(1..) {
            let name = tileset_name(stem, number);
            let tilecount = numbers.end - numbers.start;
            tilesets.push(TiledTileset {
                firstgid: next,
                image: format!("{name}.png"),
                name,
                imagewidth: image.width(),
                imageheight: image.height(),
                tilewidth,
                tileheight,
                columns: image.width() / tilewidth,
                tilecount,
                margin: 0,
                spacing: 0,
            });
            next += tilecount;
        }
        let packed = |tile: u32| {
            let found = self.tilesets.iter().zip(&tilesets).find(|(tiles, _)| tiles.numbers.contains(&tile));
            found.map_or(0, |(tiles, packed)| tile - tiles.numbers.start + packed.firstgid)
        };
        let layers = map.layers().iter().enumerate().map(|(index, layer)| TiledLayer {
            id: index + 1,
            name: &layer.name,
            kind: "tilelayer",
            x: 0,
            y: 0,
            width,
            height,
            opacity: 1,
            visible: layer.visible,
            locked: layer.locked,
            data: map.cells(index).unwrap_or_default().iter().copied().map(packed).collect(),
        });
        let tiled = TiledMap {
            kind: "map",
            version: "1.10",
            orientation: "orthogonal",
            renderorder: "right-down",
            infinite: false,
            width,
            height,
            tilewidth,
            tileheight,
            nextlayerid: map.layers().len() + 1,
            nextobjectid: 1,
            layers: layers.collect(),
            tilesets,
        };
        serde_json::to_string(&tiled).map_err(|_| EditorError::InvalidJson)
    }

    fn map(&self) -> &Tilemap {
        &self.project.maps[self.map_index]
    }
}

#[derive(Serialize)]
struct TiledMap<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    version: &'static str,
    orientation: &'static str,
    renderorder: &'static str,
    infinite: bool,
    width: u32,
    height: u32,
    tilewidth: u32,
    tileheight: u32,
    nextlayerid: usize,
    nextobjectid: u32,
    layers: Vec<TiledLayer<'a>>,
    tilesets: Vec<TiledTileset>,
}

#[derive(Serialize)]
struct TiledLayer<'a> {
    id: usize,
    name: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    opacity: u32,
    visible: bool,
    locked: bool,
    data: Vec<u32>,
}

#[derive(Serialize)]
struct TiledTileset {
    firstgid: u32,
    name: String,
    image: String,
    imagewidth: u32,
    imageheight: u32,
    tilewidth: u32,
    tileheight: u32,
    columns: u32,
    tilecount: u32,
    margin: u32,
    spacing: u32,
}

fn tileset_name(stem: &str, number: usize) -> String {
    format!("{stem}-tiles-{number}")
}
