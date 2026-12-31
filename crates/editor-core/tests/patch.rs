#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/patch.rs"]
mod patching;
#[path = "common/project.rs"]
mod project;

use editor_core::{CelPosition, Command, Direction, Edit, EditScope, Editor, EditorError, Patch, Project, Rejection};
use ids::{known_ids, known_project};
use patching::apply_patch;

const FILL: &str = r#"{"op":"flood_fill","layer":"layer-1","at":[0,0],"color":0}"#;
const POINT: &str = r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[0,0],"color":0}"#;

fn blank(width: u32, height: u32) -> Project {
    known_project(&project::project_with_image("Star", width, height, &[[0; 4], [255; 4]]))
}

fn patch(operations: &[&str]) -> String {
    known_ids(&format!(r#"{{"operations":[{}]}}"#, operations.join(",")))
}

fn refusal(result: Result<Editor, Rejection>) -> (Option<usize>, EditorError) {
    let rejection = result.err().expect("a refused patch");
    (rejection.operation, rejection.error)
}

#[test]
fn req_015_each_operation_of_a_patch_sees_the_results_of_those_before_it() {
    let patched = apply_patch(
        blank(3, 1),
        patch(&[
            r##"{"op":"add_color","rgba":"#11223344"}"##,
            r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#,
            r#"{"op":"draw_line","layer":"layer-2","from":[0,0],"to":[1,0],"color":2}"#,
            r#"{"op":"copy_region","layer":"layer-2","x":1,"y":0,"width":2,"height":1,"to":[0,0],"transform":"flip_x","erase_source":true}"#,
            r#"{"op":"update_layer","layer":"layer-1","change":{"position":1}}"#,
        ]),
    )
    .expect("a valid patch");
    assert_eq!(
        [0, 1].map(|position| patched.project().images()[0].pixels(CelPosition { frame: 0, layer: position })),
        [Some(&[2, 2, 0][..]), Some(&[0, 0, 0][..])],
        "the new layer is painted and moved down"
    );
    assert_eq!(patched.project().images()[0].colors(), [[0; 4], [255; 4], [0x11, 0x22, 0x33, 0x44]], "the new color");
}

#[test]
fn req_005_each_operation_of_a_patch_is_an_undo_step_of_its_own_and_names_what_it_added() {
    let mut editor = Editor::with_session(blank(2, 1), 7);
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("a point before the patch");
    let operations = patch(&[
        POINT,
        POINT,
        r##"{"op":"add_color","rgba":"#11223344"}"##,
        r#"{"op":"add_frame","after":"frame-1","id":"frame-2"}"#,
        r#"{"op":"draw_line","frame":"frame-2","layer":"layer-1","from":[1,0],"to":[1,0],"color":2}"#,
    ]);
    let (mut editor, added, _) = editor.apply_patch(Patch::from_json(operations).expect("a patch"), EditScope::Project).expect("a valid patch");
    let ids = known_ids(r#"[{"operation":2,"color_index":2},{"operation":3,"frame_id":"frame-2"}]"#);
    assert_eq!(serde_json::to_string(&added).expect("JSON"), ids, "numbers count from 0, and other operations are left out");
    assert_eq!(editor.revision_token(), "00000007-5", "the session goes on, and the second point changed nothing");
    let mut counts = Vec::new();
    while editor.step(Direction::Undo).is_ok() {
        let image = &editor.project().images()[0];
        counts.push((image.frame_ids().count(), image.colors().len(), image.pixels(CelPosition::FIRST).map(<[u8]>::to_vec)));
    }
    let [blank, drawn] = [Some(vec![0, 0]), Some(vec![1, 0])];
    assert_eq!(counts, [(2, 3, blank.clone()), (1, 3, blank.clone()), (1, 2, blank.clone()), (1, 2, drawn), (1, 2, blank)], "back to before the first point");
}

#[test]
fn req_031_operations_after_a_deleted_color_use_the_new_numbers() {
    let project = project::project_with_image("Star", 2, 1, &[[0; 4], [1; 4], [2; 4], [3; 4]]);
    let patched = apply_patch(
        known_project(&project),
        patch(&[
            r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[0,0],"color":3}"#,
            r#"{"op":"delete_color","index":1}"#,
            r#"{"op":"draw_line","layer":"layer-1","from":[1,0],"to":[1,0],"color":1}"#,
            r#"{"op":"delete_color","index":3}"#,
        ]),
    )
    .err()
    .expect("three colors are left");
    assert_eq!((patched.operation, patched.error), (Some(3), EditorError::IndexOutsidePalette), "the last number is gone");
    let patched = apply_patch(
        known_project(&project),
        patch(&[
            r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[0,0],"color":3}"#,
            r#"{"op":"delete_color","index":1}"#,
            r#"{"op":"draw_line","layer":"layer-1","from":[1,0],"to":[1,0],"color":1}"#,
        ]),
    )
    .expect("a valid patch");
    assert_eq!(patched.project().images()[0].colors(), [[0; 4], [2; 4], [3; 4]], "one color less");
    assert_eq!(patched.project().images()[0].pixels(CelPosition::FIRST), Some(&[2, 1][..]), "color 3 became 2, and 1 is the former 2");
}

#[test]
fn req_015_a_patch_without_operations_keeps_the_project() {
    let mut editor = Editor::new(blank(2, 1));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((1, 0), 1)])).expect("a point");
    let project = editor.project().clone();
    assert_eq!(apply_patch(project.clone(), patch(&[])).expect("an empty patch").project(), &project, "nothing changes");
}

