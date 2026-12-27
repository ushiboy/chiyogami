use std::fmt::Display;

use crate::{CelPosition, EditorError, FrameId, Image, ImageId, LayerId, Project, Rejection};

impl Project {
    /// The position of an image. It may be omitted while the project has only one.
    pub fn image_position(&self, image: Option<ImageId>) -> Result<usize, Rejection> {
        match image {
            Some(id) => self.images.iter().position(|other| other.id() == id).ok_or_else(|| unknown("image", &id)),
            None => only("project", self.images.len(), "image"),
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

    pub(crate) fn cel_position(&self, frame: Option<FrameId>, layer: LayerId) -> Result<(usize, CelPosition), Rejection> {
        let (image_index, layer) = self.layer_position(layer)?;
        let (_, frame) = self.frame_position(Some(self.images[image_index].id()), frame)?;
        Ok((image_index, CelPosition { frame, layer }))
    }

    pub(crate) fn layer_position(&self, id: LayerId) -> Result<(usize, usize), Rejection> {
        self.find(|image| image.layers().iter().position(|layer| layer.id == id)).ok_or_else(|| unknown("layer", &id.0))
    }

    fn find(&self, position: impl Fn(&Image) -> Option<usize>) -> Option<(usize, usize)> {
        self.images.iter().enumerate().find_map(|(image_index, image)| Some((image_index, position(image)?)))
    }
}

fn only(owner: &str, count: usize, kind: &str) -> Result<usize, Rejection> {
    if count == 1 {
        return Ok(0);
    }
    Err(Rejection::new(EditorError::InvalidInput, format!("the {owner} has {count} {kind}s; pass {kind}, an ID from get_project or validate")))
}

fn unknown(kind: &str, id: &impl Display) -> Rejection {
    Rejection::new(EditorError::InvalidReference, format!("no {kind} has the ID \"{id}\"; use a {kind} ID from get_project or validate"))
}
