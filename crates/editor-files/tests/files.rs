#![cfg(test)]

use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::Barrier,
    thread,
};

use editor_core::Project;
use editor_files::{Existing, Failure, read, read_file, read_project, write};
use tempfile::TempDir;

const LIMIT: u64 = 16 * 1024 * 1024;

fn directory() -> TempDir {
    tempfile::tempdir().expect("a temporary directory")
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(directory).expect("list").map(|entry| entry.expect("entry").file_name().into_string().expect("UTF-8")).collect();
    names.sort();
    names
}

fn kind<T: std::fmt::Debug>(result: Result<T, Failure>) -> String {
    let json = serde_json::to_value(result.expect_err("a failure")).expect("JSON");
    json["error"].as_str().expect("a kind").to_owned()
}

#[test]
fn req_015_an_existing_file_is_replaced_only_on_request() {
    let directory = directory();
    let path = directory.path().join("a");
    write(&path, "a file", b"first", Existing::Refuse).expect("a new file");
    let refused = write(&path, "a file", b"second", Existing::Refuse).expect_err("a taken name");
    assert_eq!(serde_json::to_string(&refused).expect("JSON"), r#"{"error":"FileExists","message":"a file already exists"}"#, "the reason");
    assert_eq!(fs::read(&path).expect("read"), b"first", "the file is kept");
    write(&path, "a file", b"second", Existing::Replace).expect("a replacement");
    assert_eq!((fs::read(&path).expect("read"), names(directory.path())), (b"second".to_vec(), vec!["a".into()]), "only the new contents remain");
}

#[test]
fn req_015_of_many_writers_of_one_new_name_only_the_first_succeeds() {
    for _ in 0..50 {
        let directory = directory();
        let path = directory.path().join("a");
        let start = Barrier::new(8);
        let results = thread::scope(|scope| {
            let writers: Vec<_> = (0..8u8)
                .map(|writer| {
                    let (path, start) = (&path, &start);
                    scope.spawn(move || {
                        start.wait();
                        write(path, "a file", &[writer], Existing::Refuse)
                    })
                })
                .collect();
            writers.into_iter().map(|writer| writer.join().expect("no panic")).collect::<Vec<_>>()
        });
        let winners: Vec<_> = (0..8u8).filter(|&writer| results[usize::from(writer)].is_ok()).collect();
        assert_eq!(winners.len(), 1, "one writer creates the file");
        assert_eq!(fs::read(&path).expect("read"), winners, "no other writer replaces it");
        assert_eq!(names(directory.path()), ["a"], "no temporary file remains");
    }
}

#[test]
fn req_015_refuses_a_directory_and_a_missing_parent_without_leaving_files() {
    let directory = directory();
    fs::create_dir(directory.path().join("folder")).expect("a folder");
    for existing in [Existing::Refuse, Existing::Replace] {
        for name in ["folder", "missing/a", ".", "new/"] {
            assert_eq!(kind(write(&directory.path().join(name), "a file", b"x", existing)), "FileAccess", "{name}");
        }
    }
    assert_eq!(names(directory.path()), ["folder"], "nothing is created");
    assert_eq!(names(&directory.path().join("folder")), [""; 0], "nothing is created inside");
}

#[test]
fn req_027_reading_stops_at_the_byte_limit_even_without_an_end() {
    assert_eq!(read(io::repeat(b' ').take(LIMIT), "input").expect("exactly the limit").len() as u64, LIMIT, "16 MiB");
    assert_eq!(kind(read(io::repeat(b' ').take(LIMIT + 1), "input")), "ResourceLimit", "one byte more");
    let endless = read(io::repeat(b' '), "input").expect_err("an endless input");
    assert_eq!(endless.to_string(), "input: the input exceeds a resource limit", "the reason names the input");
}

#[test]
fn req_027_reading_a_project_names_the_file_in_every_failure() {
    let directory = directory();
    let project = Project::new("Star", 2, 1, &[[0; 4]]).expect("a project");
    for (name, contents, error) in [
        ("good", project.to_json().expect("save").into_bytes(), None),
        ("broken", b"{".to_vec(), Some("InvalidJson")),
        ("newer", br#"{"schema_version":4}"#.to_vec(), Some("UnsupportedFormat")),
        ("large", vec![b' '; LIMIT as usize + 1], Some("ResourceLimit")),
    ] {
        let path = directory.path().join(name);
        fs::write(&path, contents).expect("write");
        let result = read_project(&path);
        let Some(error) = error else {
            assert_eq!(result.expect("a valid project"), project, "{name}");
            continue;
        };
        let failure = result.expect_err(name);
        assert!(failure.to_string().starts_with(&format!("{}: ", path.display())), "{failure}");
        assert_eq!(kind::<()>(Err(failure)), error, "{name}");
    }
    assert_eq!(kind(read_file(&directory.path().join("absent"), "a file")), "FileAccess", "a missing file");
    assert_eq!(kind(read_file(directory.path(), "a file")), "FileAccess", "a directory");
}

#[cfg(unix)]
mod unix {
    use std::{
        fs::{self, Permissions},
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
        process::Command,
    };

    use super::{Existing, directory, kind, names, read_file, write};

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }

    #[test]
    fn req_015_replacing_through_links_keeps_them_and_their_directory() {
        let directory = directory();
        let at = |name: &str| directory.path().join(name);
        fs::create_dir(at("real")).expect("a folder");
        fs::write(at("real/a"), "first").expect("write");
        symlink("real/a", at("near")).expect("a link");
        symlink("near", at("far")).expect("a link to a link");
        assert_eq!(kind(write(&at("far"), "a file", b"second", Existing::Refuse)), "FileExists", "a link is an existing name");
        write(&at("far"), "a file", b"second", Existing::Replace).expect("replace the target");
        assert_eq!(fs::read(at("real/a")).expect("read"), b"second", "the target is replaced");
        assert_eq!([at("far"), at("near")].map(|link| fs::read_link(link).expect("still a link")), ["near".into(), "real/a".into()] as [std::path::PathBuf; 2]);
        assert_eq!((names(directory.path()), names(&at("real"))), (vec!["far".into(), "near".into(), "real".into()], vec!["a".into()]), "no temporary files");
    }

    #[test]
    fn req_015_refuses_links_that_lead_nowhere_or_round_in_a_circle() {
        let directory = directory();
        let at = |name: &str| directory.path().join(name);
        symlink("absent", at("dangling")).expect("a link");
        symlink("circle", at("circle")).expect("a link");
        for name in ["dangling", "circle"] {
            assert_eq!(kind(write(&at(name), "a file", b"x", Existing::Refuse)), "FileExists", "{name} takes the name");
            assert_eq!(kind(write(&at(name), "a file", b"x", Existing::Replace)), "FileAccess", "{name} has no file to replace");
        }
        assert_eq!(names(directory.path()), ["circle", "dangling"], "nothing is created");
    }

    #[test]
    fn req_015_a_new_file_gets_the_usual_permissions_and_a_replaced_one_keeps_its_own() {
        let directory = directory();
        let at = |name: &str| directory.path().join(name);
        fs::write(at("usual"), "").expect("a file made by the standard library");
        write(&at("new"), "a file", b"x", Existing::Refuse).expect("a new file");
        assert_eq!(mode(&at("new")), mode(&at("usual")), "the umask decides");
        for permissions in [0o600, 0o664, 0o755] {
            fs::set_permissions(at("new"), Permissions::from_mode(permissions)).expect("set");
            write(&at("new"), "a file", b"y", Existing::Replace).expect("a replacement");
            assert_eq!(mode(&at("new")), permissions, "kept");
        }
    }

    #[test]
    fn req_015_a_protected_file_or_directory_stays_as_it_is() {
        let directory = directory();
        let folder = directory.path().join("folder");
        let file = folder.join("a");
        fs::create_dir(&folder).expect("a folder");
        fs::write(&file, "first").expect("write");
        for (path, writable, protected) in [(&file, 0o644, 0o444), (&folder, 0o755, 0o555)] {
            fs::set_permissions(path, Permissions::from_mode(protected)).expect("protect");
            let result = write(&file, "a file", b"second", Existing::Replace);
            fs::set_permissions(path, Permissions::from_mode(writable)).expect("unprotect");
            assert_eq!(kind(result), "FileAccess", "{}", path.display());
        }
        assert_eq!((fs::read(&file).expect("read"), names(&folder)), (b"first".to_vec(), vec!["a".into()]), "nothing changed");
    }

    #[test]
    fn req_015_refuses_devices_and_pipes_without_waiting_on_them() {
        let directory = directory();
        let pipe = directory.path().join("pipe");
        assert!(Command::new("mkfifo").arg(&pipe).status().expect("mkfifo").success(), "a named pipe");
        for path in [&pipe, Path::new("/dev/null")] {
            for existing in [Existing::Refuse, Existing::Replace] {
                assert_eq!(kind(write(path, "a file", b"x", existing)), "FileAccess", "{}", path.display());
            }
        }
        assert_eq!(kind(read_file(Path::new("/dev/zero"), "a file")), "ResourceLimit", "a file without an end");
    }
}
