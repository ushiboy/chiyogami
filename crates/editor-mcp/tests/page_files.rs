#![cfg(test)]

#[path = "common/after_page.rs"]
mod after_page;
#[path = "common/calls.rs"]
mod calls;
mod common;
#[path = "common/page.rs"]
mod page;

use std::{fs, path::Path, pin::pin};

use after_page::until_the_server_answers_itself;
use calls::{at_revision, bottom, call, connect_in, create_with_image, edit, failure, folder_and_client, project, refused_for, success, text};
use common::{Client, connect};
use editor_core::{Editor, Project, Read};
use editor_files::{Existing, Place, read_project, write_map, write_sheet};
use page::{Page, answer_with_text, connection_code, next_call, open_page_from_dev_server, send};
use serde_json::{Value, json};

const STAR: &str = "star.chiyogami.json";
const MOON: &str = "moon.chiyogami.json";

struct Browser {
    page: Page,
    shown: Option<Editor>,
    is_editing: bool,
    asked: Vec<String>,
}

impl Browser {
    async fn connect(client: &Client, shown: Option<Editor>) -> Self {
        Self { page: open_page_from_dev_server(client).await, shown, is_editing: false, asked: Vec::new() }
    }

    async fn call(&mut self, client: &Client, tool: &str, arguments: Value) -> (bool, Value) {
        self.asked.clear();
        let mut calling = pin!(call(client, tool, &arguments));
        loop {
            tokio::select! {
                biased;
                result = &mut calling => return (result.is_error == Some(true), text(&result)),
                request = next_call(&mut self.page) => {
                    let (is_error, text) = self.answer(&request);
                    answer_with_text(&mut self.page, &request, &text, is_error).await;
                }
            }
        }
    }

    async fn succeeds(&mut self, client: &Client, tool: &str, arguments: Value) -> Value {
        let (is_error, answer) = self.call(client, tool, arguments).await;
        assert!(!is_error, "{tool} succeeds: {answer}");
        answer
    }

    async fn is_refused(&mut self, client: &Client, tool: &str, arguments: Value, error: &str) -> Value {
        let (is_error, answer) = self.call(client, tool, arguments).await;
        assert_eq!((is_error, answer["error"].as_str()), (true, Some(error)), "{tool}: {answer}");
        answer
    }

    async fn save(&mut self, client: &Client, arguments: Value) -> Value {
        let arguments = at_revision(arguments, &self.revision());
        self.succeeds(client, "save_project", arguments).await
    }

    fn revision(&self) -> Value {
        self.shown.as_ref().expect("a project in the page").revision_token().into()
    }

    fn json(&self) -> String {
        self.shown.as_ref().expect("a project in the page").project().to_json().expect("JSON")
    }

    fn rename(&mut self, name: &str) {
        self.shown.as_mut().expect("a project in the page").rename_project(name).expect("a name");
    }

    fn answer(&mut self, request: &Value) -> (bool, String) {
        let name = request["name"].as_str().expect("a name").to_owned();
        let input: Value = serde_json::from_str(request["input"].as_str().expect("JSON text")).expect("JSON");
        self.asked.push(name.clone());
        let refusal = |error: &str, revision: Value| (true, json!({"error": error, "message": "from the page", "revision": revision}).to_string());
        let is_stale = |shown: &Editor| input.get("expected_revision").is_some_and(|expected| *expected != shown.revision_token());
        match (name.as_str(), &self.shown) {
            ("replace_project", _) if self.is_editing => refusal("NotOpenInPage", self.revision()),
            ("give_project" | "replace_project", Some(shown)) if is_stale(shown) => refusal("RevisionConflict", self.revision()),
            ("give_project", Some(_)) => (false, self.json()),
            ("give_project" | "get_project", None) => (true, json!({"error": "NoProject", "message": "from the page"}).to_string()),
            ("replace_project", _) => {
                self.shown = Some(shown(input["project"].as_str().expect("the project as JSON text")));
                self.read()
            }
            ("get_project", Some(_)) => self.read(),
            _ => panic!("the page is asked for {name}"),
        }
    }

    fn read(&self) -> (bool, String) {
        let reading = self.shown.as_ref().expect("a project in the page").read(Read::GetProject {}).expect("get_project");
        (false, serde_json::to_string(&reading).expect("JSON"))
    }
}

fn shown(json: &str) -> Editor {
    let session = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("a time").subsec_nanos();
    Editor::with_session(Project::from_json(json).expect("a project"), session)
}

