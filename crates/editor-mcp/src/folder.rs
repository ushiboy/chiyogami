use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf, absolute},
};

use editor_files::{Failure, FileErrorKind};

const EXTENSION: &str = ".chiyogami.json";

/// The one directory whose files may be opened and written. Its answers never tell whether something outside it exists.
pub struct Folder {
    given: PathBuf,
    real: PathBuf,
}

/// `name` is `path` counted from the folder.
pub struct Place {
    pub name: PathBuf,
    pub path: PathBuf,
}

impl Folder {
    pub fn new(path: &Path) -> io::Result<Self> {
        let real = fs::canonicalize(path)?;
        if !real.is_dir() {
            return Err(io::Error::other("not a directory"));
        }
        Ok(Self { given: absolute(path)?, real })
    }

    /// Where a path to a project leads once every link is followed.
    pub fn find_project(&self, asked: &Path) -> Result<Place, Failure> {
        let place = self.place(asked, self.follow(asked, self.find(asked)?.path)?)?;
        if !place.name.to_string_lossy().ends_with(EXTENSION) {
            return Err(refused(asked, &format!("is not a project file; use a name that ends in {EXTENSION}")));
        }
        if place.path.exists() && !place.path.is_file() {
            return Err(refused(asked, "is not a regular file; use another path"));
        }
        Ok(place)
    }

    /// Follows the links to the directory of the file, but leaves one in place of the file itself.
    pub fn find(&self, asked: &Path) -> Result<Place, Failure> {
        let inside = if asked.is_absolute() {
            [&self.given, &self.real].into_iter().find_map(|root| asked.strip_prefix(root).ok()).ok_or_else(|| outside(asked))?
        } else {
            asked
        };
        let (Some(parent), Some(name)) = (inside.parent(), inside.file_name()) else {
            return Err(refused(asked, "names no file; use a name such as hero.chiyogami.json for a project or walk.png for a sheet"));
        };
        let mut directory = self.real.clone();
        for component in parent.components() {
            directory = self.follow(asked, directory.join(component))?;
            if !directory.exists() {
                return Err(refused(asked, "is in a directory that does not exist; use an existing directory"));
            }
        }
        self.place(asked, directory.join(name))
    }

    fn follow(&self, asked: &Path, path: PathBuf) -> Result<PathBuf, Failure> {
        match fs::canonicalize(&path) {
            Ok(real) if real.starts_with(&self.real) => Ok(real),
            Err(_) if fs::symlink_metadata(&path).is_err_and(|error| error.kind() == ErrorKind::NotFound) => Ok(path),
            _ => Err(outside(asked)),
        }
    }

    fn place(&self, asked: &Path, path: PathBuf) -> Result<Place, Failure> {
        Ok(Place { name: path.strip_prefix(&self.real).map_err(|_| outside(asked))?.into(), path })
    }
}

pub const fn access(message: String) -> Failure {
    Failure::File { error: FileErrorKind::FileAccess, message }
}

fn outside(asked: &Path) -> Failure {
    refused(asked, "cannot be reached inside the directory given with --dir; use a path inside it")
}

fn refused(asked: &Path, reason: &str) -> Failure {
    access(format!("{} {reason}", asked.display()))
}
