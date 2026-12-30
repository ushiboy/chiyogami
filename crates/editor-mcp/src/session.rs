use std::{
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    num::NonZeroU32,
    path::{Path, PathBuf},
};

use editor_core::{
    Added, Addition, Direction, Editor, EditorError, EditorState, ImageId, Project, Read, Reading, Refusal, Rejection, SheetLayout, TargetId, TilemapId,
};
use editor_files::{Existing, Failure, FileErrorKind, Place, parse_project, read_file, write, write_map, write_sheet};
use serde::Serialize;

use crate::{
    folder::Folder,
    tools::{Change, HistoryTool, OpenTool, SaveTool},
};

pub struct Session {
    folder: Option<Folder>,
    opened: Option<Opened>,
}

impl Session {
    pub const fn new(folder: Option<Folder>) -> Self {
        Self { folder, opened: None }
    }

    pub fn read(&mut self, read: Read) -> Result<Answer, Reason> {
        match read.without_project() {
            Some(reading) => Ok(Answer::Reading(reading)),
            None => opened(&mut self.opened)?.read(read),
        }
    }

    pub fn change(&mut self, revision: &str, change: Change) -> Result<Answer, Reason> {
        let opened = opened(&mut self.opened)?;
        opened.editor.expect_revision(revision)?;
        if matches!(change, Change::Deletion { discard_changes: false, .. }) && opened.has_unsaved_changes() {
            return Err(Reason::unsaved_changes(
                "the project has unsaved changes, and only a saved file brings a deleted image or map back; save them with save_project first, or pass discard_changes: true only if the user agrees to lose what is not saved of it",
            ));
        }
        let editor = &mut opened.editor;
        match change {
            Change::Edit(operation) | Change::Deletion { operation, .. } => {
                let added = operation.apply(editor)?.added;
                Ok(Answer::Changed { state: editor.state(), added })
            }
            Change::Batch(patch) => {
                let (edited, added) = editor.clone().apply_patch(patch)?;
                *editor = edited;
                Ok(Answer::ChangedTogether { state: editor.state(), added })
            }
            Change::History(tool) => {
                let (direction, asked) = match tool {
                    HistoryTool::Undo { steps } => (Direction::Undo, steps),
                    HistoryTool::Redo { steps } => (Direction::Redo, steps),
                };
                let (_, target, _) = editor.step(direction)?;
                let more = (1..asked.map_or(1, NonZeroU32::get)).take_while(|_| editor.step(direction).is_ok()).count();
                Ok(Answer::Stepped { state: editor.state(), target, steps: 1 + more })
            }
            Change::Save(SaveTool::SaveProject { path, overwrite }) => opened.save(allowed(self.folder.as_ref())?, path, overwrite),
            Change::Save(SaveTool::ExportSheet { image, path, columns, overwrite }) => {
                opened.export_sheet(allowed(self.folder.as_ref())?, image, &path, columns, overwrite)
            }
            Change::Save(SaveTool::ExportMap { map, path, overwrite }) => opened.export_map(allowed(self.folder.as_ref())?, map, &path, overwrite),
        }
    }

    /// `session_number` is a new random number that tells the revisions of the opened project from those of every other one.
    pub fn open(&mut self, tool: OpenTool, discard_changes: bool, session_number: u32) -> Result<Answer, Reason> {
        if !discard_changes && self.opened.as_ref().is_some_and(Opened::has_unsaved_changes) {
            return Err(Reason::unsaved_changes(
                "the open project has unsaved changes; save them with save_project, or pass discard_changes: true only if the user agrees to lose them",
            ));
        }
        let (project, file) = match tool {
            OpenTool::CreateProject { name } => (Project::new(&name)?, None),
            OpenTool::OpenProject { path } => {
                let place = allowed(self.folder.as_ref())?.find_project(Path::new(&path))?;
                if !place.path.exists() {
                    return Err(Failure::refused(path, "does not exist; use the path of an existing file").into());
                }
                let contents = read_file(&place.path, place.name.display())?;
                (parse_project(&contents, place.name.display())?, Some(OwnFile::new(place, &contents)))
            }
        };
        let editor = Editor::with_session(project, session_number);
        self.opened.insert(Opened { saved_revision: editor.revision(), editor, file }).read(Read::GetProject {})
    }

    pub fn refusal(&self, reason: Reason) -> Refusal<Reason> {
        let revision = match reason {
            Reason::Session { error: SessionError::PageConnected, .. } => None,
            _ => self.opened.as_ref().map(|opened| opened.editor.revision_token()),
        };
        Refusal { reason, revision }
    }
}

struct Opened {
    editor: Editor,
    saved_revision: u64,
    file: Option<OwnFile>,
}

impl Opened {
    const fn has_unsaved_changes(&self) -> bool {
        self.editor.revision() != self.saved_revision
    }

    fn read(&self, read: Read) -> Result<Answer, Reason> {
        Ok(match self.editor.read(read)? {
            project @ Reading::Project { .. } => {
                Answer::Project { project, path: self.file.as_ref().map(|file| shown(&file.name)), unsaved_changes: self.has_unsaved_changes() }
            }
            reading => Answer::Reading(reading),
        })
    }

