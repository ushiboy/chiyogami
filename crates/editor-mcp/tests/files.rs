#![cfg(test)]

#[path = "common/calls.rs"]
mod calls;
mod common;
#[path = "../../editor-core/tests/common/ids.rs"]
mod ids;

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

use calls::{at_revision, bottom, edit, failure, new_project, success};
use common::{Client, connect};
use editor_core::Project;
use editor_files::read_project;
use ids::known_project;
use serde_json::{Value, json};
use tempfile::TempDir;

const STAR: &str = "star.chiyogami.json";
const LIMIT: usize = 16 * 1024 * 1024;

async fn connect_to(folder: &Path) -> Client {
    connect(&["--dir", folder.to_str().expect("UTF-8")]).await
}

async fn folder_and_client() -> (TempDir, Client) {
    let folder = tempfile::tempdir().expect("a temporary directory");
    let client = connect_to(folder.path()).await;
    (folder, client)
}

async fn project(client: &Client) -> Value {
    success(client, "get_project", &json!({})).await
}

async fn create(client: &Client) {
    let mut arguments = new_project();
    arguments["discard_changes"] = true.into();
    success(client, "create_project", &arguments).await;
}

async fn draw(client: &Client, x: u32) {
    let layer = bottom(&project(client).await).clone();
    edit(client, "flood_fill", json!({"layer": layer, "at": [x, 0], "color": 1})).await;
}

async fn save(client: &Client, arguments: Value) -> Value {
    edit(client, "save_project", arguments).await
}

async fn refused(client: &Client, tool: &str, mut arguments: Value) -> Value {
    let before = project(client).await;
    if tool == "save_project" {
        arguments = at_revision(arguments, &before["revision"]);
    }
    let error = failure(client, tool, &arguments).await;
    assert_eq!(error["revision"], before["revision"], "{tool} {arguments}: the refusal gives the current revision");
    assert_eq!(project(client).await, before, "{tool} {arguments}: the open project is kept");
    error
}

fn message(error: &Value) -> &str {
    error["message"].as_str().expect("a message")
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder).expect("list").map(|entry| entry.expect("entry").file_name().into_string().expect("UTF-8")).collect();
    names.sort();
    names
}

fn stored(name: &str) -> String {
    known_project(&Project::new(name, 3, 2, &[[0; 4], [9, 9, 9, 255]]).expect("a project")).to_json().expect("JSON")
}

#[tokio::test]
async fn req_028_saving_over_a_file_changed_outside_is_refused_and_keeps_it() {
    let (folder, client) = folder_and_client().await;
    let file = folder.path().join(STAR);
    fs::write(&file, stored("Star")).expect("write");
    success(&client, "open_project", &json!({"path": STAR})).await;
    draw(&client, 0).await;
    fs::write(&file, stored("Moon")).expect("write");
    for arguments in [json!({}), json!({"path": STAR}), json!({"overwrite": false})] {
        let error = refused(&client, "save_project", arguments).await;
        assert_eq!(error["error"], "FileChanged", "{error}");
        assert!(["another path", "overwrite: true", "user"].iter().all(|way| message(&error).contains(way)), "what to do next: {error}");
        assert_eq!(fs::read_to_string(&file).expect("read"), stored("Moon"), "the outside change of the same length is kept");
    }
    save(&client, json!({"overwrite": true})).await;
    assert_eq!(read_project(&file).expect("a project").name(), "Star", "replaced on request");
    draw(&client, 0).await;
    save(&client, json!({})).await;
}

#[tokio::test]
async fn req_012_a_saved_project_can_be_checked_by_the_command_line_and_opened_again() {
    let (folder, client) = folder_and_client().await;
    create(&client).await;
    draw(&client, 0).await;
    let edited = project(&client).await;
    assert_eq!((&edited["path"], &edited["unsaved_changes"]), (&Value::Null, &json!(true)), "not saved anywhere");
    assert_eq!(save(&client, json!({"path": STAR})).await, json!({"revision": edited["revision"], "path": STAR}), "saving keeps the revision");
    let saved = project(&client).await;
    assert_eq!(json!([saved["path"], saved["unsaved_changes"], saved["can_undo"]]), json!([STAR, false, true]), "the history stays");
    let file = read_project(&folder.path().join(STAR)).expect("what chiyogami validate reads");
    assert_eq!((file.name(), file.pixels(editor_core::CelPosition::FIRST).expect("a layer")), ("Star", &[1; 6][..]), "the drawing");

    edit(&client, "undo", json!({})).await;
    assert_eq!(project(&client).await["unsaved_changes"], true, "undone after saving");
    let opened = success(&client, "open_project", &json!({"path": STAR, "discard_changes": true})).await;
    assert_eq!(json!([opened["name"], opened["path"], opened["unsaved_changes"], opened["can_undo"]]), json!(["Star", STAR, false, false]), "a fresh start");
    assert_ne!(opened["revision"], saved["revision"], "revisions of the time before do not fit");
    let rows = success(&client, "get_pixels", &json!({"layer": bottom(&opened), "x": 0, "y": 0, "width": 3, "height": 2})).await["rows"].clone();
    assert_eq!(rows, json!(["010101", "010101"]), "the saved drawing");
}

