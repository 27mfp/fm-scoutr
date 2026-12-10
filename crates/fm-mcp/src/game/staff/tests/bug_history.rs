//! #233: role, visibility, renderer and link markup jointly identify a staff-name cell.
use super::*;
#[test]
fn name_cell_classification_is_independent_of_label_and_wrapper_depth() {
    for dept in [true, false] {
        for shown in [true, false] {
            for linked in [true, false] {
                for renderer in ["text", "primary-text", "adjectives-badge"] {
                    for excluded in [
                        None,
                        Some("NationLink"),
                        Some("column-headers"),
                        Some("ClubLink"),
                        Some("TeamLink"),
                        Some("PlayerLink"),
                        Some("ScrollView_Headers"),
                    ] {
                        for depth in 0..3 {
                            let mut anc = vec!["View"; depth];
                            anc.push(if dept { CONTRACTS } else { "StaffSearchReport" });
                            anc.extend(excluded);
                            let el = cell(
                                "0/2/1/1",
                                renderer,
                                if linked {
                                    "<color=#fff><link=\"0\">Jordan</link></color>"
                                } else {
                                    "Jordan"
                                },
                                &anc,
                                shown,
                            );
                            let expected = shown
                                && linked
                                && excluded.is_none()
                                && (renderer == "primary-text" || (dept && renderer == "text"));
                            assert_eq!(
                                name_cell(&el, !dept),
                                expected,
                                "dept={dept} renderer={renderer} excluded={excluded:?} visible={shown} linked={linked}"
                            );
                        }
                    }
                }
            }
        }
    }
}

// #224/#229: the active tab is the *local* departmental ancestor on the button side of TabButtons.
#[test]
fn department_tab_identity_does_not_depend_on_translated_caption_or_skin_wrappers() {
    for dept in [
        "CoachingTeamTabGridCompositionSet",
        "RecruitmentTeamTabGridCompositionSet",
        "InternationalCoachingTeamTabGridCompositionSet",
    ] {
        for depth in 0..4 {
            for bar in [true, false] {
                for visible in [true, false] {
                    for enabled in [true, false] {
                        let mut ancestors = vec!["TemplateContainer"; depth];
                        ancestors.extend([
                            dept,
                            if bar { "TabButtons" } else { "TabsContent" },
                            ALL,
                        ]);
                        let mut tab = cell(
                            "0/2",
                            TAB_TITLE,
                            "Treinadores / Coaches",
                            &ancestors,
                            visible,
                        );
                        tab.enabled = enabled;
                        assert_eq!(
                            tab_key(&tab),
                            (visible && enabled && bar && !dept.starts_with("International"))
                                .then_some(dept)
                        );
                    }
                }
            }
        }
    }
}
