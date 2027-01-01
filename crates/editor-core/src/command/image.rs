use uuid::Uuid;

use super::{ChangeSet, Editor, Target};
use crate::{
    Added, EditorError, Image, Layer, NewImage, Project, Rejection, Tilemap,
    model::LIMITS,
    operation::{over_file_size, taken_id, while_locked},
};

impl Editor {
    /// Adds an empty image after the others.
    pub fn add_image(&mut self, image: NewImage<'_>) -> Result<ChangeSet, Rejection> {
        self.add_drawn_image(Image::new(image).map_err(refused)?)
    }

    /// Adds an image after the others, with its layers, frames, ranges, palette and IDs as they are, and without tiles.
    pub fn add_drawn_image(&mut self, mut image: Image) -> Result<ChangeSet, Rejection> {
        self.require_idle()?;
        image.tiles = None;
        let added = Added::Image { image_id: image.id(), layer_id: image.layers()[0].id, frame_id: image.frames[0].id };
        self.project.insert_image(self.project.images.len(), image, "another image")?;
        Ok(ChangeSet { added: Some(added), ..self.commit_project() })
    }

    pub fn rename_project(&mut self, name: &str) -> Result<ChangeSet, Rejection> {
        self.rename("a project", name, |project| &mut project.name)
    }

    pub fn rename_image(&mut self, image_index: usize, name: &str) -> Result<ChangeSet, Rejection> {
        self.rename("an image", name, |project| &mut project.images[image_index].name)
    }

    pub fn delete_image(&mut self, image_index: usize) -> Result<ChangeSet, Rejection> {
        self.check_image_deletion(image_index)?;
        self.project.images.remove(image_index);
        Ok(self.commit_project())
    }

    pub fn check_image_deletion(&self, image_index: usize) -> Result<(), Rejection> {
        self.require_idle()?;
        check_unlocked("an image", self.project.images()[image_index].layers())?;
        self.project.check_unused(image_index)
    }

    /// Goes on in `project`, another state of this one that has the contents of the image or the map edited last as they are here. The undos, the redos and
    /// the preview in progress stay, unless a tile here does not have its number there or the maps are not at the same positions. Tells whether they stayed.
    pub fn renew(&mut self, project: Project) -> bool {
        let has_tiles = self.project.images.iter().all(|image| project.has_tiles_as_in(image));
        let maps = self.project.maps.iter().map(Tilemap::id);
        let stays = has_tiles && maps.eq(project.maps.iter().map(Tilemap::id).take(self.project.maps.len()));
        if !stays {
            self.cancel();
            self.clear_history();
        }
        self.project = project;
        self.advance_revision();
        stays
    }

    pub(super) fn rename(&mut self, kind: &str, name: &str, owner: impl Fn(&mut Project) -> &mut String) -> Result<ChangeSet, Rejection> {
        self.require_idle()?;
        if owner(&mut self.project) == name {
            return Ok(self.change_set());
        }
        Layer::validate_name(name).map_err(|error| refused_name(kind, error))?;
        let previous = std::mem::replace(owner(&mut self.project), name.to_owned());
        self.project.keep_if_it_fits("a longer name", |project| *owner(project) = previous)?;
        Ok(self.commit_project())
    }

    pub(super) fn commit_project(&mut self) -> ChangeSet {
        self.clear_history();
        self.advance_revision()
    }
}

