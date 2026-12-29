#![cfg(test)]

#[path = "common/project.rs"]
mod project;

use editor_core::{CelPosition, Command, Direction, Edit, Editor, EditorError};

const SESSION: u32 = 0x00F3_A91C;

fn editor(session: u32) -> Editor {
    Editor::with_session(project::project_with_image("Star", 2, 1, &[[0; 4], [255; 4]]), session)
}

fn draw(editor: &mut Editor, x: u32) {
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((x, 0), 1)])).expect("a point");
}

#[test]
fn req_028_a_revision_of_another_session_is_refused_even_with_the_same_number() {
    let mut first = editor(SESSION);
    let mut second = editor(SESSION + 1);
    draw(&mut first, 0);
    draw(&mut second, 0);
    assert_eq!(first.revision(), second.revision(), "both sessions reached the same number");
    assert_eq!(first.revision_token(), "00f3a91c-1", "eight hex digits and the number");
    assert_eq!(first.expect_revision(&first.revision_token()), Ok(()), "its own revision");
    assert_eq!(first.expect_revision(&second.revision_token()), Err(EditorError::RevisionConflict), "the other session");
}

#[test]
fn req_028_every_change_undo_and_redo_outdates_the_revisions_before_it() {
    let mut editor = editor(SESSION);
    let mut seen = vec![editor.revision_token()];
    for step in ["draw", "undo", "redo"] {
        match step {
            "draw" => draw(&mut editor, 0),
            "undo" => assert!(editor.step(Direction::Undo).is_ok(), "undo the point"),
            _ => assert!(editor.step(Direction::Redo).is_ok(), "redo the point"),
        }
        for old in &seen {
            assert_eq!(editor.expect_revision(old), Err(EditorError::RevisionConflict), "{old} is outdated after {step}");
        }
        seen.push(editor.revision_token());
        assert_eq!(editor.expect_revision(&editor.revision_token()), Ok(()), "the current revision");
    }
    draw(&mut editor, 0);
    assert_eq!(Some(&editor.revision_token()), seen.last(), "an edit without a difference keeps the revision");
}

#[test]
fn req_028_refuses_any_text_other_than_the_current_revision_without_changing_anything() {
    let mut editor = editor(SESSION);
    draw(&mut editor, 0);
    draw(&mut editor, 1);
    editor.step(Direction::Undo).expect("a redo is available");
    let (project, state) = (editor.project().clone(), editor.change_set());
    assert_eq!(editor.expect_revision("00f3a91c-3"), Ok(()), "the exact text");
    for text in [
        "",
        "3",
        "-3",
        "00f3a91c",
        "00f3a91c-",
        "00f3a91c-03",
        "00f3a91c-+3",
        "00f3a91c-4",
        "00f3a91c-18446744073709551619",
        "f3a91c-3",
        "00F3A91C-3",
        "00f3a91c_3",
        " 00f3a91c-3",
        "00f3a91c-3 ",
        "00f3a91c-3\n",
        "00f3a91c-3-3",
        "\"00f3a91c-3\"",
        "00f3a91c-３",
    ] {
        assert_eq!(editor.expect_revision(text), Err(EditorError::RevisionConflict), "{text:?}");
        assert_eq!((editor.project(), editor.change_set()), (&project, state), "nothing changes after {text:?}");
    }
    editor.step(Direction::Redo).expect("the redo survives");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [1, 1], "the redo restores the second point");
}
