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

fn discovery_fixture(p: &Path) {
    fs::create_dir_all(p).unwrap();
    for index in 1..=200 {
        image(&p.join(format!("a{index:03}.png")), index as u8);
    }
    fs::write(p.join("config.xml"), b"").unwrap();
}

#[test]
fn discovery_import_and_sync_of_200_faces_remain_distinct() {
    let mut f = Fixture::new();
    let graphics = f.root.path().join("graphics");
    f.pack = graphics.join("faces/NewGen AI Faces");
    discovery_fixture(&f.pack);
    let initial_catalog = fs::read(&f.db).unwrap();
    let found = discover(std::slice::from_ref(&graphics)).unwrap().unwrap();
    assert_eq!(found.path, f.pack.canonicalize().unwrap());
    assert_eq!(found.images, 200);
    assert_eq!(
        f.call(Action::ImportDiscovered, false).unwrap()["images"],
        200
    );
    assert_eq!(fs::read(&f.db).unwrap(), initial_catalog);
    assert!(fs::read(f.xml()).unwrap().is_empty());

    assert_eq!(
        f.call(Action::ImportDiscovered, true).unwrap()["images"],
        200
    );
    let preview = f.call(Action::Preview, false).unwrap();
    assert_eq!(preview["disk"]["adopt_empty_template"], true);
    assert!(fs::read(f.xml()).unwrap().is_empty());
    assert!(f.rows()[0]["face"].is_null());
    let applied = f.sync().unwrap();
    assert_eq!(applied["disk"]["sha256"], preview["disk"]["sha256"]);
    let xml = fs::read_to_string(f.xml()).unwrap();
    assert!(xml.contains("r-20/portrait"));
    assert!(!xml.contains("r-21/portrait") && !xml.contains("2002400001"));
    let backup = applied["disk"]["backup"].as_str().unwrap();
    assert!(
        fs::read(f.pack.join(format!("scoutr-{backup}.bak")))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        f.call(Action::Restore, false).unwrap()["disk"]["would_change"],
        true
    );
    assert_eq!(fs::read_to_string(f.xml()).unwrap(), xml);
    f.call(Action::Restore, true).unwrap();
    assert!(fs::read(f.xml()).unwrap().is_empty());
    assert!(!f.root.path().join("no-source.fm").exists());
}

#[test]
fn discovery_counts_unrelated_logos_separately_but_never_returns_a_partial_match() {
    use super::discovery::discover_with_limits;

    let root = tempdir().unwrap();
    let graphics = root.path().join("graphics");
    let pack = graphics.join("faces/NewGen AI Faces");
    let logos = graphics.join("logos/TCM27");
    fs::create_dir_all(&pack).unwrap();
    fs::create_dir_all(&logos).unwrap();
    image(&pack.join("a001.png"), 1);
    fs::write(pack.join("config.xml"), b"").unwrap();
    // Scale down both limits to avoid creating 71,329 unrelated logos in CI.
    for i in 0..32 {
        fs::write(logos.join(format!("{i}.png")), b"not a portrait").unwrap();
    }
    let roots = [graphics];
    let found = discover_with_limits(&roots, 16, 32).unwrap().unwrap();
    assert_eq!(found.path, pack.canonicalize().unwrap());
    assert_eq!(found.images, 1);
    assert!(discover_with_limits(&roots, 16, 31).is_err());
    assert!(discover_with_limits(&roots, 4, 32).is_err());

    let other = roots[0].join("NewGAN faces");
    fs::create_dir_all(&other).unwrap();
    image(&other.join("a001.png"), 2);
    assert!(
        discover_with_limits(&roots, 16, 32)
            .unwrap_err()
            .to_string()
            .contains("multiple")
    );
}

