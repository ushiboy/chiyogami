#![cfg(test)]

#[path = "common/project.rs"]
mod project;

use editor_core::{Direction, Editor, EditorError, Operation};
use serde_json::{Value, json};

fn animation(durations_ms: &[u32], ranges: &[(&str, usize, usize)]) -> Editor {
    let mut editor = Editor::new(project::project_with_image("Walk", 1, 1, &[[0; 4]]));
    let first = editor.project().images()[0].frame_ids().next().expect("a frame");
    for _ in 1..durations_ms.len() {
        apply(&mut editor, json!({"op": "add_frame", "after": first}));
    }
    let ids: Vec<_> = editor.project().images()[0].frame_ids().collect();
    for (id, duration_ms) in ids.iter().zip(durations_ms) {
        apply(&mut editor, json!({"op": "update_frame", "frame": id, "change": {"duration_ms": duration_ms}}));
    }
    for (name, first, last) in ranges {
        apply(&mut editor, json!({"op": "set_range", "name": name, "from": ids[*first], "to": ids[*last]}));
    }
    editor
}

fn apply(editor: &mut Editor, operation: Value) {
    serde_json::from_value::<Operation>(operation).expect("an operation").apply(editor).expect("a valid edit");
}

fn shown(editor: &Editor, range: Option<&str>, times_ms: &[u64]) -> Vec<usize> {
    times_ms.iter().map(|&elapsed_ms| editor.project().images()[0].frame_at(range, elapsed_ms).expect("a frame")).collect()
}

#[test]
fn req_017_a_frame_gives_way_exactly_when_its_time_is_over_and_the_last_one_to_the_first() {
    let editor = animation(&[120, 80], &[]);
    assert_eq!(shown(&editor, None, &[0, 119, 120, 199, 200, 319, 320, 399, 400]), [0, 0, 1, 1, 0, 0, 1, 1, 0]);
}

#[test]
fn req_017_every_millisecond_of_mixed_times_shows_the_frame_it_belongs_to() {
    let durations = [1, 3, 1, 60_000, 1, 17];
    let editor = animation(&durations, &[]);
    let expected: Vec<_> = durations.iter().enumerate().flat_map(|(frame, &duration)| (0..duration).map(move |_| frame)).collect();
    let period = expected.len() as u64;
    for loops in [0, 1, 1_000_000_007] {
        let times: Vec<_> = (0..period).map(|elapsed| loops * period + elapsed).collect();
        assert!(shown(&editor, None, &times) == expected, "after {loops} loops");
    }
    assert!(editor.project().images()[0].frame_at(None, u64::MAX).expect("any time") < durations.len());
}

#[test]
fn req_017_a_range_plays_from_its_first_frame_through_its_last_only() {
    let editor = animation(&[500, 10, 20, 30, 500], &[("walk", 1, 3), ("run", 2, 4), ("stand", 2, 2)]);
    assert_eq!(shown(&editor, Some("walk"), &[0, 9, 10, 29, 30, 59, 60, 69, 70]), [1, 1, 2, 2, 3, 3, 1, 1, 2]);
    assert_eq!(shown(&editor, Some("run"), &[0, 20, 50, 549, 550]), [2, 3, 4, 4, 2], "overlapping another range");
    assert_eq!(shown(&editor, Some("stand"), &[0, 19, 20, 21, 1_000_003]), [2; 5], "a range of one frame");
}

#[test]
fn req_017_playing_an_unknown_range_names_it_and_asking_never_changes_the_project() {
    let mut editor = animation(&[10, 20], &[("walk", 0, 1)]);
    editor.step(Direction::Undo).expect("leave a redo");
    let before = (editor.project().clone(), editor.change_set());
    let refused = editor.project().images()[0].frame_at(Some("walk"), 0).expect_err("the range was undone");
    assert_eq!(refused.error, EditorError::InvalidReference);
    assert!(refused.message.contains("\"walk\""), "{}", refused.message);
    assert_eq!(shown(&editor, None, &[15]), [1]);
    assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1));
}
