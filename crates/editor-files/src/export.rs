use std::{fs, io::ErrorKind, path::PathBuf};

use editor_core::{EditorError, MapExport, Rejection, Sheet};

use crate::{Completed, Existing, Failure, FileErrorKind, PROJECT_EXTENSION, Place, cannot_write, parse_project, read_file};

/// Puts the PNG in `png` and its coordinates beside it with `.json` instead of `.png`, and returns the name of those.
/// Links, projects and anything but regular files are never replaced. Both stay as they were unless the PNG could take its name.
pub fn write_sheet(png: &Place, sheet: &Sheet, existing: Existing) -> Result<PathBuf, Failure> {
    let stem = png.stem(".png", "a sheet")?;
    let [image, json] = [format!("{stem}.png"), format!("{stem}.json")];
    if json.to_lowercase().ends_with(PROJECT_EXTENSION) {
        return Err(png.refused(&format!("would put the coordinates in {json}, a name for projects; use another name")));
    }
    let contents = || Ok(vec![sheet.to_png()?, sheet.to_json(&image)?.into_bytes()]);
    write_beside(png, &[image.clone(), json.clone()], existing, contents)?;
    Ok(png.name.with_file_name(json))
}

/// Puts the map in `tmj` and its pictures beside it, and returns the names of those: first the whole map, then the tiles.
/// Links, projects and anything but regular files are never replaced. All stay as they were unless the first picture could take its name.
pub fn write_map(tmj: &Place, map: &MapExport, existing: Existing) -> Result<Vec<PathBuf>, Failure> {
    let stem = tmj.stem(".tmj", "a map")?;
    let mut names = map.file_names(stem);
    write_beside(tmj, &names, existing, || map.contents(stem))?;
    names.pop();
    Ok(names.iter().map(|name| tmj.name.with_file_name(name)).collect())
}

fn write_beside(asked: &Place, names: &[String], existing: Existing, contents: impl FnOnce() -> Result<Vec<Vec<u8>>, Rejection>) -> Result<(), Failure> {
    let places: Vec<_> = names.iter().map(|name| Place { path: asked.path.with_file_name(name), name: asked.name.with_file_name(name) }).collect();
    let taken = places.iter().map(Place::is_taken).collect::<Result<Vec<_>, _>>()?;
    let in_the_way: Vec<_> = places.iter().zip(&taken).filter_map(|(place, is_taken)| is_taken.then_some(place)).collect();
    if existing == Existing::Refuse && !in_the_way.is_empty() {
        let message = format!("{} already {}", listed(&in_the_way), if in_the_way.len() == 1 { "exists" } else { "exist" });
        return Err(Failure::File { error: FileErrorKind::FileExists, message });
    }
    let mut files = Vec::new();
    for ((place, is_taken), contents) in places.iter().zip(taken).zip(contents()?) {
        files.push((place, place.complete(&contents, is_taken)?));
    }
    publish(files)
}

impl Place {
    fn stem(&self, extension: &str, kind: &str) -> Result<&str, Failure> {
        let name = self.path.file_name().and_then(|name| name.to_str());
        name.and_then(|name| name.strip_suffix(extension))
            .filter(|stem| !stem.is_empty())
            .ok_or_else(|| self.refused(&format!("is no name for {kind}; use a name that ends in {extension}")))
    }

    fn is_taken(&self) -> Result<bool, Failure> {
        let name = self.name.display();
        match fs::symlink_metadata(&self.path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(cannot_write(name, error)),
            Ok(metadata) if !metadata.is_file() => return Err(self.refused("is not a regular file; use another name")),
            Ok(_) => {}
        }
        match read_file(&self.path, &name).and_then(|contents| parse_project(&contents, &name)) {
            Ok(_) | Err(Failure::Core(Rejection { error: EditorError::UnsupportedFormat, .. })) => Err(self.refused("is a project; use another name")),
            Err(Failure::Core(_)) => Ok(true),
            Err(failure) => Err(failure),
        }
    }

    fn complete(&self, contents: &[u8], is_taken: bool) -> Result<Completed, Failure> {
        let existing = if is_taken { Existing::Replace } else { Existing::Refuse };
        Completed::new(&self.path, contents, existing).map_err(|error| cannot_write(self.name.display(), error))
    }

