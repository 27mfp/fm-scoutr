//! Person identity for NewGen portraits. An imported player is not by itself proof:
//! the decoded save has no verified generated-person or per-person sex field.
//! Only accept independently confirmed game evidence, never an age, ID range,
//! absent photo, club or filename. In particular a graphics pack is NOT evidence.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sex {
    Male,
    Female,
}

impl Sex {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Male => "male",
            Self::Female => "female",
        }
    }
}

/// Evidence from a trusted local roster, not supplied in a tool request. A missing
/// fact is different from an observed false value. `unique_id` is the FM person
/// UID, not the player object UID.
pub struct Evidence<'a> {
    pub unique_id: u32,
    pub name: &'a str,
    pub birth_date: &'a str,
    pub is_newgen: Option<bool>,
    pub is_person_female: Option<bool>,
    pub portrait_address: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Portrait {
    pub unique_id: u32,
    pub sex: Sex,
}

impl Portrait {
    /// Resolve only exact matches. A default portrait or stale binding cannot
    /// override an explicit negative or fill a missing generation flag.
    pub fn resolve(
        person_uid: Option<u32>,
        name: &str,
        birth_date: Option<&str>,
        evidence: &Evidence<'_>,
    ) -> Option<Self> {
        let unique_id = person_uid?;
        if matches!(unique_id, 0 | u32::MAX)
            || unique_id != evidence.unique_id
            || name.trim().is_empty()
            || evidence.name != name
            || evidence.birth_date.trim().is_empty()
            || birth_date != Some(evidence.birth_date)
            || evidence.is_newgen != Some(true)
            || evidence
                .portrait_address
                .is_some_and(|s| s != format!("newgen_{unique_id}"))
        {
            return None;
        }
        let sex = if evidence.is_person_female? {
            Sex::Female
        } else {
            Sex::Male
        };
        Some(Self { unique_id, sex })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Evidence<'static> {
        Evidence {
            unique_id: 17,
            name: "Synthetic",
            birth_date: "2008-05-10",
            is_newgen: Some(true),
            is_person_female: Some(true),
            portrait_address: Some("newgen_17"),
        }
    }

    fn resolve(e: &Evidence<'_>) -> Option<Portrait> {
        Portrait::resolve(Some(e.unique_id), "Synthetic", Some("2008-05-10"), e)
    }

    #[test]
    fn exact_evidence_for_either_sex_and_graphic_id() {
        let mut e = fixture();
        assert_eq!(
            resolve(&e),
            Some(Portrait {
                unique_id: 17,
                sex: Sex::Female
            })
        );
        e.is_person_female = Some(false);
        e.portrait_address = None; // e.g. a manually verified game filter
        assert_eq!(resolve(&e).unwrap().sex, Sex::Male);
    }

    #[test]
    fn neither_a_high_id_nor_missing_photos_are_evidence() {
        for state in [Some(false), None] {
            for id in [17, 2_002_000_123, u32::MAX] {
                let mut e = fixture();
                e.unique_id = id;
                e.portrait_address = None;
                e.is_newgen = state;
                assert_eq!(resolve(&e), None);
            }
        }
        for address in ["newgen_170", "person_default", "person_17", "r-17", ""] {
            let mut e = fixture();
            e.portrait_address = Some(address);
            assert_eq!(resolve(&e), None);
        }
    }

    #[test]
    fn reject_recycled_ids_incomplete_or_stale_bindings() {
        let mut e = fixture();
        assert!(Portrait::resolve(None, e.name, Some(e.birth_date), &e).is_none());
        assert!(Portrait::resolve(Some(16), e.name, Some(e.birth_date), &e).is_none());
        assert!(Portrait::resolve(Some(17), "Other", Some(e.birth_date), &e).is_none());
        assert!(Portrait::resolve(Some(17), e.name, None, &e).is_none());
        e.birth_date = "2007-05-10";
        assert!(resolve(&e).is_none());
        e = fixture();
        e.is_person_female = None;
        assert!(resolve(&e).is_none());
    }
}
