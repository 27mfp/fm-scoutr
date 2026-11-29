use super::*;
use crate::layouts::fm27;

/// A run of `rows` stage rows, numbered from one, with the fields the walk recognises.
fn stage_table(rows: u32) -> Vec<u8> {
    let layout = &fm27::STAGE_TABLE;
    let mut buf = vec![0u8; (i64::from(rows) * layout.row_bytes + 64) as usize];
    for step in 0..i64::from(rows) {
        let at = (step * layout.row_bytes) as usize;
        let stage_id = (step + 1) as u32;
        let put = |buf: &mut Vec<u8>, offset: i64, bytes: [u8; 4]| {
            let start = at + offset as usize;
            buf[start..start + 4].copy_from_slice(&bytes);
        };
        put(
            &mut buf,
            layout.previous_stage_id_offset,
            (stage_id - 1).to_le_bytes(),
        );
        put(&mut buf, layout.stage_id_offset, stage_id.to_le_bytes());
        put(
            &mut buf,
            layout.stage_id_copy_offset,
            stage_id.to_le_bytes(),
        );
        put(
            &mut buf,
            layout.competition_id_offset,
            (stage_id + 100).to_le_bytes(),
        );
        put(&mut buf, layout.round_offset, 7u32.to_le_bytes());
    }
    buf
}

#[test]
fn the_stage_table_is_found_by_a_chain_and_walked_row_by_row() {
    let layout = &fm27::STAGE_TABLE;
    let game_db = stage_table(layout.chain_rows as u32);
    assert_eq!(find_stage_table_start(&game_db, layout), Some(0));
    let index = read_stage_index(&game_db, layout).expect("the table reads");
    assert_eq!(index.stage_by_id.len(), layout.chain_rows as usize);
    assert_eq!(
        index.stage_by_id.get(&1),
        Some(&StageInfo {
            competition_id: Some(101),
            round_code: Some(7),
        })
    );
    // A row that does not decode resynchronises to the next one, and the gap is counted
    // rather than silently skipped.
    let mut holed = stage_table(layout.chain_rows as u32 + 1);
    let hole_at = (layout.row_bytes * 40 + layout.stage_id_copy_offset) as usize;
    for byte in &mut holed[hole_at..hole_at + 4] {
        *byte = 0xFF;
    }
    let (rows, gaps) = walk_stage_rows(&holed, 0, layout);
    // The one row the hole covers is stepped over, and every row after it is still read.
    assert_eq!(rows.len(), layout.chain_rows as usize);
    assert_eq!(gaps, 1);
}

#[test]
fn round_labels_name_only_the_codes_the_reference_names() {
    assert_eq!(round_label(7), "third_round");
    assert_eq!(round_label(16), "quarter_final");
    assert_eq!(round_label(19), "final");
    assert_eq!(round_label(3), "unknown");
}