#[test]
fn req_015_a_failing_third_operation_reports_its_number_and_returns_no_project() {
    for (operation, error, reason) in [
        (r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[2,0],"color":1}"#, EditorError::OutsideImage, "outside the image"),
        (r#"{"op":"delete_layer","layer":"layer-1"}"#, EditorError::LastLayer, "last layer"),
        (r#"{"op":"delete_layer","layer":"layer-9"}"#, EditorError::InvalidReference, r#"no layer has the ID "layer-9""#),
        (r#"{"op":"add_layer","above":"layer-1","id":"layer-1"}"#, EditorError::InvalidReference, r#"a layer already has the ID "layer-1""#),
        (r#"{"op":"delete_frame","frame":"frame-1"}"#, EditorError::LastFrame, "only frame"),
        (r#"{"op":"update_frame","frame":"frame-1","change":{"position":0,"duration_ms":80}}"#, EditorError::InvalidInput, "exactly one property"),
        (r#"{"op":"update_frame","frame":"frame-1","change":{}}"#, EditorError::InvalidInput, "exactly one property"),
        (r#"{"op":"update_frame","change":{"duration_ms":80}}"#, EditorError::InvalidInput, "missing field `frame`"),
        (r#"{"op":"add_layer","above":"layer-1","id":"sky"}"#, EditorError::InvalidInput, "UUID"),
        (r#"{"op":"draw_line","layer":"layer-1","colour":1}"#, EditorError::InvalidInput, "unknown field `colour`"),
        (r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[1,0],"color":1,"color":1}"#, EditorError::InvalidInput, "duplicate field `color`"),
        (r#"{"op":"draw_circle"}"#, EditorError::InvalidInput, "unknown variant `draw_circle`"),
        (r#"["delete_layer","layer-1"]"#, EditorError::InvalidInput, "expected a JSON object"),
        ("null", EditorError::InvalidInput, "expected a JSON object"),
    ] {
        let rejection = apply_patch(blank(2, 1), patch(&[POINT, POINT, operation, "{}"])).err().expect(operation);
        assert_eq!((rejection.operation, rejection.error), (Some(2), error), "{operation}");
        assert!(rejection.message.contains(&known_ids(reason)), "{operation}: {}", rejection.message);
    }
}

#[test]
fn req_015_a_patch_holds_10_000_operations_and_one_more_is_refused_before_any_is_read() {
    let mut operations = vec![POINT; 10_000];
    assert_eq!(apply_patch(blank(1, 1), patch(&operations)).expect("exactly 10,000 operations").project(), &blank(1, 1), "nothing is drawn");
    operations[0] = "{}";
    operations.push("{}");
    assert_eq!(refusal(apply_patch(blank(1, 1), patch(&operations))), (None, EditorError::ResourceLimit), "one more is refused as a whole");
}

#[test]
fn req_028_a_patch_adds_up_the_pixel_visits_of_its_operations() {
    let kept = format!(r#"{{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":["{}"]}}"#, "..".repeat(1024));
    let row = r#"{"op":"draw_line","layer":"layer-1","from":[0,1],"to":[1023,1],"color":0}"#;
    let rest = r#"{"op":"draw_rectangle","layer":"layer-1","from":[0,2],"to":[1023,1023],"color":0,"filled":true}"#;
    let copy = r#"{"op":"copy_region","layer":"layer-1","x":0,"y":0,"width":512,"height":1024,"to":[512,0]}"#;
    let cut = copy.replace("\"to\"", "\"erase_source\":true,\"to\"");
    let add = r#"{"op":"add_layer","above":"layer-1"}"#;
    for last in [vec![FILL], vec![kept.as_str(), row, rest], vec![copy], vec![&cut], vec![FILL, add]] {
        let mut operations = [vec![FILL; 7], last].concat();
        assert!(apply_patch(blank(1024, 1024), patch(&operations)).is_ok(), "exactly 8,388,608 visits with {:?}", operations.last());
        let next = operations.len();
        operations.push(POINT);
        assert_eq!(refusal(apply_patch(blank(1024, 1024), patch(&operations))), (Some(next), EditorError::ResourceLimit), "one more visit is refused");
    }
}

#[test]
fn req_017_a_patch_draws_on_the_frame_it_added() {
    let patched = apply_patch(
        blank(2, 1),
        patch(&[
            r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[0,0],"color":1}"#,
            r#"{"op":"add_frame","after":"frame-1","duplicate":true,"id":"frame-2"}"#,
            r#"{"op":"draw_line","frame":"frame-2","layer":"layer-1","from":[1,0],"to":[1,0],"color":1}"#,
        ]),
    )
    .expect("a valid patch");
    assert_eq!([0, 1].map(|frame| patched.project().images()[0].pixels(CelPosition { frame, layer: 0 })), [Some(&[1, 0][..]), Some(&[1, 1][..])]);
}

#[test]
fn req_028_an_added_frame_counts_the_pixels_of_all_its_layers_toward_a_patch() {
    let delete = r#"{"op":"delete_frame","frame":"frame-2"}"#;
    for add in [r#"{"op":"add_frame","after":"frame-1","id":"frame-2"}"#, r#"{"op":"add_frame","after":"frame-1","id":"frame-2","duplicate":true}"#] {
        let mut operations = [vec![r#"{"op":"add_layer","above":"layer-1"}"#], [add, delete].repeat(4)].concat();
        assert!(apply_patch(blank(1024, 1024), patch(&operations)).is_ok(), "exactly 8,388,608 visits, none of them for the deletions");
        operations.push(POINT);
        assert_eq!(refusal(apply_patch(blank(1024, 1024), patch(&operations))), (Some(9), EditorError::ResourceLimit), "one more visit is refused");
    }
}

#[test]
fn req_028_an_added_image_counts_its_pixels_toward_a_patch() {
    let add = r##"{"op":"add_image","name":"Sky","width":1024,"height":1024,"palette":["#00000000"],"id":"image-2"}"##;
    let delete = r#"{"op":"delete_image","image":"image-2"}"#;
    let mut operations = [add, delete].repeat(8);
    assert!(apply_patch(blank(1, 1), patch(&operations)).is_ok(), "exactly 8,388,608 visits, none of them for the deletions");
    operations.push(POINT);
    assert_eq!(refusal(apply_patch(blank(1, 1), patch(&operations))), (Some(16), EditorError::ResourceLimit), "one more visit is refused");
}

#[test]
fn req_028_a_deleted_color_counts_every_pixel_of_the_image_toward_a_patch() {
    let mut operations = [r##"{"op":"add_color","rgba":"#11223344"}"##, r#"{"op":"delete_color","index":2}"#].repeat(8);
    assert!(apply_patch(blank(1024, 1024), patch(&operations)).is_ok(), "exactly 8,388,608 visits, none of them for the added colors");
    operations.push(POINT);
    assert_eq!(refusal(apply_patch(blank(1024, 1024), patch(&operations))), (Some(16), EditorError::ResourceLimit), "one more visit is refused");
}

#[test]
fn req_015_a_patch_at_the_visit_limit_reports_the_next_edits_error_before_counting_it() {
    let mut operations = vec![FILL; 8];
    operations.push(r#"{"op":"flood_fill","layer":"layer-1","at":[0,0],"color":2}"#);
    assert_eq!(
        refusal(apply_patch(blank(1024, 1024), patch(&operations))),
        (Some(8), EditorError::IndexOutsidePalette),
        "the ninth fill has an invalid color and would also exceed the visit limit"
    );
}

#[test]
fn req_027_refuses_a_patch_file_that_is_too_large_or_malformed_without_an_operation_number() {
    let mut text = patch(&[POINT]);
    text.push_str(&" ".repeat(16 * 1024 * 1024 - text.len()));
    assert!(apply_patch(blank(1, 1), &text).is_ok(), "exactly 16 MiB is allowed");
    text.push('!');
    assert_eq!(refusal(apply_patch(blank(1, 1), &text)), (None, EditorError::ResourceLimit), "the byte limit comes before the syntax");
    for bytes in [
        b"".as_slice(),
        b"{}",
        b"[[]]",
        br#"{"operations":{}}"#,
        br#"{"operations":[],"operation":[]}"#,
        br#"{"operations":[],"operations":[]}"#,
        br#"{"operations":[{"op":"add_layer","above":"layer-1"},]}"#,
        br#"{"operations":[]} {}"#,
        b"{\"operations\":[\"\xFF\"]}",
    ] {
        assert_eq!(refusal(apply_patch(blank(1, 1), bytes)), (None, EditorError::InvalidInput), "{}", String::from_utf8_lossy(bytes));
    }
}

#[test]
fn req_015_a_rejection_is_written_as_json_and_numbers_only_an_operation_of_a_patch() {
    let refused = |text: &str| serde_json::to_string(&apply_patch(blank(1, 1), text).err().expect("a refused patch")).expect("JSON");
    assert_eq!(
        refused(&patch(&[POINT, r#"{"op":"delete_layer","layer":"layer-1"}"#])),
        r#"{"error":"LastLayer","message":"the last layer cannot be removed","operation":1}"#,
        "the second operation"
    );
    let too_many = patch(&vec![POINT; 10_001]);
    assert_eq!(refused(&too_many), r#"{"error":"ResourceLimit","message":"the input exceeds a resource limit"}"#, "the patch as a whole");
}