fn town() -> &'static str {
    let block = include_str!("../../../docs/file-format.md").split("```json\n").nth(1).expect("the JSON example");
    block.split_once("\n```").expect("the end of the example").0
}

fn named(name: &str) -> String {
    Project::new(name).expect("a project").to_json().expect("JSON")
}

fn files(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(folder)
        .expect("list")
        .map(|entry| entry.expect("an entry"))
        .map(|entry| (entry.file_name().into_string().expect("UTF-8"), fs::read(entry.path()).expect("read")))
        .collect();
    files.sort();
    files
}

fn message(error: &Value) -> &str {
    error["message"].as_str().expect("a message")
}

#[tokio::test]
async fn req_012_save_project_writes_the_project_of_the_page_and_remembers_its_file() {
    let (folder, client) = folder_and_client().await;
    let mut browser = Browser::connect(&client, Some(shown(town()))).await;
    let revision = browser.revision();
    let without_file = browser.is_refused(&client, "save_project", at_revision(json!({}), &revision), "InvalidInput").await;
    assert_eq!((&without_file["revision"], message(&without_file).contains("path")), (&revision, true), "{without_file}");

    let saved = browser.save(&client, json!({"path": STAR})).await;
    assert_eq!(saved, json!({"revision": revision, "path": STAR}), "at the revision of the page");
    assert_eq!(fs::read_to_string(folder.path().join(STAR)).expect("the file"), browser.json(), "the project of the page, byte for byte");
    browser.rename("Village");
    browser.save(&client, json!({})).await;
    assert_eq!(read_project(&folder.path().join(STAR)).expect("a project").name(), "Village", "the same file again");

    let same = browser.json();
    browser.shown = Some(shown(&same));
    browser.save(&client, json!({})).await;
    browser.shown = Some(shown(&named("Moon")));
    let revision = browser.revision();
    browser.is_refused(&client, "save_project", at_revision(json!({}), &revision), "InvalidInput").await;
    let taken = browser.is_refused(&client, "save_project", at_revision(json!({"path": STAR}), &revision), "FileExists").await;
    assert_eq!(taken["revision"], revision, "what the page has now");
    browser.shown = Some(shown(&same));
    fs::write(folder.path().join(STAR), named("Outside")).expect("write");
    let revision = browser.revision();
    browser.is_refused(&client, "save_project", at_revision(json!({}), &revision), "FileChanged").await;
    assert_eq!(read_project(&folder.path().join(STAR)).expect("a project").name(), "Outside", "kept");
    browser.save(&client, json!({"overwrite": true})).await;
}

#[tokio::test]
async fn req_018_and_021_exports_write_what_the_command_line_writes_for_the_project_of_the_page() {
    let (folder, client) = folder_and_client().await;
    let mut browser = Browser::connect(&client, Some(shown(town()))).await;
    let revision = browser.revision();
    let sheet = browser.succeeds(&client, "export_sheet", at_revision(json!({"path": "walk.png", "columns": 1}), &revision)).await;
    let map = browser.succeeds(&client, "export_map", at_revision(json!({"path": "town.tmj"}), &revision)).await;
    assert_eq!(json!([sheet["revision"], sheet["rows"], map["revision"], map["path"]]), json!([revision, 2, revision, "town.tmj"]));

    let beside = tempfile::tempdir().expect("a temporary directory");
    let place = |name: &str| Place { path: beside.path().join(name), name: name.into() };
    let project = Project::from_json(town()).expect("a project");
    write_sheet(&place("walk.png"), &project.images()[0].sheet(Some(1)).expect("a sheet"), Existing::Refuse).expect("export-sheet");
    write_map(&place("town.tmj"), &project.map_export(0).expect("a map"), Existing::Refuse).expect("export-map");
    assert_eq!(files(folder.path()), files(beside.path()), "every file, byte for byte");

    let taken = browser.is_refused(&client, "export_map", at_revision(json!({"path": "town.tmj"}), &revision), "FileExists").await;
    assert_eq!(taken["revision"], revision);
    browser.is_refused(&client, "save_project", at_revision(json!({}), &revision), "InvalidInput").await;
    browser.is_refused(&client, "create_project", json!({"name": "Moon"}), "UnsavedChanges").await;
}

