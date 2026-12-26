use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf, absolute},
};

use editor_files::{Failure, FileErrorKind};

const EXTENSION: &str = ".chiyogami.json";

/// The one directory whose project files may be opened and saved.
pub struct Folder {
    given: PathBuf,
    real: PathBuf,
}

/// Where a path leads once every link is followed. `name` is `path` counted from the folder.
pub struct Place {
    pub name: PathBuf,
    pub path: PathBuf,
    pub exists: bool,
}

impl Folder {
    pub fn new(path: &Path) -> io::Result<Self> {
        let real = fs::canonicalize(path)?;
        if !real.is_dir() {
            return Err(io::Error::other("not a directory"));
        }
        Ok(Self { given: absolute(path)?, real })
    }

    /// Never tells whether something outside the folder exists.
    pub fn find(&self, asked: &Path) -> Result<Place, Failure> {
        let refuse = |reason: &str| access(format!("{} {reason}", asked.display()));
        let outside = || refuse("cannot be reached inside the directory given with --dir; use a path inside it");
        let inside =
            if asked.is_absolute() { [&self.given, &self.real].into_iter().find_map(|root| asked.strip_prefix(root).ok()).ok_or_else(outside)? } else { asked };
        let mut path = self.real.clone();
        let mut exists = true;
        for component in inside.components() {
            if !exists {
                return Err(refuse("is in a directory that does not exist; use an existing directory"));
            }
            let next = path.join(component);
            path = match fs::canonicalize(&next) {
                Ok(real) if real.starts_with(&self.real) => real,
                Err(_) if fs::symlink_metadata(&next).is_err_and(|error| error.kind() == ErrorKind::NotFound) => {
                    exists = false;
                    next
                }
                _ => return Err(outside()),
            };
        }
        if !path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(EXTENSION)) {
            return Err(refuse(&format!("is not a project file; use a name that ends in {EXTENSION}")));
        }
        if exists && !path.is_file() {
            return Err(refuse("is not a regular file; use another path"));
        }
        Ok(Place { name: path.strip_prefix(&self.real).map_err(|_| outside())?.into(), path, exists })
    }
}

pub const fn access(message: String) -> Failure {
    Failure::File { error: FileErrorKind::FileAccess, message }
}
