use crate::{EditorError, Project, model::palette_entry};

pub struct Editor {
    project: Project,
    revision: u64,
    history: Vec<PixelChange>,
}

impl Editor {
    pub const fn new(project: Project) -> Self {
        Self { project, revision: 0, history: Vec::new() }
    }

    pub const fn project(&self) -> &Project {
        &self.project
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn apply(&mut self, command: Command) -> Result<ChangeSet, EditorError> {
        let Command::Point { x, y, color } = command;
        palette_entry(self.project.colors(), color).ok_or(EditorError::IndexOutsidePalette)?;
        let (position, pixel) = self.project.pixel_mut(x, y)?;
        if *pixel != color {
            self.history.push(PixelChange { position, before: *pixel, after: color });
            *pixel = color;
            self.revision += 1;
        }
        Ok(ChangeSet { revision: self.revision })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Point { x: u32, y: u32, color: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeSet {
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PixelChange {
    position: usize,
    before: u8,
    after: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_with_an_index_outside_the_palette_leaves_the_project_unchanged() {
        let project = Project::new("Star", 2, 1, &[[0; 4], [255; 4]]).expect("a two-color project");
        let mut editor = Editor::new(project);
        let change = editor.apply(Command::Point { x: 1, y: 0, color: 1 }).expect("a valid edit");
        assert_eq!(change.revision, 1, "the first edit advanced the revision");
        assert_eq!(editor.project().pixels(), [0, 1], "the prior edit is visible");
        let before = editor.project().clone();
        let history = editor.history.clone();
        assert_eq!(history.len(), 1, "the prior edit is in history");

        let result = editor.apply(Command::Point { x: 1, y: 0, color: 2 });

        assert_eq!(result, Err(EditorError::IndexOutsidePalette), "index 2 has no entry");
        assert_eq!(editor.project(), &before, "the entire project is unchanged");
        assert_eq!(editor.revision(), change.revision, "a rejected edit does not advance the revision");
        assert_eq!(editor.history, history, "the prior history is intact");
    }
}