#[test]
fn discovery_ignores_foreign_mixed_and_df11_folders_and_never_chooses_between_two() {
    let root = tempdir().unwrap();
    let graphics = root.path().join("graphics");
    for name in [
        "DF11 Classic/NewGen AI Faces",
        "D_F-11 Women's/NewGen Faces",
        "LicensedPhotos/NewGen",
        "Regular portraits",
        "NewGen Mixed",
        "NewGen LicensedConfig",
    ] {
        let p = graphics.join(name);
        fs::create_dir_all(&p).unwrap();
        image(&p.join("a001.png"), 1);
    }
    image(&graphics.join("NewGen Mixed/2000000001.png"), 2);
    fs::write(graphics.join("NewGen LicensedConfig/config.xml"),
        br#"<record><list id="maps"><record from="a001" to="graphics/pictures/person/20/portrait"/></list></record>"#).unwrap();
    assert!(discover(std::slice::from_ref(&graphics)).unwrap().is_none());
    let one = graphics.join("faces/NewGen AI Faces");
    fs::create_dir_all(&one).unwrap();
    image(&one.join("a001.png"), 1);
    assert_eq!(
        discover(&[graphics.clone(), one.clone()])
            .unwrap()
            .unwrap()
            .images,
        1
    );
    let two = graphics.join("NewGAN faces");
    fs::create_dir_all(&two).unwrap();
    image(&two.join("a001.png"), 2);
    assert!(
        discover(&[graphics])
            .unwrap_err()
            .to_string()
            .contains("multiple")
    );
}

#[test]
fn changed_discovered_folder_fails_before_catalog_or_foreign_config_is_touched() {
    let mut f = Fixture::new();
    f.pack = f.root.path().join("graphics/NewGen Verified");
    fs::create_dir_all(&f.pack).unwrap();
    image(&f.pack.join("a001.png"), 1);
    let original = fs::read(&f.db).unwrap();
    assert!(f.call(Action::ImportDiscovered, false).is_ok());
    let foreign = br#"<record><list id="maps"><record from="a001" to="graphics/pictures/person/r-21/portrait"/></list></record>"#;
    fs::write(f.xml(), foreign).unwrap();
    assert!(f.call(Action::ImportDiscovered, true).is_err());
    assert_eq!(fs::read(f.xml()).unwrap(), foreign);
    assert_eq!(fs::read(&f.db).unwrap(), original);
    f.call(Action::Import, true).unwrap();
    assert!(f.call(Action::Preview, false).is_err());
    assert!(f.sync().is_err());
    assert_eq!(fs::read(f.xml()).unwrap(), foreign);
}

#[test]
fn empty_template_parser_accepts_only_the_inert_stock_shape() {
    for xml in [
        "",
        "  \r\n",
        "\u{feff} ",
        "<?xml version=\"1.0\"?><record><!--empty--><boolean id=\"preload\" value=\"false\"/><boolean id=\"amap\" value=\"false\"/><list id=\"maps\"/></record>",
    ] {
        assert!(super::discovery::empty_template(xml.as_bytes()), "{xml}");
    }
    for xml in [
        "<record/>",
        "<record>opaque</record>",
        "<record target=\"data\"><list id=\"maps\"/></record>",
        "<record><list id=\"maps\"><record from=\"../outside\" to=\"graphics/pictures/person/5/portrait\"/></list></record>",
        "<!DOCTYPE record [<!ENTITY x \"unexpected\">]><record><list id=\"maps\"/>&x;</record>",
        "<record xmlns=\"urn:x\"><list id=\"maps\"/></record>",
        "<record><list id=\"maps\"/><list id=\"maps\"/></record>",
        "<record><list id=\"maps\"/><boolean id=\"preload\" value=\"true\"/></record>",
        "<record><list id=\"maps\"><?probe no?></list></record>",
    ] {
        assert!(!super::discovery::empty_template(xml.as_bytes()), "{xml}");
    }
    assert!(!super::discovery::empty_template(&vec![
        b' ';
        64 * 1024 + 1
    ]));
}

#[cfg(unix)]
#[test]
fn discovery_and_manual_import_refuse_symlink_ancestors_and_files() {
    use std::os::unix::fs::symlink;
    let mut f = Fixture::new();
    let outside = tempdir().unwrap();
    let external = outside.path().join("NewGen AI Faces");
    fs::create_dir(&external).unwrap();
    image(&external.join("a001.png"), 1);
    let base = f.root.path().join("graphics");
    fs::create_dir(&base).unwrap();
    let alias = base.join("faces");
    symlink(outside.path(), &alias).unwrap();
    f.pack = alias.join("NewGen AI Faces");
    assert!(discover(std::slice::from_ref(&base)).unwrap().is_none());
    assert!(discover(std::slice::from_ref(&f.pack)).unwrap().is_none());
    assert!(f.call(Action::Import, true).is_err());
    f.pack = base.join("NewGen Link File");
    fs::create_dir(&f.pack).unwrap();
    symlink(external.join("a001.png"), f.pack.join("a001.png")).unwrap();
    assert!(discover(&[base]).unwrap().is_none());
    assert!(f.call(Action::ImportDiscovered, true).is_err());
}

#[test]
fn plausible_filenames_without_png_headers_do_not_make_a_candidate() {
    let dir = tempdir().unwrap();
    let pack = dir.path().join("graphics/NewGen Foreign");
    fs::create_dir_all(&pack).unwrap();
    fs::write(pack.join("a001.png"), [0; 64]).unwrap();
    assert!(discover(&[dir.path().join("graphics")]).unwrap().is_none());
}

#[test]
fn discovery_preview_identifies_a_changed_pack_even_when_counts_match() {
    let mut f = Fixture::new();
    f.pack = f.root.path().join("graphics/NewGen Replaced");
    fs::create_dir_all(&f.pack).unwrap();
    let path = f.pack.join("a001.png");
    image(&path, 1);
    let planned = f.call(Action::ImportDiscovered, false).unwrap();
    image(&path, 2);
    let changed = f.call(Action::ImportDiscovered, false).unwrap();
    assert_eq!(planned["images"], changed["images"]);
    assert_ne!(planned["pack_fingerprint"], changed["pack_fingerprint"]);
}

const EXTRAS: [&str; 3] = [
    "NEWGEN FACEPACK INSTRUCTIONS.txt",
    "COMO-ATIVAR.txt",
    "config.xml.disabled",
];

fn flat_pack() -> Fixture {
    let mut f = Fixture::new();
    f.pack = f.root.path().join("graphics/faces/NewGen AI Faces");
    fs::create_dir_all(&f.pack).unwrap();
    image(&f.pack.join("a001.png"), 1);
    fs::write(f.xml(), b"").unwrap();
    f
}

#[cfg(unix)]
#[test]
fn discovery_ignores_only_inert_pack_extras_through_first_sync() {
    use std::os::unix::fs::PermissionsExt;

    let f = flat_pack();
    discovery_fixture(&f.pack);
    let template = br#"<record><boolean id="preload" value="false"/><boolean id="amap" value="false"/><list id="maps"/></record>"#;
    fs::write(f.xml(), template).unwrap();
    let before = fs::read(&f.db).unwrap();
    let plain = f.call(Action::ImportDiscovered, false).unwrap();
    for name in EXTRAS {
        // The disabled XML is not a seed, backup or source of identity.
        let path = f.pack.join(name);
        fs::write(&path, b"\xffnot XML").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    }
    let found = discover(&[f.root.path().join("graphics")])
        .unwrap()
        .unwrap();
    assert_eq!(found.path, f.pack.canonicalize().unwrap());
    assert_eq!(found.images, 200);
    assert_eq!(f.call(Action::ImportDiscovered, false).unwrap(), plain);
    assert_eq!(fs::read(&f.db).unwrap(), before);
    assert_eq!(
        f.call(Action::ImportDiscovered, true).unwrap()["images"],
        200
    );
    let planned = f.call(Action::Preview, false).unwrap();
    assert_eq!(planned["disk"]["adopt_empty_template"], true);
    assert_eq!(fs::read(f.xml()).unwrap(), template);
    assert_eq!(
        f.sync().unwrap()["disk"]["sha256"],
        planned["disk"]["sha256"]
    );
    f.call(Action::Restore, true).unwrap();
    assert_eq!(fs::read(f.xml()).unwrap(), template);
    for name in EXTRAS {
        let path = f.pack.join(name);
        assert_eq!(
            path.symlink_metadata().unwrap().permissions().mode() & 0o777,
            0
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"\xffnot XML");
    }
}

fn rejected_after_import(f: &Fixture) {
    let db = fs::read(&f.db).unwrap();
    assert!(discover(std::slice::from_ref(&f.pack)).unwrap().is_none());
    assert!(f.call(Action::ImportDiscovered, false).is_err());
    assert!(f.call(Action::ImportDiscovered, true).is_err());
    assert!(f.call(Action::Preview, false).is_err());
    assert!(f.sync().is_err());
    assert_eq!(fs::read(&f.db).unwrap(), db);
}

#[test]
fn discovery_rejects_near_misses_extra_files_and_populated_active_xml() {
    let f = flat_pack();
    f.call(Action::ImportDiscovered, true).unwrap();
    for name in [
        "Newgen Facepack Instructions.txt",
        "COMO-ATIVAR.TXT",
        "config.XML.disabled",
        "config.xml.disabled.bak",
        "README.txt",
        "extra.xml",
    ] {
        let path = f.pack.join(name);
        fs::write(&path, b"").unwrap();
        rejected_after_import(&f);
        fs::remove_file(path).unwrap();
    }
    for name in EXTRAS {
        let path = f.pack.join(name);
        fs::create_dir(&path).unwrap();
        rejected_after_import(&f);
        fs::remove_dir(path).unwrap();
    }
    for name in EXTRAS {
        fs::write(f.pack.join(name), b"").unwrap();
    }
    let foreign = br#"<record><list id="maps"><record from="a001" to="graphics/pictures/person/r-20/portrait"/></list></record>"#;
    fs::write(f.xml(), foreign).unwrap();
    rejected_after_import(&f);
    assert_eq!(fs::read(f.xml()).unwrap(), foreign);
}

#[cfg(unix)]
#[test]
fn discovery_rejects_linked_pack_extras() {
    use std::os::unix::fs::symlink;

    let f = flat_pack();
    f.call(Action::ImportDiscovered, true).unwrap();
    let external = f.root.path().join("outside");
    fs::write(&external, b"unrelated").unwrap();
    for name in EXTRAS {
        let path = f.pack.join(name);
        symlink(f.xml(), &path).unwrap();
        rejected_after_import(&f);
        fs::remove_file(&path).unwrap();
        for source in [external.clone(), f.xml(), f.pack.join("a001.png")] {
            fs::hard_link(source, &path).unwrap();
            rejected_after_import(&f);
            fs::remove_file(&path).unwrap();
        }
    }
}

#[test]
fn discovered_pack_without_template_rechecks_before_first_publication() {
    let f = flat_pack();
    fs::remove_file(f.xml()).unwrap();
    f.call(Action::ImportDiscovered, true).unwrap();
    assert!(f.call(Action::Preview, false).is_ok());
    fs::write(f.pack.join("README.txt"), b"foreign").unwrap();
    rejected_after_import(&f);
    assert!(!f.xml().exists());
}

#[cfg(unix)]
#[test]
fn linked_sidecar_is_rejected_even_for_managed_configs() {
    let f = flat_pack();
    f.call(Action::ImportDiscovered, true).unwrap();
    f.sync().unwrap();
    let config = fs::read(f.xml()).unwrap();
    let sidecar = f.pack.join("config.xml.disabled");
    fs::hard_link(f.xml(), &sidecar).unwrap();
    for action in [
        Action::Preview,
        Action::Sync { activate: false },
        Action::Restore,
    ] {
        assert!(f.call(action, false).is_err());
    }
    assert!(f.call(Action::Restore, true).is_err());
    assert_eq!(fs::read(f.xml()).unwrap(), config);
}

#[cfg(unix)]
#[test]
fn linked_sidecar_also_blocks_explicit_import_and_backup_restore() {
    let f = flat_pack();
    let sidecar = f.pack.join("COMO-ATIVAR.txt");
    fs::hard_link(f.pack.join("a001.png"), &sidecar).unwrap();
    assert!(f.call(Action::Import, false).is_err());
    assert!(f.call(Action::Import, true).is_err());
    fs::remove_file(&sidecar).unwrap();
    f.call(Action::ImportDiscovered, true).unwrap();
    let receipt = f.sync().unwrap();
    let hash = receipt["disk"]["backup"].as_str().unwrap();
    fs::hard_link(f.pack.join(format!("scoutr-{hash}.bak")), &sidecar).unwrap();
    let config = fs::read(f.xml()).unwrap();
    assert!(f.call(Action::Restore, false).is_err());
    assert!(f.call(Action::Restore, true).is_err());
    assert_eq!(fs::read(f.xml()).unwrap(), config);
    fs::remove_file(sidecar).unwrap();
    f.call(Action::Restore, true).unwrap();
    assert!(fs::read(f.xml()).unwrap().is_empty());
}

#[test]
fn discovery_without_template_still_allows_valid_sync_and_legacy_state() {
    let f = flat_pack();
    fs::remove_file(f.xml()).unwrap();
    f.call(Action::ImportDiscovered, true).unwrap();
    assert_eq!(f.sync().unwrap()["disk"]["would_change"], true);
    assert_eq!(f.sync().unwrap()["disk"]["would_change"], false);
    let old: State = serde_json::from_str(r#"{"images":{},"bindings":{}}"#).unwrap();
    assert!(!old.discovered);
}

#[test]
fn a_roster_is_built_from_live_flags_and_the_catalog() {
    let f = Fixture::new();
    let roster = f.root.path().join("built.json");
    let flags = [
        FlagRow {
            unique_id: 20,
            is_newgen: Some(true),
            is_person_female: Some(false),
        },
        FlagRow {
            unique_id: 21,
            is_newgen: Some(true),
            is_person_female: Some(true),
        },
        FlagRow {
            unique_id: 2002400001,
            is_newgen: Some(false),
            is_person_female: Some(false),
        },
        FlagRow {
            unique_id: 999,
            is_newgen: None,
            is_person_female: None,
        },
    ];
    let preview = write_roster(
        &f.db, &roster, f.snapshot, "built", "male", &flags, false, false,
    )
    .unwrap();
    assert_eq!(preview["classified"], 3);
    assert_eq!(preview["newgen"], 2);
    assert_eq!(preview["female_newgen"], 1);
    assert!(!roster.exists(), "a preview writes nothing");
    let applied = write_roster(
        &f.db, &roster, f.snapshot, "built", "male", &flags, false, true,
    )
    .unwrap();
    assert_eq!(applied["applied"], true);
    let written: Value = serde_json::from_slice(&fs::read(&roster).unwrap()).unwrap();
    assert_eq!(written["career"], "Synthetic");
    assert_eq!(written["build"], "test");
    assert_eq!(written["players"].as_array().unwrap().len(), 2);
    // The roster the flags produced is accepted by the ordinary scan.
    let scan = run(&f.db, &f.pack, &roster, f.snapshot, Action::Scan, false).unwrap();
    assert_eq!(scan["verified"], 2);
    // A different roster needs explicit consent.
    let err = write_roster(
        &f.db, &roster, f.snapshot, "other", "male", &flags, false, true,
    )
    .unwrap_err();
    assert!(err.to_string().contains("replace"));
    write_roster(
        &f.db, &roster, f.snapshot, "other", "male", &flags, true, true,
    )
    .unwrap();
    // Refusals: nothing positive, an unclassified-only batch, and a person absent from the save.
    let none = [FlagRow {
        unique_id: 20,
        is_newgen: Some(false),
        is_person_female: Some(false),
    }];
    assert!(write_roster(&f.db, &roster, f.snapshot, "x", "male", &none, true, false).is_err());
    let unclassified = [FlagRow {
        unique_id: 20,
        is_newgen: None,
        is_person_female: None,
    }];
    assert!(
        write_roster(
            &f.db,
            &roster,
            f.snapshot,
            "x",
            "male",
            &unclassified,
            true,
            false
        )
        .is_err()
    );
    let missing = [FlagRow {
        unique_id: 999,
        is_newgen: Some(true),
        is_person_female: Some(false),
    }];
    assert!(
        write_roster(
            &f.db, &roster, f.snapshot, "x", "male", &missing, true, false
        )
        .is_err()
    );
    // A flagged person the catalog holds as staff is reported and left out of the roster.
    {
        let mut c = Catalog::open(&f.db).unwrap();
        let tx = c.connection.transaction().unwrap();
        insert_table(
            &tx,
            schema::table("staff").unwrap(),
            f.snapshot,
            &[json!({"uid":50,"unique_id":500,"name":"Coach","club_uid":5}).to_string()],
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let with_staff = [
        FlagRow {
            unique_id: 20,
            is_newgen: Some(true),
            is_person_female: Some(false),
        },
        FlagRow {
            unique_id: 500,
            is_newgen: Some(true),
            is_person_female: Some(false),
        },
    ];
    let staff_roster = f.root.path().join("staff.json");
    let built = write_roster(
        &f.db,
        &staff_roster,
        f.snapshot,
        "built",
        "male",
        &with_staff,
        false,
        true,
    )
    .unwrap();
    assert_eq!(built["skipped_staff"], json!([500]));
    assert_eq!(built["newgen"], 1);
    let written: Value = serde_json::from_slice(&fs::read(&staff_roster).unwrap()).unwrap();
    assert_eq!(written["players"].as_array().unwrap().len(), 1);
    assert_eq!(written["players"][0]["unique_id"], 20);
    // A conflicting second row for the same person is a duplicate, not a positive.
    let duplicate = [
        FlagRow {
            unique_id: 20,
            is_newgen: Some(true),
            is_person_female: Some(false),
        },
        FlagRow {
            unique_id: 20,
            is_newgen: Some(false),
            is_person_female: Some(false),
        },
    ];
    let err = write_roster(
        &f.db,
        &staff_roster,
        f.snapshot,
        "x",
        "male",
        &duplicate,
        true,
        false,
    )
    .unwrap_err();
    assert!(err.to_string().contains("duplicate"));
    // A positive row without the female flag, and a zero UID, are refused.
    let no_female = [FlagRow {
        unique_id: 20,
        is_newgen: Some(true),
        is_person_female: None,
    }];
    let err = write_roster(
        &f.db,
        &staff_roster,
        f.snapshot,
        "x",
        "male",
        &no_female,
        true,
        false,
    )
    .unwrap_err();
    assert!(err.to_string().contains("female"));
    let zero = [FlagRow {
        unique_id: 0,
        is_newgen: Some(true),
        is_person_female: Some(false),
    }];
    assert!(
        write_roster(
            &f.db,
            &staff_roster,
            f.snapshot,
            "x",
            "male",
            &zero,
            true,
            false
        )
        .is_err()
    );
    // The roster path may not be the catalog itself.
    assert!(
        write_roster(
            &f.db,
            &f.db,
            f.snapshot,
            "x",
            "male",
            &with_staff,
            true,
            true
        )
        .is_err()
    );
}
