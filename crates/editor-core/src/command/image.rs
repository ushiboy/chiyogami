use super::{ChangeSet, Editor};
use crate::{EditorError, Image, Layer, NewImage, model::LIMITS};

impl Editor {
    /// Adds an image after the others.
    pub fn add_image(&mut self, image: NewImage<'_>) -> Result<ChangeSet, EditorError> {
        self.require_idle()?;
        let project = &mut self.project;
        if project.images.len() == LIMITS.images {
            return Err(EditorError::ResourceLimit);
        }
        if project.images.iter().any(|other| Some(other.id()) == image.id)
            || image.layer.is_some_and(|id| project.has_layer(id))
            || image.frame.is_some_and(|id| project.has_frame(id))
        {
            return Err(EditorError::InvalidReference);
        }
        project.images.push(Image::new(image)?);
        if let Err(error) = project.check_json_size() {
            project.images.pop();
            return Err(error);
        }
        Ok(self.commit_images())
    }

    pub fn rename_image(&mut self, image_index: usize, name: &str) -> Result<ChangeSet, EditorError> {
        self.require_idle()?;
        Layer::validate_name(name)?;
        let previous = self.project.images[image_index].rename(name.to_owned());
        if previous == name {
            return Ok(self.change_set());
        }
        if let Err(error) = self.project.check_json_size() {
            self.project.images[image_index].rename(previous);
            return Err(error);
        }
        Ok(self.commit_images())
    }

    pub fn delete_image(&mut self, image_index: usize) -> Result<ChangeSet, EditorError> {
        self.require_idle()?;
        if self.project.images.len() == 1 {
            return Err(EditorError::LastImage);
        }
        self.project.images[image_index].locked_layers().try_for_each(Layer::require_unlocked)?;
        self.project.images.remove(image_index);
        Ok(self.commit_images())
    }

    fn commit_images(&mut self) -> ChangeSet {
        self.clear_history();
        self.advance_revision()
    }
}