    fn save(&mut self, folder: &Folder, path: Option<String>, overwrite: bool) -> Result<Answer, Reason> {
        let asked = path.map(PathBuf::from).or_else(|| self.file.as_ref().map(|file| file.name.clone()));
        let asked = asked.ok_or_else(|| Rejection::new(EditorError::InvalidInput, "the project has no file yet; pass path, such as hero.chiyogami.json"))?;
        let place = folder.find_project(&asked)?;
        let own = self.file.as_ref().filter(|file| place.path.exists() && file.name == place.name);
        let existing = match own {
            _ if overwrite => Existing::Replace,
            Some(file) if file.is_unchanged(&place) => Existing::Replace,
            Some(_) => {
                let message = format!("{} was changed outside since it was opened or last saved", shown(&place.name));
                return Err(suggest_overwrite(Failure::File { error: FileErrorKind::FileChanged, message }).into());
            }
            None => Existing::Refuse,
        };
        let contents = self.editor.project().to_json()?;
        write(&place.path, place.name.display(), contents.as_bytes(), existing).map_err(suggest_overwrite)?;
        let path = shown(&place.name);
        self.file = Some(OwnFile::new(place, contents.as_bytes()));
        self.saved_revision = self.editor.revision();
        Ok(Answer::Saved { revision: self.editor.revision_token(), path })
    }

    fn export_sheet(&self, folder: &Folder, image: Option<ImageId>, path: &str, columns: Option<u32>, overwrite: bool) -> Result<Answer, Reason> {
        let place = folder.find(Path::new(path))?;
        let project = self.editor.project();
        let sheet = project.images()[project.image_position(image)?].sheet(columns)?;
        let json = write_sheet(&place, &sheet, existing(overwrite)).map_err(suggest_overwrite)?;
        Ok(Answer::ExportedSheet { revision: self.editor.revision_token(), path: shown(&place.name), json_path: shown(&json), layout: sheet.layout() })
    }

    fn export_map(&self, folder: &Folder, map: Option<TilemapId>, path: &str, overwrite: bool) -> Result<Answer, Reason> {
        let place = folder.find(Path::new(path))?;
        let project = self.editor.project();
        let map = project.map_export(project.map_position(map)?)?;
        let images = write_map(&place, &map, existing(overwrite)).map_err(suggest_overwrite)?;
        let image_paths = images.iter().map(|image| shown(image)).collect();
        Ok(Answer::ExportedMap { revision: self.editor.revision_token(), path: shown(&place.name), image_paths })
    }
}

struct OwnFile {
    name: PathBuf,
    digest: u64,
}

impl OwnFile {
    fn new(place: Place, contents: &[u8]) -> Self {
        Self { name: place.name, digest: digest(contents) }
    }

    fn is_unchanged(&self, place: &Place) -> bool {
        read_file(&place.path, place.name.display()).is_ok_and(|contents| digest(&contents) == self.digest)
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Answer {
    Project {
        #[serde(flatten)]
        project: Reading,
        path: Option<String>,
        unsaved_changes: bool,
    },
    Reading(Reading),
    Changed {
        #[serde(flatten)]
        state: EditorState,
        #[serde(flatten)]
        added: Option<Added>,
    },
    ChangedTogether {
        #[serde(flatten)]
        state: EditorState,
        added: Vec<Addition>,
    },
    Stepped {
        #[serde(flatten)]
        state: EditorState,
        #[serde(flatten)]
        target: TargetId,
        steps: usize,
    },
    Saved {
        revision: String,
        path: String,
    },
    ExportedSheet {
        revision: String,
        path: String,
        json_path: String,
        #[serde(flatten)]
        layout: SheetLayout,
    },
    ExportedMap {
        revision: String,
        path: String,
        image_paths: Vec<String>,
    },
}

impl Answer {
    pub fn png(&self) -> Option<&[u8]> {
        match self {
            Self::Reading(Reading::Image { png, .. }) => Some(png),
            _ => None,
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Reason {
    Shared(Failure),
    Session { error: SessionError, message: &'static str },
}

impl Reason {
    pub const PAGE_CONNECTED: Self = Self::Session {
        error: SessionError::PageConnected,
        message: "a chiyogami page is connected, so only the project in that page can be read and nothing can be changed, saved or exported; to go on here, ask the user to press Disconnect in the page, then call get_project",
    };

    const fn unsaved_changes(message: &'static str) -> Self {
        Self::Session { error: SessionError::UnsavedChanges, message }
    }
}

impl From<Failure> for Reason {
    fn from(failure: Failure) -> Self {
        Self::Shared(failure)
    }
}

impl From<Rejection> for Reason {
    fn from(rejection: Rejection) -> Self {
        Self::Shared(rejection.into())
    }
}

impl From<EditorError> for Reason {
    fn from(error: EditorError) -> Self {
        Self::Shared(error.into())
    }
}

#[derive(Serialize)]
pub enum SessionError {
    NoProject,
    PageConnected,
    UnsavedChanges,
}

fn opened(opened: &mut Option<Opened>) -> Result<&mut Opened, Reason> {
    opened
        .as_mut()
        .ok_or(Reason::Session { error: SessionError::NoProject, message: "no project is open; create one with create_project or open one with open_project" })
}

fn allowed(folder: Option<&Folder>) -> Result<&Folder, Failure> {
    folder.ok_or_else(|| Failure::refused("files", "are not available; ask the user to start chiyogami-mcp with --dir and the directory that may be used"))
}

const fn existing(overwrite: bool) -> Existing {
    if overwrite { Existing::Replace } else { Existing::Refuse }
}

fn suggest_overwrite(failure: Failure) -> Failure {
    match failure {
        Failure::File { error: error @ (FileErrorKind::FileExists | FileErrorKind::FileChanged), message } => {
            let message = format!("{message}; use another path, or pass overwrite: true only if the user agrees to lose the existing contents");
            Failure::File { error, message }
        }
        other => other,
    }
}

fn shown(name: &Path) -> String {
    name.display().to_string()
}

fn digest(contents: &[u8]) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(contents)
}
