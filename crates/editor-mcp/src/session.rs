use std::{
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    path::{Path, PathBuf},
};

use editor_core::{Editor, EditorError, EditorState, LayerId, Operation, Project, Read, Reading, Refusal, Rejection};
use editor_files::{Existing, Failure, FileErrorKind, parse_project, read_file, write};
use serde::Serialize;

use crate::{
    folder::{Folder, Place, access},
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
        opened(&mut self.opened)?.read(read)
    }

    pub fn change(&mut self, revision: &str, change: Change) -> Result<Answer, Reason> {
        let opened = opened(&mut self.opened)?;
        let editor = &mut opened.editor;
        editor.expect_revision(revision)?;
        let below_added = if let Change::Edit(Operation::AddLayer { above, .. }) = change { Some(above) } else { None };
        let color_index = matches!(change, Change::Edit(Operation::AddColor { .. })).then(|| editor.project().colors().len());
        match change {
            Change::Edit(operation) => operation.apply(editor)?,
            Change::History(HistoryTool::Undo {}) => editor.undo()?,
            Change::History(HistoryTool::Redo {}) => editor.redo()?,
            Change::Save(SaveTool::SaveProject { path, overwrite }) => return opened.save(allowed(self.folder.as_ref())?, path, overwrite),
        };
        let layer_id = below_added.and_then(|below| editor.project().layers().iter().skip_while(|layer| layer.id != below).nth(1)).map(|added| added.id);
        Ok(Answer::Changed { state: editor.state(), layer_id, color_index })
    }

    /// `session_number` is a new random number that tells the revisions of the opened project from those of every other one.
    pub fn open(&mut self, tool: OpenTool, session_number: u32) -> Result<Answer, Reason> {
        let (OpenTool::CreateProject { discard_changes, .. } | OpenTool::OpenProject { discard_changes, .. }) = tool;
        if !discard_changes && self.opened.as_ref().is_some_and(Opened::has_unsaved_changes) {
            return Err(Reason::Session {
                error: SessionError::UnsavedChanges,
                message: "the open project has unsaved changes; save them with save_project, or pass discard_changes: true only if the user agrees to lose them",
            });
        }
        let (project, file) = match tool {
            OpenTool::CreateProject { name, width, height, palette, .. } => (Project::new(&name, width, height, &palette)?, None),
            OpenTool::OpenProject { path, .. } => {
                let place = allowed(self.folder.as_ref())?.find(Path::new(&path))?;
                if !place.exists {
                    return Err(access(format!("{path} does not exist; use the path of an existing file")).into());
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
        let place = folder.find(&asked)?;
        let own = self.file.as_ref().filter(|file| place.exists && file.name == place.name);
        let existing = match own {
            _ if overwrite => Existing::Replace,
            Some(file) if file.is_unchanged(&place) => Existing::Replace,
            Some(_) => return Err(taken(FileErrorKind::FileChanged, &place.name, "was changed outside since it was opened or last saved").into()),
            None => Existing::Refuse,
        };
        let contents = self.editor.project().to_json()?;
        write(&place.path, place.name.display(), contents.as_bytes(), existing).map_err(|failure| match failure {
            Failure::File { error: error @ FileErrorKind::FileExists, .. } => taken(error, &place.name, "already exists"),
            other => other,
        })?;
        let path = shown(&place.name);
        self.file = Some(OwnFile::new(place, contents.as_bytes()));
        self.saved_revision = self.editor.revision();
        Ok(Answer::Saved { revision: self.editor.revision_token(), path })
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
        #[serde(skip_serializing_if = "Option::is_none")]
        layer_id: Option<LayerId>,
        #[serde(skip_serializing_if = "Option::is_none")]
        color_index: Option<usize>,
    },
    Saved {
        revision: String,
        path: String,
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
        message: "a chiyogami page is connected, so only the project in that page can be read and nothing can be changed or saved; to go on here, ask the user to press Disconnect in the page, then call get_project",
    };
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
    folder.ok_or_else(|| access("files are not available; ask the user to start chiyogami-mcp with --dir and the directory that may be used".into()))
}

fn taken(error: FileErrorKind, name: &Path, reason: &str) -> Failure {
    let message = format!("{} {reason}; save to another path, or pass overwrite: true only if the user agrees to lose what is in the file", shown(name));
    Failure::File { error, message }
}

fn shown(name: &Path) -> String {
    name.display().to_string()
}

fn digest(contents: &[u8]) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(contents)
}
