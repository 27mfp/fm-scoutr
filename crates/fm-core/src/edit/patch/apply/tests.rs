use std::fs;

use super::*;
use crate::patch::fixtures::{REGISTERED_BUILD, Scratch};
use crate::patch::{Field, FieldValue, GameDb, Journal};

fn field(name: &str) -> Field {
    Field::named(name).expect("the fixture names a field this build writes")
}

fn read_game_db(path: &Path) -> GameDb {
    let container = Container::open(path).expect("the written save opens");
    let info = SaveInfo::read(&container).expect("the written save has its metadata");
    GameDb::read(&container, &info).expect("the written save has its players")
}

#[test]
fn an_empty_edit_list_is_refused_before_a_save_is_opened() {
    let error = apply(
        Path::new("no-such-save.fm"),
        Path::new("no-such-output.fm"),
        &[],
        false,
        None,
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("at least one edit"), "{error}");
}

#[test]
fn a_borrowed_layout_is_refused_unless_the_caller_allows_it() {
    let scratch = Scratch::new("borrowed");
    let save = scratch.borrowed_save("source.fm");
    let out = scratch.path().join("patched.fm");
    let edits = [(1000, field("ability.current"), 180)];

    let error = apply(&save, &out, &edits, false, None, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("27.0.0+2493426"), "{error}");
    assert!(error.contains(REGISTERED_BUILD), "{error}");
    assert!(error.contains("allow_borrowed_layout"), "{error}");
    assert!(!out.exists(), "a refused apply wrote a file");

    let report = apply(&save, &out, &edits, false, None, true).expect("the caller allowed it");
    assert_eq!(report.output, out);
    assert!(report.edits[0].changed);
}

#[test]
fn an_in_place_output_is_refused() {
    let scratch = Scratch::new("in-place");
    let save = scratch.save("source.fm", REGISTERED_BUILD);
    let before = fs::read(&save).unwrap();
    let error = apply(
        &save,
        &save,
        &[(1000, field("ability.current"), 180)],
        true,
        None,
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("over its own source"), "{error}");
    assert_eq!(
        fs::read(&save).unwrap(),
        before,
        "the source was written to"
    );
}

#[test]
fn edits_that_change_nothing_are_refused() {
    let scratch = Scratch::new("unchanged");
    let save = scratch.save("source.fm", REGISTERED_BUILD);
    let out = scratch.path().join("patched.fm");
    let error = apply(
        &save,
        &out,
        &[(1000, field("ability.current"), 140)],
        false,
        None,
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("nothing to write"), "{error}");
    assert!(!out.exists(), "a refused apply wrote a file");
}

#[test]
fn an_apply_writes_a_verified_candidate_and_journals_only_the_changed_edits() {
    let scratch = Scratch::new("round-trip");
    let save = scratch.save("source.fm", REGISTERED_BUILD);
    let source_bytes = fs::read(&save).unwrap();
    let out = scratch.path().join("patched.fm");
    let journal_path = scratch.path().join("patch.jsonl");
    let edits = [
        (1000, field("ability.current"), 180),
        (1000, field("attribute.acceleration"), 20),
        (1000, field("condition"), 9900),
    ];

    let report =
        apply(&save, &out, &edits, false, Some(&journal_path), false).expect("the fixture applies");

    assert_eq!(report.output, out);
    assert!(report.bytes > 0);
    assert_eq!(report.entries, 3, "the fixture lists three sections");
    assert_eq!(report.journal.as_deref(), Some(journal_path.as_path()));
    assert_eq!(report.edits.len(), 3);
    assert_eq!(report.edits[0].uid, 1000);
    assert_eq!(report.edits[0].field, "ability.current");
    assert_eq!(report.edits[0].before, FieldValue::Number(140));
    assert_eq!(report.edits[0].after, FieldValue::Number(180));
    assert!(report.edits[0].changed);
    assert_eq!(report.edits[1].before, FieldValue::Number(7));
    assert_eq!(report.edits[1].after, FieldValue::Number(20));
    assert!(report.edits[1].changed);
    assert_eq!(report.edits[2].before, FieldValue::Number(9900));
    assert_eq!(report.edits[2].after, FieldValue::Number(9900));
    assert!(!report.edits[2].changed);

    assert_eq!(
        fs::read(&save).unwrap(),
        source_bytes,
        "the source save changed"
    );
    let written = read_game_db(&out);
    assert_eq!(written.ability(1000).unwrap().current, 180);
    assert_eq!(written.attribute(1000, "acceleration").unwrap(), 20);
    assert_eq!(
        written
            .fixed(1000, crate::patch::FixedField::Condition)
            .unwrap(),
        9900
    );

    let journal = Journal::read(&journal_path).expect("the written journal reads back");
    assert_eq!(journal.edits.len(), 2, "an unchanged edit was journaled");
    for (record, edit) in journal
        .edits
        .iter()
        .zip([&report.edits[0], &report.edits[1]])
    {
        assert_eq!(record.uid, edit.uid);
        assert_eq!(record.field, edit.field);
        let field = field(&record.field);
        assert_eq!(field.value_from_bytes(&record.before).unwrap(), edit.before);
        assert_eq!(field.value_from_bytes(&record.after).unwrap(), edit.after);
    }
}

#[test]
fn an_apply_names_its_phases_once_each_in_order() {
    let scratch = Scratch::new("phases");
    let save = scratch.save("source.fm", REGISTERED_BUILD);
    let out = scratch.path().join("patched.fm");
    let mut phases = Vec::new();
    apply_with_progress(
        &save,
        &out,
        &[(1000, field("ability.current"), 180)],
        false,
        None,
        false,
        &mut |phase| phases.push(phase),
    )
    .expect("the apply writes");
    assert_eq!(
        phases,
        [
            Phase::ReadingPlayers,
            Phase::Writing,
            Phase::Verifying,
            Phase::ReadingBack
        ]
    );
}

#[test]
fn a_refused_apply_stops_naming_phases_where_it_stopped() {
    let scratch = Scratch::new("phases-refused");
    let save = scratch.borrowed_save("source.fm");
    let out = scratch.path().join("patched.fm");
    let mut phases = Vec::new();
    apply_with_progress(
        &save,
        &out,
        &[(1000, field("ability.current"), 180)],
        false,
        None,
        false,
        &mut |phase| phases.push(phase),
    )
    .unwrap_err();
    assert_eq!(phases, [Phase::ReadingPlayers]);
}
