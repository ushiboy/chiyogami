use std::fmt::Display;

use crate::{
    Block, CelPosition, EditorError, FrameId, Image, ImageId, Layer, LayerId, Project, Rect, Rejection, TilemapId,
    command::{MapLayer, Surface, Target},
    model::LIMITS,
};

impl Project {
    /// Finds what has an ID among the images and the maps, which share no ID.
    pub fn target(&self, id: &str) -> Result<Target, Rejection> {
        let image = self.images.iter().position(|image| image.id().to_string() == id).map(Target::Image);
        let map = || self.maps.iter().position(|map| map.id().to_string() == id).map(Target::Map);
        image.or_else(map).ok_or_else(|| unknown("image or map", &id))
    }

    /// The position of an image. It may be omitted while the project has only one.
    pub fn image_position(&self, image: Option<ImageId>) -> Result<usize, Rejection> {
        match image {
            Some(id) => self.images.iter().position(|other| other.id() == id).ok_or_else(|| unknown("image", &id)),
            None => only("project", self.images.len(), "image"),
        }
    }

    /// The position of a map. It may be omitted while the project has only one.
    pub fn map_position(&self, map: Option<TilemapId>) -> Result<usize, Rejection> {
        match map {
            Some(id) => self.maps.iter().position(|other| other.id() == id).ok_or_else(|| unknown("map", &id)),
            None => only("project", self.maps.len(), "map"),
        }
    }

    /// The positions of an image in the project and of a frame in that image. An omitted image is the one the frame is in, and a frame may be omitted while
    /// its image has only one.
    pub fn frame_position(&self, image: Option<ImageId>, frame: Option<FrameId>) -> Result<(usize, usize), Rejection> {
        let Some(id) = frame else {
            let image_index = self.image_position(image)?;
            return Ok((image_index, only("image", self.images[image_index].frames.len(), "frame")?));
        };
        let asked = image.map(|image| self.image_position(Some(image))).transpose()?;
        let found = self.find(|image| image.frame_ids().position(|other| other == id)).ok_or_else(|| unknown("frame", &id))?;
        match asked {
            Some(asked) if asked != found.0 => {
                let [owner, other] = [found.0, asked].map(|index| self.images[index].id());
                let message = format!(
                    "the frame \"{id}\" is in the image \"{owner}\", but the other ID in this call is for the image \"{other}\"; use IDs of one image from get_project or validate"
                );
                Err(Rejection::new(EditorError::InvalidReference, message))
            }
            _ => Ok(found),
        }
    }

    /// The positions of an image and of two frames in that image.
    pub fn frame_span(&self, from: FrameId, to: FrameId) -> Result<(usize, usize, usize), Rejection> {
        let (image_index, first) = self.frame_position(None, Some(from))?;
        let (_, through) = self.frame_position(Some(self.images[image_index].id()), Some(to))?;
        Ok((image_index, first, through))
    }

    pub(crate) fn cel_position(&self, frame: Option<FrameId>, layer: LayerId) -> Result<(usize, CelPosition), Rejection> {
        let (Target::Image(image_index), index) = self.layer_position(layer)? else {
            return Err(other_kind(layer, "on a map", "set_tiles and get_tiles, which take tile numbers"));
        };
        Ok((image_index, self.cel_in(image_index, frame, index)?))
    }

    pub(crate) fn cel_in(&self, image_index: usize, frame: Option<FrameId>, layer: usize) -> Result<CelPosition, Rejection> {
        let (_, frame) = self.frame_position(Some(self.images[image_index].id()), frame)?;
        Ok(CelPosition { frame, layer })
    }

    pub(crate) fn map_layer(&self, layer: LayerId) -> Result<MapLayer, Rejection> {
        let (Target::Map(map_index), index) = self.layer_position(layer)? else {
            return Err(other_kind(layer, "in an image", "the tools for pixels, such as set_pixels and get_pixels, or the ID of a layer of a map"));
        };
        Ok(MapLayer { map_index, layer: index })
    }

    pub(crate) fn layer_position(&self, id: LayerId) -> Result<(Target, usize), Rejection> {
        let position = |layers: &[Layer]| layers.iter().position(|layer| layer.id == id);
        let in_image = self.find(|image| position(image.layers())).map(|(image_index, layer)| (Target::Image(image_index), layer));
        let on_map = || self.maps.iter().enumerate().find_map(|(map_index, map)| Some((Target::Map(map_index), position(map.layers())?)));
        in_image.or_else(on_map).ok_or_else(|| unknown("layer", &id.0))
    }

    pub(crate) fn check_block(&self, target: Target, block: Rect) -> Result<(), Rejection> {
        match block.area(target.rect(self)) {
            Ok(count) if count <= LIMITS.batch_commands => Ok(()),
            Ok(_) | Err(EditorError::ResourceLimit) => {
                let (_, unit) = target.kind_and_unit();
                let (most, side) = (LIMITS.batch_commands, LIMITS.side_px);
                let message =
                    format!("at most {most} {unit} fit in one call, and at most {side} on each side; use a smaller area, or split it into several calls");
                Err(Rejection::new(EditorError::ResourceLimit, message))
            }
            Err(error) => Err(self.misplaced(target, error)),
        }
    }

    pub(crate) fn copy_source<S: Surface>(&self, surface: S, source: Rect) -> Result<Block<S::Value>, Rejection> {
        let target = surface.target();
        if source.width > 0 && source.height > 0 && source.is_beyond(target.rect(self)) {
            return Err(self.misplaced(target, EditorError::OutsideImage));
        }
        Ok(surface.copy(self, source)?)
    }

    pub(crate) fn misplaced(&self, target: Target, error: EditorError) -> Rejection {
        if error != EditorError::OutsideImage {
            return error.into();
        }
        let Rect { width, height, .. } = target.rect(self);
        let (kind, unit) = target.kind_and_unit();
        Rejection::new(error, format!("a part of the area is outside the {kind}, which is {width} × {height} {unit}; x and y count from 0"))
    }

    fn find(&self, position: impl Fn(&Image) -> Option<usize>) -> Option<(usize, usize)> {
        self.images.iter().enumerate().find_map(|(image_index, image)| Some((image_index, position(image)?)))
    }
}

fn only(owner: &str, count: usize, kind: &str) -> Result<usize, Rejection> {
    let message = match count {
        0 => format!("the {owner} has no {kind}; add one with add_{kind} first"),
        1 => return Ok(0),
        _ => format!("the {owner} has {count} {kind}s; pass {kind}, an ID from get_project or validate"),
    };
    Err(Rejection::new(EditorError::InvalidInput, message))
}

fn unknown(kind: &str, id: &impl Display) -> Rejection {
    Rejection::new(EditorError::InvalidReference, format!("no {kind} has the ID \"{id}\"; use a {kind} ID from get_project or validate"))
}

fn other_kind(LayerId(id): LayerId, place: &str, way_out: &str) -> Rejection {
    Rejection::new(EditorError::InvalidReference, format!("the layer \"{id}\" is {place}; use {way_out}"))
}