#[tokio::test]
async fn req_012_a_project_written_by_other_tools_opens() {
    let (folder, client) = folder_and_client().await;
    let compact = stored("Browser");
    let spaced = serde_json::to_string_pretty(&serde_json::from_str::<Value>(&compact).expect("JSON")).expect("JSON");
    let mut other = json!("00000000-0");
    for (name, contents) in [("compact.chiyogami.json", compact), ("spaced.chiyogami.json", spaced)] {
        fs::write(folder.path().join(name), contents).expect("write");
        let opened = success(&client, "open_project", &json!({"path": name})).await;
        assert_eq!(opened["name"], "Browser", "opened");
        let stale = failure(&client, "undo", &json!({"expected_revision": other})).await;
        assert_eq!((&stale["error"], &stale["revision"]), (&json!("RevisionConflict"), &opened["revision"]), "a revision of the file opened before");
        other = opened["revision"].clone();
        draw(&client, 0).await;
        save(&client, json!({})).await;
    }
}

#[tokio::test]
async fn req_012_saving_goes_on_in_the_file_saved_last() {
    let (folder, client) = folder_and_client().await;
    create(&client).await;
    let error = refused(&client, "save_project", json!({})).await;
    assert_eq!(error["error"], "InvalidInput", "a new project has no file yet");
    assert!(message(&error).contains("path"), "it asks for one: {error}");
    save(&client, json!({"path": STAR})).await;
    let first = fs::read(folder.path().join(STAR)).expect("read");
    draw(&client, 0).await;
    assert_eq!(save(&client, json!({"path": "second.chiyogami.json"})).await["path"], "second.chiyogami.json", "saved under another name");
    draw(&client, 1).await;
    edit(&client, "set_pixels", json!({"layer": bottom(&project(&client).await), "x": 0, "y": 0, "rows": ["00"]})).await;
    assert_eq!(save(&client, json!({})).await["path"], "second.chiyogami.json", "the later file goes on");
    assert_eq!(fs::read(folder.path().join(STAR)).expect("read"), first, "the earlier one is left alone");
    let second = read_project(&folder.path().join("second.chiyogami.json")).expect("a project");
    assert_eq!(second.pixels(editor_core::CelPosition::FIRST).expect("a layer"), [0, 1, 1, 1, 1, 1], "the last edit");
    assert_eq!(names(folder.path()), ["second.chiyogami.json", STAR], "no other files");
}

#[tokio::test]
async fn req_028_an_existing_file_is_replaced_only_on_request_and_a_deleted_one_is_made_again() {
    let (folder, client) = folder_and_client().await;
    let other = folder.path().join("other.chiyogami.json");
    fs::write(&other, "not even a project").expect("write");
    create(&client).await;
    draw(&client, 0).await;
    save(&client, json!({"path": STAR})).await;
    draw(&client, 1).await;
    edit(&client, "add_layer", json!({"above": bottom(&project(&client).await)})).await;
    let error = refused(&client, "save_project", json!({"path": "other.chiyogami.json"})).await;
    assert_eq!(error["error"], "FileExists", "{error}");
    assert!(["another path", "overwrite: true", "user"].iter().all(|way| message(&error).contains(way)), "what to do next: {error}");
    assert_eq!(fs::read(&other).expect("read"), b"not even a project", "the file is kept");
    fs::remove_file(folder.path().join(STAR)).expect("remove");
    save(&client, json!({})).await;
    assert_eq!(names(folder.path()), ["other.chiyogami.json", STAR], "the deleted file is made again");
    save(&client, json!({"path": "other.chiyogami.json", "overwrite": true})).await;
    assert_eq!(read_project(&other).expect("a project").layers().len(), 2, "replaced on request");
}

