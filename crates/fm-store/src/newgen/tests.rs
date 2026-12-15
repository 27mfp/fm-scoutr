use super::*;
use crate::{ingest::insert_table, schema};
use std::fs;
use std::path::PathBuf;
use tempfile::{TempDir, tempdir};

struct Fixture {
    root: TempDir,
    db: PathBuf,
    pack: PathBuf,
    roster: PathBuf,
    snapshot: i64,
}

fn image(path: &Path, color: u8) {
    let mut enc = png::Encoder::new(File::create(path).unwrap(), 1, 1);
    enc.set_color(png::ColorType::Rgb);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&[color, 100, 10]).unwrap();
}

use std::fs::File;
impl Fixture {
    fn new() -> Self {
        let root = tempdir().unwrap();
        let db = root.path().join("a.db");
        let pack = root.path().join("NewGen AI Faces");
        fs::create_dir(&pack).unwrap();
        fs::create_dir(pack.join("female")).unwrap();
        image(&pack.join("a001.png"), 1);
        image(&pack.join("a002.png"), 2);
        image(&pack.join("female/f001.png"), 3);
        let roster = root.path().join("confirmed.json");
        let mut f = Self {
            root,
            db,
            pack,
            roster,
            snapshot: 0,
        };
        f.update("A", "Test", false);
        f
    }
    fn update(&mut self, profile: &str, name: &str, extra: bool) {
        let mut c = Catalog::open(&self.db).unwrap();
        let tx = c.connection.transaction().unwrap();
        tx.execute("INSERT INTO snapshots(source,save_name,game,build,size_bytes) VALUES ('no-source.fm','Synthetic','FM27','test',1)",[]).unwrap();
        self.snapshot = tx.last_insert_rowid();
        let mut people = vec![(20, name, false), (21, "Two", true)];
        if extra {
            people.extend([(22, "Three", false), (23, "Four", false)]);
        }
        let mut rows = Vec::new();
        let mut confirmed = Vec::new();
        for (id, name, female) in people {
            rows.push(json!({"uid":id-1,"unique_id":id,"name":name,"birth_date":"2010-01-03","club_uid":5}).to_string());
            confirmed.push(json!({"unique_id":id,"name":name,"birth_date":"2010-01-03","is_newgen":true,"is_person_female":female}));
        }
        rows.push(json!({"uid":41,"unique_id":2002400001,"name":"Unproven","birth_date":"2011-01-01","club_uid":5}).to_string());
        insert_table(&tx, schema::table("players").unwrap(), self.snapshot, &rows).unwrap();
        tx.commit().unwrap();
        fs::write(&self.roster,json!({"profile":profile,"career":"Synthetic","snapshot":self.snapshot,"build":"test","pack_sex":"male","players":confirmed}).to_string()).unwrap();
    }
    fn call(&self, act: Action<'_>, apply: bool) -> Result<Value> {
        run(
            &self.db,
            &self.pack,
            &self.roster,
            self.snapshot,
            act,
            apply,
        )
    }
    fn rows(&self) -> Value {
        self.call(
            Action::List {
                offset: 0,
                limit: 10,
            },
            false,
        )
        .unwrap()["rows"]
            .clone()
    }
    fn xml(&self) -> PathBuf {
        self.pack.join("config.xml")
    }
    fn import(&self) {
        assert_eq!(self.call(Action::Import, true).unwrap()["images"], 3)
    }
    fn sync(&self) -> Result<Value> {
        self.call(Action::Sync { activate: false }, true)
    }
}

fn manual(face: &str) -> Action<'_> {
    Action::Assign {
        unique_id: 20,
        face,
        replace: true,
    }
}