impl Project {
    /// Replaces the contents of an image (layers, frames, ranges and palette) or of a map (layers and cells) with those in `edited`, another state of this
    /// project where `target` is its position. It keeps the name, the tiles and the position it has here, and everything else stays. Refuses a map that uses
    /// a tile whose number does not stand for the same tile here.
    pub fn take_contents(&mut self, edited: &Self, target: Target) -> Result<(), Rejection> {
        const GROWTH: &str = "the changes of other tabs";
        let lost = |message: String| Rejection::new(EditorError::InvalidReference, message);
        if self.id != edited.id {
            return Err(lost("another project was saved in the place of this one".into()));
        }
        let gone = || lost(format!("the saved project no longer has this {}", target.kind_and_unit().0));
        match target {
            Target::Image(index) => {
                let mut image = edited.images[index].clone();
                let position = self.images.iter().position(|other| other.id() == image.id()).ok_or_else(gone)?;
                let previous = self.images.remove(position);
                image.name.clone_from(&previous.name);
                image.tiles = previous.tiles;
                self.insert_image(position, image, GROWTH).inspect_err(|_| self.images.insert(position, previous))
            }
            Target::Map(index) => {
                let mut map = edited.maps[index].clone();
                let position = self.map_position(Some(map.id())).map_err(|_| gone())?;
                if !self.has_tiles_of(&map, edited)? {
                    return Err(lost("This map uses tiles that were changed or deleted in another tab".into()));
                }
                let previous = self.maps.remove(position);
                map.name.clone_from(&previous.name);
                self.insert_map(position, map, GROWTH).inspect_err(|_| self.maps.insert(position, previous))
            }
        }
    }

    fn insert_image(&mut self, position: usize, image: Image, growth: &str) -> Result<(), Rejection> {
        check_room("images", self.images.len(), LIMITS.images)?;
        self.check_ids(image.id().0, image.layers())?;
        if let Some(id) = image.frame_ids().find(|&id| self.has_frame(id)) {
            return Err(Rejection::new(EditorError::InvalidReference, taken_id("a frame", "frame_id", &id)));
        }
        self.images.insert(position, image);
        self.keep_if_it_fits(growth, |project| {
            project.images.remove(position);
        })
    }

    pub(super) fn check_ids(&self, id: Uuid, layers: &[Layer]) -> Result<(), Rejection> {
        let taken = [
            self.images.iter().any(|image| image.id().0 == id).then(|| taken_id("an image", "id", &id)),
            self.maps.iter().any(|map| map.id().0 == id).then(|| taken_id("a map", "id", &id)),
            layers.iter().find(|layer| self.has_layer(layer.id)).map(|layer| taken_id("a layer", "layer_id", &layer.id.0)),
        ];
        taken.into_iter().flatten().next().map_or(Ok(()), |message| Err(Rejection::new(EditorError::InvalidReference, message)))
    }

    pub(super) fn keep_if_it_fits(&mut self, growth: &str, undo: impl FnOnce(&mut Self)) -> Result<(), Rejection> {
        self.json_room().map(|_| ()).map_err(|error| {
            undo(self);
            Rejection::new(error, over_file_size(growth))
        })
    }
}

pub(super) fn check_room(kind: &str, count: usize, limit: usize) -> Result<(), Rejection> {
    if count == limit {
        return Err(Rejection::new(EditorError::ResourceLimit, format!("a project holds at most {limit} {kind}; delete one first")));
    }
    Ok(())
}

pub(super) fn check_unlocked(deleted: &str, layers: &[Layer]) -> Result<(), Rejection> {
    layers.iter().try_for_each(Layer::require_unlocked).map_err(|error| Rejection::new(error, while_locked(deleted, layers)))
}

pub(super) fn refused_name(kind: &str, error: EditorError) -> Rejection {
    match error {
        EditorError::InvalidLayerName => Rejection::new(error, format!("{kind} name needs non-whitespace text")),
        _ => error.into(),
    }
}

fn refused(error: EditorError) -> Rejection {
    match error {
        EditorError::InvalidPalette => Rejection::new(error, "the palette needs at least one color, and the first must have alpha 00, such as #00000000"),
        EditorError::InvalidDimensions | EditorError::ResourceLimit => {
            let message =
                format!("the width and the height must be from 1 to {}, and the palette holds at most {} colors", LIMITS.side_px, LIMITS.palette_entries);
            Rejection::new(error, message)
        }
        _ => refused_name("an image", error),
    }
}