#[tokio::test]
async fn req_028_what_the_page_refuses_to_give_is_refused_as_it_says_and_writes_nothing() {
    let (folder, client) = folder_and_client().await;
    let mut browser = Browser::connect(&client, None).await;
    for (tool, path) in [("save_project", STAR), ("export_sheet", "walk.png"), ("export_map", "town.tmj")] {
        browser.shown = None;
        browser.is_refused(&client, tool, at_revision(json!({"path": path}), &json!("1-2")), "NoProject").await;
        browser.shown = Some(shown(town()));
        let stale = browser.is_refused(&client, tool, at_revision(json!({"path": path}), &json!("1-2")), "RevisionConflict").await;
        assert_eq!((message(&stale), &stale["revision"]), ("from the page", &browser.revision()));
        assert_eq!(browser.asked, ["give_project"]);
        let unusable = browser.is_refused(&client, tool, json!({"path": path}), "InvalidInput").await;
        assert_eq!((unusable.get("revision"), browser.asked.len()), (None, 0), "the server has no revision to give, and does not ask the page");
    }
    assert_eq!(files(folder.path()), []);
}

#[tokio::test]
async fn req_028_create_and_open_replace_the_project_of_the_page_only_when_it_is_saved_or_may_be_lost() {
    let (folder, client) = folder_and_client().await;
    fs::write(folder.path().join(MOON), named("Moon")).expect("write");
    let mut browser = Browser::connect(&client, Some(shown(town()))).await;
    let before = browser.json();
    let missing = browser.is_refused(&client, "open_project", json!({"path": "none.chiyogami.json"}), "FileAccess").await;
    assert_eq!((missing.get("revision"), browser.asked.len()), (None, 0), "{missing}");
    for (tool, arguments) in
        [("create_project", json!({"name": "New"})), ("open_project", json!({"path": MOON})), ("open_project", json!({"path": MOON, "discard_changes": false}))]
    {
        let unsaved = browser.is_refused(&client, tool, arguments, "UnsavedChanges").await;
        assert_eq!(unsaved["revision"], browser.revision());
        assert!(["save_project", "discard_changes: true", "user"].iter().all(|way| message(&unsaved).contains(way)), "{unsaved}");
        assert_eq!(browser.json(), before);
    }

    browser.save(&client, json!({"path": STAR})).await;
    let opened = browser.succeeds(&client, "open_project", json!({"path": MOON})).await;
    assert_eq!((&opened["name"], &opened["revision"]), (&json!("Moon"), &browser.revision()), "the page answers like get_project");
    browser.rename("Full Moon");
    browser.is_refused(&client, "create_project", json!({"name": "New"}), "UnsavedChanges").await;
    browser.save(&client, json!({})).await;
    assert_eq!(read_project(&folder.path().join(MOON)).expect("a project").name(), "Full Moon", "the file it was opened from");

    browser.rename("Lost");
    browser.succeeds(&client, "create_project", json!({"name": "New", "discard_changes": true})).await;
    browser.succeeds(&client, "create_project", json!({"name": "Newer"})).await;
    let revision = browser.revision();
    browser.is_refused(&client, "save_project", at_revision(json!({}), &revision), "InvalidInput").await;
    browser.shown = None;
    browser.succeeds(&client, "open_project", json!({"path": STAR})).await;
    assert_eq!(browser.json(), Project::from_json(town()).expect("a project").to_json().expect("JSON"), "with the same IDs");
}

#[tokio::test]
async fn req_028_create_and_open_say_what_the_page_says_while_it_shows_an_image() {
    let (_folder, client) = folder_and_client().await;
    let mut browser = Browser::connect(&client, Some(shown(town()))).await;
    browser.is_editing = true;
    browser.save(&client, json!({"path": STAR})).await;
    for (tool, arguments) in [("create_project", json!({"name": "New"})), ("open_project", json!({"path": STAR, "discard_changes": true}))] {
        let refused = browser.is_refused(&client, tool, arguments, "NotOpenInPage").await;
        assert_eq!((message(&refused), &refused["revision"]), ("from the page", &browser.revision()));
    }
    browser.save(&client, json!({})).await;
}