    fn refused(&self, reason: &str) -> Failure {
        Failure::refused(self.name.display(), reason)
    }
}

fn publish(files: Vec<(&Place, Completed)>) -> Result<(), Failure> {
    let mut written = Vec::new();
    for (place, file) in files {
        file.take_name().map_err(|error| {
            let name = place.name.display();
            if written.is_empty() {
                return cannot_write(name, error);
            }
            let verb = if written.len() == 1 { "was" } else { "were" };
            cannot_write(format!("{} {verb} written before this failed, so the files may not match: {name}", listed(&written)), error)
        })?;
        written.push(place);
    }
    Ok(())
}

fn listed(places: &[&Place]) -> String {
    let names: Vec<_> = places.iter().map(|place| place.name.display().to_string()).collect();
    match names.split_last() {
        Some((last, others)) if !others.is_empty() => format!("{} and {last}", others.join(", ")),
        _ => names.concat(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const TOWN: [&str; 3] = ["town.png", "town-tiles-1.png", "town.tmj"];

    fn publish_after(interruption: impl Fn(&Path), before: &[(&str, &str)]) -> (Failure, Vec<(String, String)>, String) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        for (name, contents) in before {
            fs::write(directory.path().join(name), contents).expect("write");
        }
        let outputs = TOWN.map(|name| Place { path: directory.path().join(name), name: name.into() });
        let files = outputs.iter().map(|output| (output, output.complete(b"new", !before.is_empty()).expect("complete"))).collect();
        interruption(directory.path());
        let failure = publish(files).expect_err("an interruption");
        let mut after: Vec<_> = fs::read_dir(directory.path())
            .expect("list")
            .map(|entry| entry.expect("entry"))
            .map(|entry| (entry.file_name().into_string().expect("UTF-8"), fs::read_to_string(entry.path()).unwrap_or_else(|_| "a folder".into())))
            .collect();
        after.sort();
        let message = failure.to_string();
        (failure, after, message)
    }

    fn entries(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        entries.iter().map(|&(name, contents)| (name.to_owned(), contents.to_owned())).collect()
    }

    fn made_meanwhile(name: &str) -> impl Fn(&Path) {
        move |folder| fs::write(folder.join(name), "other").expect("write")
    }

    #[test]
    fn req_018_and_021_when_a_later_file_fails_the_error_says_which_were_written() {
        for (taken, written, after) in [
            ("town-tiles-1.png", "town.png was", &[("town-tiles-1.png", "other"), ("town.png", "new")][..]),
            ("town.tmj", "town.png and town-tiles-1.png were", &[("town-tiles-1.png", "new"), ("town.png", "new"), ("town.tmj", "other")]),
        ] {
            let (failure, left, message) = publish_after(made_meanwhile(taken), &[]);
            assert!(matches!(failure, Failure::File { error: FileErrorKind::FileExists, .. }), "a file made meanwhile is kept");
            assert_eq!(left, entries(after));
            assert_eq!(message, format!("{written} written before this failed, so the files may not match: {taken} already exists"));
        }

        let replace_by_folder = |folder: &Path| {
            fs::remove_file(folder.join("town.tmj")).expect("remove");
            fs::create_dir(folder.join("town.tmj")).expect("a folder");
        };
        let (failure, after, message) = publish_after(replace_by_folder, &TOWN.map(|name| (name, "old")));
        assert!(matches!(failure, Failure::File { error: FileErrorKind::FileAccess, .. }), "{message}");
        assert_eq!(after, entries(&[("town-tiles-1.png", "new"), ("town.png", "new"), ("town.tmj", "a folder")]));
        assert!(message.starts_with("town.png and town-tiles-1.png were written before this failed, so the files may not match: town.tmj: "), "{message}");
    }

    #[test]
    fn req_018_and_021_when_the_first_file_cannot_take_its_name_none_changes() {
        let (failure, after, message) = publish_after(made_meanwhile("town.png"), &[]);
        assert!(matches!(failure, Failure::File { error: FileErrorKind::FileExists, .. }));
        assert_eq!((after, message.as_str()), (entries(&[("town.png", "other")]), "town.png already exists"));
    }
}