#[test]
fn preview_neither_migrates_catalog_nor_touches_files() {
    let f = Fixture::new();
    let before = fs::read(&f.db).unwrap();
    let scan = f.call(Action::Scan, false).unwrap();
    assert_eq!(
        (scan["verified"].as_u64(), scan["unknown"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(f.call(Action::Import, false).unwrap()["images"], 3);
    assert_eq!(fs::read(&f.db).unwrap(), before);
    f.import();
    let preview = f.call(Action::Preview, false).unwrap();
    assert_eq!(preview["changed"], 2);
    assert!(f.rows()[0]["face"].is_null());
    assert!(!f.xml().exists());
    assert!(!f.root.path().join("no-source.fm").exists());
    assert_eq!(
        f.sync().unwrap()["disk"]["sha256"],
        preview["disk"]["sha256"]
    );
    let xml = fs::read_to_string(f.xml()).unwrap();
    assert!(xml.contains("r-20/portrait") && xml.contains("r-21/portrait"));
    assert!(!xml.contains("person/20") && !xml.contains("r-19") && !xml.contains("Unproven"));
    assert_eq!(f.sync().unwrap()["disk"]["would_change"], false);
}

#[test]
fn manual_survives_incremental_sync_and_pack_exhaustion() {
    let mut f = Fixture::new();
    f.import();
    assert!(f.call(manual("female/f001.png"), true).is_err());
    assert!(f.call(manual("../escape.png"), true).is_err());
    f.call(manual("a002.png"), true).unwrap();
    assert_eq!(f.sync().unwrap()["changed"], 1);
    f.update("A", "Test", true);
    let response = f.sync().unwrap();
    assert_eq!(response["changed"], 1);
    assert_eq!(response["exhausted"], true);
    assert_eq!(response["unassigned"], 1);
    let list = f.rows();
    assert_eq!(list[0]["face"], "a002.png");
    assert_eq!(list[0]["manual"], true);
    assert_eq!(list[1]["face"], "female/f001.png");
    assert_eq!(list[2]["face"], "a001.png");
    assert!(f.call(manual("a001.png"), true).is_err());
    image(&f.pack.join("a003.png"), 4);
    f.call(Action::Import, true).unwrap();
    assert_eq!(f.sync().unwrap()["unassigned"], 0);
}

#[test]
fn recycled_id_and_same_named_careers_cannot_inherit_overrides() {
    let mut f = Fixture::new();
    f.import();
    f.call(manual("a001.png"), true).unwrap();
    f.sync().unwrap();
    f.update("A", "Recycled", false);
    assert!(f.rows()[0]["face"].is_null());
    f.sync().unwrap();
    assert_eq!(f.rows()[0]["face"], "a002.png");
    assert!(f.call(Action::Restore, true).is_err());
    f.update("B", "Recycled", false);
    f.import();
    assert!(f.rows()[0]["face"].is_null());
    assert!(f.sync().is_err());
    f.call(Action::Sync { activate: true }, true).unwrap();
    assert_eq!(f.rows()[0]["face"], "a001.png");
    assert!(f.call(Action::Restore, true).is_err());
    f.update("A", "Test", false);
    assert_eq!(f.rows()[0]["manual"], true);
}

#[test]
fn backup_restores_exact_xml_and_refuses_tampering() {
    let f = Fixture::new();
    f.import();
    f.sync().unwrap();
    let old = fs::read(f.xml()).unwrap();
    f.call(manual("a002.png"), true).unwrap();
    f.sync().unwrap();
    assert_ne!(old, fs::read(f.xml()).unwrap());
    f.call(Action::Restore, true).unwrap();
    assert_eq!(fs::read(f.xml()).unwrap(), old);
    let second = f.sync().unwrap();
    let hash = second["disk"]["backup"].as_str().unwrap();
    fs::write(f.pack.join(format!("scoutr-{hash}.bak")), "changed").unwrap();
    assert!(f.call(Action::Restore, true).is_err());
    fs::write(f.xml(), "foreign").unwrap();
    assert!(f.sync().is_err());
    assert_eq!(fs::read_to_string(f.xml()).unwrap(), "foreign");
}

#[test]
fn reject_duplicates_stale_or_negative_evidence_and_foreign_pack() {
    let f = Fixture::new();
    f.import();
    fs::write(
        f.xml(),
        r#"<record from="df11" to="graphics/pictures/person/20/portrait"/>"#,
    )
    .unwrap();
    assert!(f.sync().is_err());
    assert!(fs::read_to_string(f.xml()).unwrap().contains("df11"));
    let data: Value = serde_json::from_slice(&fs::read(&f.roster).unwrap()).unwrap();
    for field in [
        "is_person_female",
        "is_newgen",
        "name",
        "birth_date",
        "unique_id",
    ] {
        let mut bad = data.clone();
        bad["players"][0][field] = if field == "is_newgen" {
            json!(false)
        } else {
            Value::Null
        };
        fs::write(&f.roster, bad.to_string()).unwrap();
        assert!(f.call(Action::AssignAll, true).is_err());
    }
    let mut duplicate = data.clone();
    duplicate["players"][1] = data["players"][0].clone();
    fs::write(&f.roster, duplicate.to_string()).unwrap();
    assert!(f.call(Action::Scan, false).is_err());
    assert!(
        run(
            &f.db,
            &f.pack,
            &f.roster,
            f.snapshot + 1,
            Action::Scan,
            false
        )
        .is_err()
    );
}

#[test]
fn bad_or_missing_png_never_replaces_the_last_valid_xml() {
    let f = Fixture::new();
    f.import();
    f.sync().unwrap();
    let old = fs::read(f.xml()).unwrap();
    image(&f.pack.join("duplicate.png"), 2);
    assert!(f.call(Action::Import, true).is_err());
    fs::write(f.pack.join("duplicate.png"), b"not png").unwrap();
    assert!(f.call(Action::Import, true).is_err());
    fs::remove_file(f.pack.join("a001.png")).unwrap();
    assert!(f.sync().is_err());
    assert_eq!(fs::read(f.xml()).unwrap(), old);
}

#[cfg(unix)]
#[test]
fn symlink_cannot_redirect_reads_or_publication() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    f.import();
    symlink(f.pack.join("a001.png"), f.pack.join("copy.png")).unwrap();
    assert!(f.call(Action::Import, true).is_err());
    symlink(&f.roster, f.xml()).unwrap();
    assert!(f.sync().is_err());
    assert_eq!(f.call(Action::Scan, false).unwrap()["verified"], 2);
}
#[test]
fn one_time_seed_does_not_make_an_existing_xml_an_identity_oracle() {
    let f = Fixture::new();
    let mut manifest: Value = serde_json::from_slice(&fs::read(&f.roster).unwrap()).unwrap();
    manifest["seed_manual_config"] = json!(true);
    fs::write(&f.roster, manifest.to_string()).unwrap();
    let source = f.pack.join("manual-config.xml.txt");
    for id in ["20", "r-99", "r-2002400001", "r-21"] {
        fs::write(
            &source,
            format!(r#"<record from="a002" to="graphics/pictures/person/{id}/portrait"/>"#),
        )
        .unwrap();
        assert!(f.call(Action::Import, true).is_err());
    }
    let record = r#"<record from="a002" to="graphics/pictures/person/r-20/portrait"/>"#;
    fs::write(&source, format!("<record>{record}{record}</record>")).unwrap();
    assert!(f.call(Action::Import, true).is_err());
    fs::write(&source, record).unwrap();
    assert_eq!(f.call(Action::Import, false).unwrap()["manual"], 1);
    f.import();
    assert!(f.call(Action::Import, true).is_err());
    f.sync().unwrap();
    assert_eq!(f.rows()[0]["face"], "a002.png");
    assert_eq!(f.rows()[0]["manual"], true);
    assert_eq!(fs::read_to_string(source).unwrap(), record);
}

#[test]
fn two_hundred_image_flat_pack_indexes_and_does_not_assign_unknowns() {
    let f = Fixture::new();
    fs::remove_dir_all(f.pack.join("female")).unwrap();
    for i in 1..=200 {
        image(&f.pack.join(format!("a{i:03}.png")), i);
    }
    assert_eq!(f.call(Action::Import, true).unwrap()["images"], 200);
    let response = f.sync().unwrap();
    assert_eq!(response["assigned"], 1); // no female pool; the third row is unverified
    assert_eq!(response["unassigned"], 1);
    assert_eq!(response["unknown"], 1);
    assert!(f.rows()[1]["face"].is_null());
}