#[tokio::test]
async fn req_028_opening_keeps_unsaved_changes_unless_told_to_discard_them() {
    let (folder, client) = folder_and_client().await;
    fs::write(folder.path().join(STAR), stored("Stored")).expect("write");
    create(&client).await;
    draw(&client, 0).await;
    let error = refused(&client, "open_project", json!({"path": STAR})).await;
    assert_eq!(error["error"], "UnsavedChanges", "{error}");
    assert!(["save_project", "discard_changes: true", "user"].iter().all(|way| message(&error).contains(way)), "what to do next: {error}");
    save(&client, json!({"path": "drawn.chiyogami.json"})).await;
    assert_eq!(success(&client, "open_project", &json!({"path": STAR})).await["name"], "Stored", "nothing is lost after saving");
}

#[tokio::test]
async fn req_028_a_file_that_cannot_be_opened_keeps_the_open_project() {
    let (folder, client) = folder_and_client().await;
    create(&client).await;
    draw(&client, 0).await;
    let at = |name: &str| folder.path().join(format!("{name}.chiyogami.json"));
    fs::write(at("broken"), "{").expect("write");
    fs::write(at("newer"), r#"{"schema_version":4}"#).expect("write");
    fs::write(at("large"), vec![b' '; LIMIT + 1]).expect("write");
    fs::create_dir(at("folder")).expect("a folder");
    for (name, error) in
        [("broken", "InvalidJson"), ("newer", "UnsupportedFormat"), ("large", "ResourceLimit"), ("folder", "FileAccess"), ("absent", "FileAccess")]
    {
        let refusal = refused(&client, "open_project", json!({"path": format!("{name}.chiyogami.json"), "discard_changes": true})).await;
        assert_eq!(refusal["error"], error, "{name}: {refusal}");
        assert!(message(&refusal).starts_with(&format!("{name}.chiyogami.json")), "the file is named as in the answers: {refusal}");
    }
}

#[tokio::test]
async fn req_028_only_project_files_in_existing_directories_are_used() {
    let (folder, client) = folder_and_client().await;
    create(&client).await;
    draw(&client, 0).await;
    fs::write(folder.path().join("notes.json"), "private notes").expect("write");
    for path in ["notes.json", "new.json", "star.chiyogami.json.bak", "STAR.CHIYOGAMI.JSON", "star", "", "."] {
        for tool in ["open_project", "save_project"] {
            let error = refused(&client, tool, forced(tool, path)).await;
            assert_eq!(error["error"], "FileAccess", "{tool} {path:?}: {error}");
            assert!(message(&error).contains(".chiyogami.json"), "the name to use: {error}");
            assert!(!message(&error).contains("private"), "no contents: {error}");
        }
    }
    let error = refused(&client, "save_project", forced("save_project", "missing/star.chiyogami.json")).await;
    assert_eq!(error["error"], "FileAccess", "no directories are made: {error}");
    assert_eq!(names(folder.path()), ["notes.json"], "nothing is written");
    fs::create_dir(folder.path().join("deep")).expect("a folder");
    let path = Path::new("deep").join(STAR);
    assert_eq!(save(&client, json!({"path": format!("deep/../deep/./{STAR}")})).await["path"], path.to_str().expect("UTF-8"), "a directory inside");
}

#[tokio::test]
async fn req_028_without_an_allowed_directory_projects_are_only_kept_in_memory() {
    let client = connect(&[]).await;
    create(&client).await;
    draw(&client, 0).await;
    for tool in ["open_project", "save_project"] {
        let error = refused(&client, tool, forced(tool, STAR)).await;
        assert_eq!(error["error"], "FileAccess", "{error}");
        assert!(message(&error).contains("--dir"), "how the user allows it: {error}");
    }
}

#[test]
fn req_028_the_server_starts_only_with_one_directory_that_exists() {
    let folder = tempfile::tempdir().expect("a temporary directory");
    let file = folder.path().join("file");
    fs::write(&file, "").expect("write");
    let (folder, absent, file) = (folder.path(), folder.path().join("absent"), file.as_path());
    let flag = Path::new("--dir");
    for (arguments, reason) in [
        (vec![flag], "usage"),
        (vec![flag, folder, flag, folder], "usage"),
        (vec![flag, &absent], "absent"),
        (vec![flag, file], "not a directory"),
        (vec![flag, Path::new("")], "--dir"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_chiyogami-mcp")).args(&arguments).stdin(Stdio::null()).output().expect("run");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8");
        assert!(!output.status.success() && stderr.contains(reason), "{arguments:?}: {stderr}");
        assert_eq!(output.stdout, b"", "nothing is said to the client");
    }
}

fn forced(tool: &str, path: &str) -> Value {
    json!({"path": path, if tool == "open_project" { "discard_changes" } else { "overwrite" }: true})
}

#[cfg(unix)]
mod unix {
    use std::{
        collections::HashSet,
        fs::Permissions,
        os::unix::fs::{PermissionsExt, symlink},
        path::PathBuf,
    };

    use super::*;

    #[tokio::test]
    async fn req_028_nothing_outside_the_allowed_directory_is_opened_saved_or_revealed() {
        let place = tempfile::tempdir().expect("a temporary directory");
        let at = |name: &str| place.path().join(name);
        for folder in ["allowed", "outside", "allowed-too"] {
            fs::create_dir(at(folder)).expect("a folder");
            fs::write(at(folder).join("secret.chiyogami.json"), stored("Secret")).expect("write");
        }
        fs::remove_file(at("allowed/secret.chiyogami.json")).expect("remove");
        fs::write(at("outside/broken.chiyogami.json"), "secret text").expect("write");
        for target in ["secret", "broken", "absent"] {
            symlink(format!("../outside/{target}.chiyogami.json"), at(&format!("allowed/{target}.chiyogami.json"))).expect("a link");
        }
        symlink(at("outside"), at("allowed/away")).expect("a link");
        symlink(at("outside/absent"), at("allowed/nowhere")).expect("a link");
        let before = [names(&at("allowed")), names(&at("outside")), names(&at("allowed-too"))];

        let client = connect_to(&at("allowed")).await;
        create(&client).await;
        draw(&client, 0).await;
        let absolute = |name: &str| at(name).to_str().expect("UTF-8").to_owned();
        let paths = [
            "../outside/secret.chiyogami.json".to_owned(),
            "../outside/absent.chiyogami.json".to_owned(),
            "../absent/secret.chiyogami.json".to_owned(),
            absolute("outside/secret.chiyogami.json"),
            absolute("outside/absent.chiyogami.json"),
            absolute("allowed-too/secret.chiyogami.json"),
            absolute("allowed/../outside/secret.chiyogami.json"),
            "secret.chiyogami.json".to_owned(),
            "broken.chiyogami.json".to_owned(),
            "absent.chiyogami.json".to_owned(),
            "away/secret.chiyogami.json".to_owned(),
            "away/absent.chiyogami.json".to_owned(),
            "nowhere/secret.chiyogami.json".to_owned(),
        ];
        let mut reasons = HashSet::new();
        for path in &paths {
            for tool in ["open_project", "save_project"] {
                let error = refused(&client, tool, forced(tool, path)).await;
                assert_eq!(error["error"], "FileAccess", "{tool} {path}: {error}");
                reasons.insert(message(&error).replace(path, "PATH"));
            }
        }
        assert_eq!(reasons.len(), 1, "what exists outside cannot be told from the reasons: {reasons:?}");
        assert_eq!([names(&at("allowed")), names(&at("outside")), names(&at("allowed-too"))], before, "nothing is created");
        assert_eq!(fs::read_to_string(at("outside/secret.chiyogami.json")).expect("read"), stored("Secret"), "nothing is replaced");
        assert_eq!(fs::read_to_string(at("outside/broken.chiyogami.json")).expect("read"), "secret text", "nothing is replaced");
    }

    #[tokio::test]
    async fn req_028_a_file_without_permission_is_named_without_the_place_of_the_directory() {
        let (folder, client) = folder_and_client().await;
        let file = folder.path().join(STAR);
        fs::write(&file, stored("Star")).expect("write");
        create(&client).await;
        for (tool, path, protected) in [("open_project", &file, 0o000), ("save_project", &file, 0o444), ("save_project", &folder.path().to_owned(), 0o555)] {
            fs::set_permissions(path, Permissions::from_mode(protected)).expect("protect");
            let error = refused(&client, tool, forced(tool, STAR)).await;
            fs::set_permissions(path, Permissions::from_mode(0o755)).expect("unprotect");
            assert_eq!(error["error"], "FileAccess", "{tool}: {error}");
            assert!(message(&error).starts_with(&format!("{STAR}: ")), "the file is named as in the answers: {error}");
            assert!(!error.to_string().contains(folder.path().to_str().expect("UTF-8")), "the directory is not: {error}");
        }
    }

    #[tokio::test]
    async fn req_028_a_file_swapped_for_a_link_after_opening_is_not_followed_outside() {
        let (folder, client) = folder_and_client().await;
        let outside = tempfile::tempdir().expect("a temporary directory");
        let secret = outside.path().join(STAR);
        for file in [&secret, &folder.path().join(STAR)] {
            fs::write(file, stored("Star")).expect("write");
        }
        success(&client, "open_project", &json!({"path": STAR})).await;
        draw(&client, 0).await;
        fs::remove_file(folder.path().join(STAR)).expect("remove");
        symlink(&secret, folder.path().join(STAR)).expect("a link");
        for arguments in [json!({}), json!({"overwrite": true})] {
            assert_eq!(refused(&client, "save_project", arguments).await["error"], "FileAccess", "it leads outside now");
        }
        assert_eq!(fs::read_to_string(&secret).expect("read"), stored("Star"), "kept");
    }

    #[tokio::test]
    async fn req_028_links_inside_the_allowed_directory_stay_links() {
        let place = tempfile::tempdir().expect("a temporary directory");
        let at = |name: &str| place.path().join(name);
        fs::create_dir_all(at("real/deep")).expect("folders");
        symlink("real", at("allowed")).expect("a link");
        fs::write(at("real/deep").join(STAR), stored("Star")).expect("write");
        fs::write(at("real/notes.txt"), "private").expect("write");
        symlink(format!("deep/{STAR}"), at("real/near.chiyogami.json")).expect("a link");
        symlink("deep", at("real/short")).expect("a link");
        symlink("notes.txt", at("real/disguised.chiyogami.json")).expect("a link");

        let client = connect_to(&at("allowed")).await;
        let target = format!("deep/{STAR}");
        let absolute = |path: PathBuf| path.to_str().expect("UTF-8").to_owned();
        for path in ["near.chiyogami.json".to_owned(), format!("short/{STAR}"), absolute(at("allowed").join(&target)), absolute(at("real").join(&target))] {
            assert_eq!(success(&client, "open_project", &json!({"path": path})).await["path"], target.as_str(), "{path} names the real file");
            edit(&client, "add_layer", json!({"above": bottom(&project(&client).await)})).await;
            save(&client, json!({})).await;
            edit(&client, "undo", json!({})).await;
            save(&client, json!({"path": path})).await;
        }
        assert_eq!(fs::read_link(at("real/near.chiyogami.json")).expect("still a link"), Path::new(&target), "the link stays");
        for tool in ["open_project", "save_project"] {
            let error = refused(&client, tool, forced(tool, "disguised.chiyogami.json")).await;
            assert_eq!(error["error"], "FileAccess", "a link does not turn another file into a project: {error}");
        }
        assert_eq!(fs::read_to_string(at("real/notes.txt")).expect("read"), "private", "kept");
    }

    #[tokio::test]
    async fn req_028_pipes_and_links_without_a_file_are_refused_without_waiting() {
        let (folder, client) = folder_and_client().await;
        let at = |name: &str| folder.path().join(format!("{name}.chiyogami.json"));
        create(&client).await;
        draw(&client, 0).await;
        assert!(Command::new("mkfifo").arg(at("pipe")).status().expect("mkfifo").success(), "a named pipe");
        symlink("missing.chiyogami.json", at("dangling")).expect("a link");
        symlink("circle.chiyogami.json", at("circle")).expect("a link");
        for name in ["pipe", "dangling", "circle"] {
            for tool in ["open_project", "save_project"] {
                let error = refused(&client, tool, forced(tool, &format!("{name}.chiyogami.json"))).await;
                assert_eq!(error["error"], "FileAccess", "{tool} {name}: {error}");
            }
            let plain = refused(&client, "save_project", json!({"path": format!("{name}.chiyogami.json")})).await;
            assert_eq!(plain["error"], "FileAccess", "{name}: {plain}");
        }
        save(&client, json!({"path": STAR})).await;
        draw(&client, 0).await;
        edit(&client, "add_color", json!({"rgba": "#FFFFFFFF"})).await;
        fs::remove_file(folder.path().join(STAR)).expect("remove");
        assert!(Command::new("mkfifo").arg(folder.path().join(STAR)).status().expect("mkfifo").success(), "a pipe in place of the file");
        assert_eq!(refused(&client, "save_project", json!({})).await["error"], "FileAccess", "comparing does not wait either");
        assert_eq!(names(folder.path()).len(), 4, "nothing is created");
    }
}
