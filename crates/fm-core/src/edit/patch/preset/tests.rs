use super::*;
use crate::layouts::fm27;
use crate::patch::fixtures::{REGISTERED_BUILD, Scratch, game_db_bytes, write_save_with_game_db};
use crate::patch::{FieldValue, GameDb};

fn field(name: &str) -> Field {
    Field::named(name).expect("the test names a field this build writes")
}

fn preset(name: &str, fields: &[(&str, PresetOp)]) -> Preset {
    Preset {
        name: String::from(name),
        fields: fields
            .iter()
            .map(|(name, op)| PresetField {
                field: field(name),
                op: *op,
            })
            .collect(),
    }
}

fn read_game_db(path: &Path) -> GameDb {
    let container = crate::Container::open(path).expect("the written save opens");
    let info = crate::SaveInfo::read(&container).expect("the written save has its metadata");
    GameDb::read(&container, &info).expect("the written save has its players")
}

#[test]
fn the_builtin_presets_have_stable_names_and_fields() {
    let builtins = builtin_presets();
    let names: Vec<&str> = builtins.iter().map(|preset| preset.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Match fit",
            "Potential at least 170",
            "Physical +1",
            "Technical +1",
        ]
    );
    let match_fit = builtin_preset("Match fit").expect("the preset is built in");
    assert_eq!(
        match_fit
            .fields
            .iter()
            .map(|field| (field.field.name(), field.op))
            .collect::<Vec<_>>(),
        [
            (String::from("condition"), PresetOp::Set(10_000)),
            (String::from("match_sharpness"), PresetOp::Set(10_000)),
        ]
    );
    let physical = builtin_preset("Physical +1").expect("the preset is built in");
    assert_eq!(
        physical
            .fields
            .iter()
            .map(|field| field.field.name())
            .collect::<Vec<_>>(),
        [
            "attribute.acceleration",
            "attribute.pace",
            "attribute.stamina",
            "attribute.strength",
            "attribute.natural_fitness",
        ]
    );
    assert!(builtin_preset("Physical +2").is_none());
}

#[test]
fn add_clamps_to_the_field_range() {
    let pace = field("attribute.pace");
    assert_eq!(PresetOp::Add(1).target(&pace, 20), 20);
    assert_eq!(PresetOp::Add(-1).target(&pace, 1), 1);
    assert_eq!(PresetOp::Add(5).target(&pace, 18), 20);
    assert_eq!(PresetOp::Add(-5).target(&pace, 18), 13);

    let condition = field("condition");
    assert_eq!(PresetOp::Add(1).target(&condition, 10_000), 10_000);
    assert_eq!(PresetOp::Add(-1).target(&condition, 0), 0);
}

#[test]
fn at_least_never_lowers_a_value() {
    let potential = field("ability.potential");
    assert_eq!(PresetOp::AtLeast(170).target(&potential, 180), 180);
    assert_eq!(PresetOp::AtLeast(170).target(&potential, 100), 170);
}

#[test]
fn set_writes_the_value() {
    let scratch = Scratch::new("set");
    let save = scratch.save("source.fm", REGISTERED_BUILD);
    let out = scratch.path().join("patched.fm");
    let preset = preset("Condition", &[("condition", PresetOp::Set(5000))]);

    let report = apply_preset(&save, &out, &[1000], &preset, false, None, false)
        .expect("the preset applies");
    assert_eq!(report.edits.len(), 1);
    assert_eq!(report.edits[0].before, FieldValue::Number(9900));
    assert_eq!(report.edits[0].after, FieldValue::Number(5000));
    assert_eq!(
        read_game_db(&out)
            .fixed(1000, crate::patch::FixedField::Condition)
            .unwrap(),
        5000
    );
}

#[test]
fn a_preset_that_changes_nothing_is_refused() {
    let scratch = Scratch::new("unchanged");
    let save = scratch.save("source.fm", REGISTERED_BUILD);
    let out = scratch.path().join("patched.fm");
    let preset = preset(
        "Already current",
        &[("ability.current", PresetOp::Set(140))],
    );

    let error = apply_preset(&save, &out, &[1000], &preset, false, None, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("changes nothing"), "{error}");
    assert!(!out.exists(), "a refused preset wrote a file");
}

#[test]
fn a_potential_range_code_is_skipped() {
    let scratch = Scratch::new("range-code");
    let save = scratch.path().join("source.fm");
    let mut bytes = game_db_bytes(4096);
    let at = 4096 + fm27::PLAYER_RECORDS.potential_ability_offset as usize;
    bytes[at..at + 2].copy_from_slice(&(-3i16).to_le_bytes());
    write_save_with_game_db(&save, REGISTERED_BUILD, &bytes);

    let out = scratch.path().join("patched.fm");
    let only_potential = preset(
        "Potential at least 170",
        &[("ability.potential", PresetOp::AtLeast(170))],
    );
    let error = apply_preset(&save, &out, &[1000], &only_potential, false, None, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("changes nothing"), "{error}");

    let with_condition = preset(
        "Range code and condition",
        &[
            ("ability.potential", PresetOp::AtLeast(170)),
            ("condition", PresetOp::Set(5000)),
        ],
    );
    let report = apply_preset(&save, &out, &[1000], &with_condition, false, None, false)
        .expect("the other field still applies");
    assert_eq!(report.edits.len(), 1);
    assert_eq!(report.edits[0].field, "condition");
    assert_eq!(
        read_game_db(&out).ability(1000).unwrap().potential,
        None,
        "the range code was replaced"
    );
}

#[test]
fn a_preset_names_each_phase_once_in_order() {
    let scratch = Scratch::new("preset-phases");
    let save = scratch.save("source.fm", REGISTERED_BUILD);
    let out = scratch.path().join("patched.fm");
    let preset = preset("Condition", &[("condition", PresetOp::Set(5000))]);
    let mut phases = Vec::new();
    apply_preset_with_progress(
        &save,
        &out,
        &[1000],
        &preset,
        false,
        None,
        false,
        &mut |phase| phases.push(phase),
    )
    .expect("the preset applies");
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
