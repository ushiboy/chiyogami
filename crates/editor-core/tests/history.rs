#![cfg(test)]

use editor_core::{Command, Editor, EditorError, Project};

const MIDDLE: Command = Command::Point { x: 1, y: 0, color: 1 };
const LEFT: Command = Command::Fill { x: 0, y: 0, color: 2 };

fn editor() -> Editor {
    Editor::new(Project::new("Star", 3, 1, &[[0; 4], [255; 4], [128; 4]]).expect("a three-color project"))
}

#[test]
fn a_failed_batch_with_overlapping_writes_preserves_the_project_revision_undo_and_redo() {
    let mut editor = editor();
    editor.apply(&[MIDDLE]).expect("the first edit");
    editor.apply(&[LEFT]).expect("the second edit");
    editor.undo().expect("leave one edit on each side of the cursor");
    let before = editor.project().clone();
    let revision = editor.revision();
    let invalid = Command::Point { x: 3, y: 0, color: 1 };
    let result = editor.apply(&[LEFT, Command::Point { x: 0, y: 0, color: 1 }, invalid, MIDDLE]);

    assert_eq!(result, Err(EditorError::OutsideImage), "the third command fails");
    assert_eq!(editor.project(), &before, "the first value of the overlapping pixel is restored");
    assert_eq!(editor.revision(), revision, "the failed batch did not advance revision");
    editor.redo().expect("the original redo remains");
    assert_eq!(editor.project().pixels(), [2, 1, 0], "redo restores the second edit");
    editor.undo().expect("undo the second edit");
    editor.undo().expect("the original undo remains");
    assert_eq!(editor.project().pixels(), [0, 0, 0], "undo reaches the original image");
}

#[test]
fn editing_after_undo_discards_only_the_redo_branch() {
    let mut editor = editor();
    editor.apply(&[MIDDLE]).expect("first batch");
    editor.apply(&[LEFT]).expect("second batch");
    editor.undo().expect("undo the second batch");
    let branch = editor.apply(&[Command::Point { x: 2, y: 0, color: 2 }]).expect("start a new branch");

    assert_eq!(editor.redo(), Err(EditorError::HistoryEmpty), "the old branch is gone");
    assert_eq!(editor.revision(), branch.revision, "an unavailable redo leaves the revision alone");
    assert_eq!(editor.project().pixels(), [0, 1, 2], "the new branch remains visible");
    editor.undo().expect("undo the new branch");
    assert_eq!(editor.project().pixels(), [0, 1, 0], "the common parent is preserved");
    editor.undo().expect("undo the first batch");
    assert_eq!(editor.undo(), Err(EditorError::HistoryEmpty), "no more edits remain");
    assert_eq!(editor.revision(), branch.revision + 2, "an unavailable undo leaves the revision alone");
}

#[test]
fn batches_with_no_net_change_preserve_revision_and_redo() {
    let mut editor = editor();
    editor.apply(&[MIDDLE]).expect("an edit to redo");
    let before = editor.undo().expect("return to empty pixels");
    let erase = Command::Point { x: 1, y: 0, color: 0 };
    for commands in [&[][..], &[erase], &[MIDDLE, erase]] {
        let change = editor.apply(commands).expect("a valid no-op");
        assert_eq!(change, before, "{commands:?} leaves the edit state unchanged");
        assert_eq!(editor.project().pixels(), [0, 0, 0], "no pixels changed");
    }
    editor.redo().expect("all no-ops kept redo");
    assert_eq!(editor.project().pixels(), [0, 1, 0], "the original batch was redone");
}

#[test]
fn an_oversized_batch_is_rejected_before_any_command_is_processed() {
    let mut editor = editor();
    let mut commands = vec![MIDDLE; 10_001];
    commands[0] = Command::Point { x: 3, y: 0, color: 1 };
    assert_eq!(editor.apply(&commands), Err(EditorError::ResourceLimit), "count is checked before coordinates");
    assert_eq!(editor.project().pixels(), [0, 0, 0], "no pixels changed");
    assert_eq!(editor.revision(), 0, "no revision was consumed");
    assert_eq!(editor.undo(), Err(EditorError::HistoryEmpty), "nothing was recorded");
    let boundary = editor.apply(&commands[1..]).expect("exactly 10,000 commands fit");
    assert_eq!(boundary.revision, 1, "the maximum batch is one edit");
}

#[test]
fn undo_and_redo_restore_every_pixel_changed_by_a_batch() {
    let mut editor = editor();
    let before = editor.project().clone();
    let applied = editor.apply(&[MIDDLE, LEFT, Command::Point { x: 1, y: 0, color: 2 }]).expect("an ordered batch");
    assert_eq!(editor.project().pixels(), [2, 2, 0], "the middle point blocked the fill before being overwritten");
    assert_eq!(applied.revision, 1, "one revision for the whole batch");
    let after = editor.project().clone();

    let undone = editor.undo().expect("undo the whole batch");
    assert_eq!(editor.project(), &before, "all original pixels are restored");
    assert_eq!(undone.revision, 2, "undo increments the revision once");

    let redone = editor.redo().expect("redo the whole batch");
    assert_eq!(editor.project(), &after, "all final pixels are restored");
    assert_eq!(redone.revision, 3, "redo increments the revision once");
}