#[tokio::test]
async fn req_028_without_an_allowed_directory_only_create_project_reaches_the_page() {
    let client = connect(&[]).await;
    let mut browser = Browser::connect(&client, Some(shown(town()))).await;
    let revision = browser.revision();
    for (tool, arguments) in [
        ("save_project", at_revision(json!({"path": STAR}), &revision)),
        ("export_sheet", at_revision(json!({"path": "walk.png"}), &revision)),
        ("export_map", at_revision(json!({"path": "town.tmj"}), &revision)),
        ("open_project", json!({"path": STAR, "discard_changes": true})),
    ] {
        let refused = browser.is_refused(&client, tool, arguments, "FileAccess").await;
        assert!(message(&refused).contains("--dir") && browser.asked.is_empty(), "{refused}");
    }
    let created = browser.succeeds(&client, "create_project", json!({"name": "New", "discard_changes": true})).await;
    assert_eq!(created["revision"], browser.revision());
}

#[tokio::test]
async fn req_028_the_project_of_the_server_waits_unchanged_while_a_page_is_connected() {
    let (folder, client) = folder_and_client().await;
    create_with_image(&client, false).await;
    edit(&client, "save_project", json!({"path": STAR})).await;
    let layer = bottom(&project(&client).await).clone();
    edit(&client, "flood_fill", json!({"layer": layer, "at": [0, 0], "color": 1})).await;
    let before = project(&client).await;
    let file = fs::read(folder.path().join(STAR)).expect("the file");

    let mut browser = Browser::connect(&client, Some(shown(town()))).await;
    browser.save(&client, json!({"path": MOON})).await;
    browser.succeeds(&client, "create_project", json!({"name": "New"})).await;
    let kept = browser.is_refused(&client, "save_project", at_revision(json!({}), &before["revision"]), "RevisionConflict").await;
    assert_eq!(kept["revision"], browser.revision());
    browser.page.close(None).await.expect("the page closes");

    until_the_server_answers_itself(&client).await;
    assert_eq!(project(&client).await, before, "its history, its file and its unsaved change");
    refused_for(&client, "save_project", json!({"path": MOON}), "FileExists", &["overwrite: true"]).await;
    assert_eq!(fs::read(folder.path().join(STAR)).expect("the file"), file);
    edit(&client, "save_project", json!({})).await;
    assert_ne!(fs::read(folder.path().join(STAR)).expect("the file"), file, "saved where it came from");
}

#[tokio::test]
async fn req_028_a_page_that_goes_away_leaves_no_file_and_an_unknown_replacement() {
    let folder = tempfile::tempdir().expect("a temporary directory");
    let client = connect_in(folder.path()).await;
    success(&client, "create_project", &json!({"name": "Own"})).await;
    for (tool, arguments, reasons) in [
        ("save_project", at_revision(json!({"path": STAR}), &json!("1-2")), ["went away", "try again"]),
        ("create_project", json!({"name": "New"}), ["unknown whether", "get_project"]),
    ] {
        let mut page = open_page_from_dev_server(&client).await;
        let page_side = async {
            next_call(&mut page).await;
            page.close(None).await.expect("the page closes");
        };
        let (failed, ()) = tokio::join!(failure(&client, tool, &arguments), page_side);
        assert_eq!((&failed["error"], failed.get("revision")), (&json!("PageFailed"), None));
        assert!(reasons.iter().all(|reason| message(&failed).contains(reason)), "{failed}");
    }
    assert_eq!((project(&client).await["name"].as_str(), files(folder.path())), (Some("Own"), vec![]));
}

#[tokio::test]
async fn req_028_connect_browser_answers_while_a_save_or_an_open_waits_for_a_page_that_hangs() {
    let (_folder, client) = folder_and_client().await;
    let code = connection_code(&client).await;
    for (tool, arguments) in [("save_project", at_revision(json!({"path": STAR}), &json!("1-2"))), ("create_project", json!({"name": "New"}))] {
        let mut page = open_page_from_dev_server(&client).await;
        let page_side = async {
            next_call(&mut page).await;
            assert_eq!(connection_code(&client).await, code, "{tool} is still waiting");
            page.close(None).await.expect("the page closes");
        };
        let (failed, ()) = tokio::join!(failure(&client, tool, &arguments), page_side);
        assert_eq!(failed["error"], "PageFailed", "{tool} waited until the page closed");
    }
    let refused = failure(&client, "connect_browser", &json!({"port": 1})).await;
    assert_eq!(refused["error"], "InvalidInput", "its arguments are still checked");
}

