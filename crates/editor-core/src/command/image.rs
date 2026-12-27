use super::{ChangeSet, Editor};
use crate::{
    Added, EditorError, Image, Layer, NewImage, Rejection,
    model::LIMITS,
    operation::{over_file_size, taken_id, while_locked},
};

impl Editor {
    /// Adds an image after the others.
    pub fn add_image(&mut self, image: NewImage<'_>) -> Result<ChangeSet, Rejection> {
        self.require_idle()?;
        let project = &mut self.project;
        if project.images.len() == LIMITS.images {
            let message = format!("a project holds at most {} images; delete one first", LIMITS.images);
            return Err(Rejection::new(EditorError::ResourceLimit, message));
        }
        let taken = [
            image.id.filter(|&id| project.images.iter().any(|other| other.id() == id)).map(|id| taken_id("an image", "id", &id)),
            image.layer.filter(|&id| project.has_layer(id)).map(|id| taken_id("a layer", "layer_id", &id.0)),
            image.frame.filter(|&id| project.has_frame(id)).map(|id| taken_id("a frame", "frame_id", &id)),
        ];
        if let Some(message) = taken.into_iter().flatten().next() {
            return Err(Rejection::new(EditorError::InvalidReference, message));
        }
        let image = Image::new(image).map_err(refused)?;
        let added = Added::Image { image_id: image.id(), layer_id: image.layers()[0].id, frame_id: image.frames[0].id };
        project.images.push(image);
        if let Err(error) = project.check_json_size() {
            project.images.pop();
            return Err(Rejection::new(error, over_file_size("another image")));
        }
        Ok(ChangeSet { added: Some(added), ..self.commit_images() })
    }

    pub fn rename_image(&mut self, image_index: usize, name: &str) -> Result<ChangeSet, Rejection> {
        self.require_idle()?;
        Layer::validate_name(name).map_err(refused)?;
        let previous = self.project.images[image_index].rename(name.to_owned());
        if previous == name {
            return Ok(self.change_set());
        }
        if let Err(error) = self.project.check_json_size() {
            self.project.images[image_index].rename(previous);
            return Err(Rejection::new(error, over_file_size("a longer name")));
        }
        Ok(self.commit_images())
    }

    pub fn delete_image(&mut self, image_index: usize) -> Result<ChangeSet, Rejection> {
        self.check_image_deletion(image_index)?;
        self.project.images.remove(image_index);
        Ok(self.commit_images())
    }

    /// Whether [`Editor::delete_image`] would delete the image, and the reason when it would not.
    pub fn check_image_deletion(&self, image_index: usize) -> Result<(), Rejection> {
        self.require_idle()?;
        let images = self.project.images();
        if images.len() == 1 {
            return Err(EditorError::LastImage.into());
        }
        if images[image_index].locked_layers().next().is_some() {
            return Err(Rejection::new(EditorError::LayerLocked, while_locked("an image", &images[image_index])));
        }
        Ok(())
    }

    fn commit_images(&mut self) -> ChangeSet {
        self.clear_history();
        self.advance_revision()
    }
}

fn refused(error: EditorError) -> Rejection {
    match error {
        EditorError::InvalidLayerName => Rejection::new(error, "an image name needs non-whitespace text"),
        EditorError::InvalidPalette => Rejection::new(error, "the palette needs at least one color, and the first must have alpha 00, such as #00000000"),
        EditorError::InvalidDimensions | EditorError::ResourceLimit => {
            let message =
                format!("the width and the height must be from 1 to {}, and the palette holds at most {} colors", LIMITS.side_px, LIMITS.palette_entries);
            Rejection::new(error, message)
        }
        _ => error.into(),
    }
}