#[tokio::test]
async fn req_028_a_text_as_long_as_the_largest_project_arrives_even_when_every_byte_of_it_is_escaped() {
    let (_folder, client) = folder_and_client().await;
    let mut page = open_page_from_dev_server(&client).await;
    let page_side = async {
        let request = next_call(&mut page).await;
        answer_with_text(&mut page, &request, &"\"".repeat(Project::MAX_JSON_BYTES), false).await;
    };
    let arguments = at_revision(json!({"path": STAR}), &json!("1-2"));
    let (read, ()) = tokio::join!(failure(&client, "save_project", &arguments), page_side);
    assert_eq!(read["error"], "PageFailed");
    assert!(message(&read).contains("another form"), "the server read it all, though it is no project: {read}");
}

#[tokio::test]
async fn req_028_an_answer_of_the_page_in_another_form_is_a_failure_and_leaves_what_the_server_remembers() {
    let (folder, client) = folder_and_client().await;
    let mut browser = Browser::connect(&client, Some(shown(town()))).await;
    browser.save(&client, json!({"path": STAR})).await;
    let kept = files(folder.path());
    let block = |text: &str| json!({"type": "text", "text": text});
    let whole = json!({"revision": "1-3", "can_undo": false, "can_redo": false, "name": "New", "images": []});
    let without = |field: &str| {
        let mut partial = whole.clone();
        partial.as_object_mut().expect("an object").remove(field);
        partial.to_string()
    };
    let with = |field: &str, value: Value| {
        let mut changed = whole.clone();
        changed[field] = value;
        changed.to_string()
    };
    let mut answers = vec![
        json!({"content": [], "isError": false}),
        json!({"content": [], "isError": true}),
        json!({"content": [block(&whole.to_string())]}),
        json!({"content": [block(&whole.to_string()), block("more")], "isError": false}),
        json!({"content": [block(&json!({"error": "RevisionConflict", "message": "from the page"}).to_string())], "isError": true}),
        json!({"content": [block(&json!({"error": "NotOpenInPage"}).to_string())], "isError": true}),
        json!({"content": [block(&whole.to_string())], "isError": true}),
    ];
    let mut texts = vec!["no JSON".to_owned(), "null".to_owned(), "{}".to_owned(), with("revision", Value::Null), with("revision", json!(""))];
    texts.extend([with("name", json!("Other")), with("can_undo", json!("no")), with("images", json!({}))]);
    texts.extend(["revision", "can_undo", "can_redo", "name", "images"].map(without));
    answers.extend(texts.iter().map(|text| json!({"content": [block(text)], "isError": false})));
    let revision = browser.revision();
    for answer in &answers {
        for (tool, arguments, advice) in [
            ("create_project", json!({"name": "New"}), "unknown whether"),
            ("save_project", at_revision(json!({"path": MOON}), &revision), "try again"),
            ("export_map", at_revision(json!({"path": "town.tmj"}), &revision), "try again"),
        ] {
            let page_side = async {
                let request = next_call(&mut browser.page).await;
                send(&mut browser.page, json!({"type": "done", "id": request["id"], "value": answer})).await;
            };
            let (failed, ()) = tokio::join!(failure(&client, tool, &arguments), page_side);
            assert_eq!((&failed["error"], failed.get("revision")), (&json!("PageFailed"), None), "{tool} after {answer}: {failed}");
            assert!(message(&failed).contains("another form") && message(&failed).contains(advice), "{tool} after {answer}: {failed}");
        }
    }
    assert_eq!(files(folder.path()), kept, "nothing is written");
    browser.save(&client, json!({})).await;
    browser.succeeds(&client, "create_project", json!({"name": "New"})).await;
}

#[tokio::test]
async fn req_012_and_028_the_project_of_the_page_comes_without_a_file_or_unsaved_changes() {
    let (_folder, client) = folder_and_client().await;
    let fields = |project: &Value| project.as_object().expect("an object").keys().cloned().collect::<Vec<_>>();
    let own = success(&client, "create_project", &json!({"name": "Own"})).await;
    assert_eq!(fields(&own), ["can_redo", "can_undo", "images", "name", "path", "revision", "unsaved_changes"]);
    let mut browser = Browser::connect(&client, Some(shown(town()))).await;
    browser.save(&client, json!({"path": STAR})).await;
    for (tool, arguments) in [("get_project", json!({})), ("open_project", json!({"path": STAR}))] {
        let project = browser.succeeds(&client, tool, arguments).await;
        assert_eq!(fields(&project), ["can_redo", "can_undo", "images", "maps", "name", "revision"], "{tool}");
    }
    let created = browser.succeeds(&client, "create_project", json!({"name": "New"})).await;
    assert_eq!(fields(&created), ["can_redo", "can_undo", "images", "name", "revision"]);
}
