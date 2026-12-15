use super::*;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

const FIRST: &str = "gpt-6.3-astra";
const FAST: &str = "gpt-6.3-astra-fast";
const DEFAULT: &str = "gpt-6.2-sol";
const PROVIDER: &str = "cliproxyapi";
const LOCAL: &str = "http://127.0.0.1:8317/v1";
const CMD: &str = "!/synthetic/pi-test/pinned-helper";
fn docs() -> (Value, Value) {
    let ids = (0..33)
        .map(|idx| format!("test-{idx:02}"))
        .chain([DEFAULT, FAST, FIRST].map(str::to_string))
        .map(|id| {
            json!({"id":id,"name":id,"reasoning":true,"input":["text"],
             "contextWindow":128000,"maxTokens":8192})
        })
        .collect::<Vec<_>>();
    let models = json!({"providers":{(PROVIDER):{"baseUrl":LOCAL, "api":"openai-responses", "apiKey":CMD, "models":ids}}});
    let settings = json!({"defaultProvider":PROVIDER,"defaultModel":DEFAULT,"defaultThinkingLevel":"high",
        "enabledModels":[format!("{PROVIDER}/{FIRST}"), format!("{PROVIDER}/{FAST}")],
        "extensions":["ignore-me"], "packages":["untrusted-test-package"], "telemetry":true,
        "shellPath":"/do-not-execute", "mcpServers":{"not-scoutr":{"command":"forbidden-fixture"}}});
    (models, settings)
}
fn save(dir: &Path, models: &Value, settings: &Value) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(dir.join("models.json"), serde_json::to_vec(models).unwrap()).unwrap();
    fs::write(
        dir.join("settings.json"),
        serde_json::to_vec(settings).unwrap(),
    )
    .unwrap();
    for file in ["models.json", "settings.json"] {
        fs::set_permissions(dir.join(file), fs::Permissions::from_mode(0o600)).unwrap();
    }
    fs::write(dir.join("auth.json"), b"NOT JSON TEST FIXTURE").unwrap();
}

fn parse(models: &Value, settings: &Value) -> std::io::Result<Profile> {
    let dir = super::super::Temp::new().unwrap();
    save(&dir.0, models, settings);
    let loaded = Profile::load(&dir.0);
    assert_eq!(
        fs::read(dir.0.join("auth.json")).unwrap(),
        b"NOT JSON TEST FIXTURE"
    );
    assert_eq!(
        fs::read(dir.0.join("models.json")).unwrap(),
        serde_json::to_vec(models).unwrap()
    );
    assert_eq!(
        fs::read(dir.0.join("settings.json")).unwrap(),
        serde_json::to_vec(settings).unwrap()
    );
    loaded
}
#[test]
fn scoped_startup_retains_all_36_models_with_invalid_auth_and_an_absent_helper() {
    let (models, mut settings) = docs();
    for (enabled, target) in [
        (
            json!([format!("{PROVIDER}/{FIRST}"), format!("{PROVIDER}/{FAST}")]),
            FIRST,
        ),
        (json!([FAST, FIRST]), FAST),
        (json!([]), DEFAULT),
    ] {
        settings["enabledModels"] = enabled;
        let p = parse(&models, &settings).unwrap();
        assert_eq!(p.base_url, LOCAL);
        assert_eq!(p.command, CMD);
        assert_eq!(p.models.len(), 36);
        for id in [FIRST, FAST, DEFAULT] {
            assert_eq!(
                p.models
                    .iter()
                    .filter(|m| m.id == id && m.reasoning)
                    .count(),
                1
            );
        }
        assert_eq!(p.preferred.as_deref(), Some(target));
        assert_eq!(p.effort.as_deref(), Some("high"));
    }
    settings.as_object_mut().unwrap().remove("enabledModels");
    assert_eq!(
        parse(&models, &settings).unwrap().preferred.as_deref(),
        Some(DEFAULT)
    );
}
#[test]
fn invalid_local_preferences_do_not_select_an_unrequested_model() {
    let (models, mut settings) = docs();
    for ids in [
        json!([format!("other/{FIRST}")]),
        json!(["absent"]),
        json!(["*"]),
    ] {
        settings["enabledModels"] = ids;
        if let Ok(p) = parse(&models, &settings) {
            assert!(p.preferred.is_none());
        }
    }
    settings.as_object_mut().unwrap().remove("enabledModels");
    settings["defaultProvider"] = json!("other");
    if let Ok(p) = parse(&models, &settings) {
        assert!(p.preferred.is_none());
    }
    settings["defaultProvider"] = json!(PROVIDER);
    settings["defaultModel"] = json!("absent");
    if let Ok(p) = parse(&models, &settings) {
        assert!(p.preferred.is_none());
    }
    settings["defaultModel"] = json!(DEFAULT);
    settings["defaultThinkingLevel"] = json!("not-an-effort");
    if let Ok(p) = parse(&models, &settings) {
        assert!(p.effort.is_none());
    }
}
#[test]
fn malformed_or_ambiguous_destinations_are_never_silently_normalized() {
    let (mut models, settings) = docs();
    for url in [
        "http://127.0.0.1:0/v1",
        "http://127.0.0.1:65536/v1",
        "http://127.0.0.1.invalid:8317/v1",
        "http://127.0.0.1:8317@other.invalid/v1",
        "http://127.0.0.1:8317/v1?x=1",
        "http://127.0.0.1:8317/v1#x",
        "http://127.0.0.1:8317/v1/other",
        "http://127.0.0.1:8317/../v1",
        "http://127.0.0.1:8317/v1\n",
        "http://127.0.0.1:8317/v1 ",
        "http://127.0.0.1:8317/v1/%2e%2e",
        "http://127.0.0.1:8317/v1\\",
    ] {
        models["providers"][PROVIDER]["baseUrl"] = json!(url);
        assert!(parse(&models, &settings).is_err(), "accepted {url:?}");
    }
}
#[test]
fn foreign_api_ambiguous_model_and_unsupported_credentials_do_not_launch() {
    let (models, settings) = docs();
    for (key, value) in [
        ("api", json!("openai-completions")),
        ("apiKey", json!("NOT_A_REAL_SECRET")),
        ("apiKey", json!("$NOT_A_REAL_SECRET")),
        ("apiKey", json!("!cat /synthetic/path")),
        ("apiKey", json!("!/synthetic/path --unexpected-arguments")),
        ("apiKey", json!("!/synthetic/path;other")),
        ("apiKey", json!("!/synthetic/path\n")),
        ("apiKey", json!("!/synthetic/${NOT_A_VARIABLE}")),
        ("apiKey", json!("!cat /synthetic/path\n!other")),
        ("apiKey", json!("!cat /synthetic/path; other")),
        ("apiKey", json!("!cat /synthetic/path | other")),
        ("apiKey", json!("!cat /synthetic/path\tother")),
        ("apiKey", json!("!")),
        ("apiKey", Value::Null),
        ("models", json!([])),
    ] {
        let mut candidate = models.clone();
        candidate["providers"][PROVIDER][key] = value;
        let Err(error) = parse(&candidate, &settings) else {
            panic!("accepted unsupported {key}");
        };
        assert!(!error.to_string().contains("NOT_A_REAL_SECRET"));
    }
    let mut duplicates = models.clone();
    duplicates["providers"][PROVIDER]["models"][0]["id"] = json!(DEFAULT);
    let profile = parse(&duplicates, &settings).unwrap();
    assert_eq!(profile.models.len(), 34);
    assert_eq!(profile.excluded.len(), 2);
    assert!(
        profile
            .excluded
            .iter()
            .all(|m| m.id.as_deref() == Some(DEFAULT) && m.reason == Exclusion::Duplicate)
    );
}
#[cfg(unix)]
#[test]
fn an_untrusted_link_in_place_of_a_local_profile_input_fails_closed() {
    let (models, settings) = docs();
    let dir = super::super::Temp::new().unwrap();
    for name in ["models.json", "settings.json"] {
        let src = dir.0.join(name);
        let dst = dir.0.join(format!("actual-{name}"));
        save(&dir.0, &models, &settings);
        fs::rename(&src, &dst).unwrap();
        std::os::unix::fs::symlink(&dst, &src).unwrap();
        assert!(Profile::load(&dir.0).is_err(), "accepted a link for {name}");
        fs::remove_file(src).unwrap();
    }
}

#[test]
fn reasoning_level_map_is_per_model_and_extended_levels_are_opt_in() {
    let (mut docs, mut prefs) = docs();
    let mut chat = crate::preferences::ChatPreferences::default();
    let plain = parse(&docs, &prefs).unwrap().selected(&chat).unwrap();
    assert_eq!(
        plain.model.levels(),
        vec!["off", "minimal", "low", "medium", "high"]
    );
    let map = json!({"minimal":null, "high":null, "xhigh":"xhigh", "max":"ultra"});
    docs["providers"][PROVIDER]["models"][35]["thinkingLevelMap"] = map.clone();
    prefs["modelThinkingLevels"] = json!({format!("{PROVIDER}/{FIRST}"):"max"});
    let profile = parse(&docs, &prefs).unwrap();
    let selected = profile.selected(&chat).unwrap();
    assert_eq!(selected.effort, "max");
    assert_eq!(
        selected.model.levels(),
        vec!["off", "low", "medium", "xhigh", "max"]
    );
    assert_eq!(
        selected.registry()["providers"][PROVIDER]["models"][0]["thinkingLevelMap"],
        map
    );
    chat.choices
        .entry(CHOICES.into())
        .or_default()
        .insert("effort".into(), "high".into());
    assert!(profile.selected(&chat).is_none());
    chat.choices
        .get_mut(CHOICES)
        .unwrap()
        .insert("effort".into(), "xhigh".into());
    assert_eq!(profile.selected(&chat).unwrap().effort, "xhigh");
    chat.choices
        .get_mut(CHOICES)
        .unwrap()
        .insert("model".into(), FAST.into());
    assert!(profile.selected(&chat).is_none());
    chat.choices.get_mut(CHOICES).unwrap().remove("effort");
    assert_eq!(profile.selected(&chat).unwrap().effort, "high");
}
#[test]
fn reject_invalid_level_mappings() {
    let (mut docs, prefs) = docs();
    for bad in [
        json!({"high":"!unsafe"}),
        json!({"low":"$TEST"}),
        json!({"foreign":"unknown"}),
        json!({"max":true}),
        json!({"off":null,"minimal":null,"low":null,"medium":null,"high":null}),
    ] {
        docs["providers"][PROVIDER]["models"][35]["thinkingLevelMap"] = bad;
        let profile = parse(&docs, &prefs).unwrap();
        assert_eq!(profile.models.len(), 35);
        assert!(profile.selected(&Default::default()).is_none());
        assert_eq!(profile.excluded.len(), 1);
        assert!(profile.excluded[0].reason == Exclusion::Metadata);
    }
}

#[test]
fn isolated_registry_contains_only_approved_model_and_fixed_auth_recipe() {
    let (mut docs, settings) = docs();
    docs["providers"][PROVIDER]["models"][35]["name"] = json!("do-not-copy");
    docs["providers"][PROVIDER]["models"][35]["cost"] = json!({"odd":"do-not-copy"});
    let profile = parse(&docs, &settings).unwrap();
    let choice = profile.selected(&Default::default()).unwrap();
    let temp = super::super::Temp::new().unwrap();
    let mut command = std::process::Command::new("not-executed");
    command.env("UNTRUSTED_TEST_INPUT", "ignored");
    choice
        .prepare(&mut command, Path::new("/test/pi.js"), &temp.0)
        .unwrap();
    let args: Vec<_> = command.get_args().map(|v| v.to_str().unwrap()).collect();
    assert_eq!(args[0], "--require");
    assert_eq!(
        &args[2..],
        [
            "/test/pi.js",
            "--provider",
            PROVIDER,
            "--model",
            FIRST,
            "--thinking",
            "high"
        ]
    );
    let env = command
        .get_envs()
        .map(|(k, _)| k.to_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        env,
        [
            "FM_SCOUTR_PI_DESTINATION",
            "FM_SCOUTR_PI_KEY_HELPER",
            "FM_SCOUTR_PI_MODEL",
            "HOME",
            "PATH"
        ]
    );
    let registry = fs::read_to_string(temp.0.join("models.json")).unwrap();
    for prohibited in [
        "do-not-copy",
        CMD,
        DEFAULT,
        FAST,
        "extensions",
        "packages",
        "mcpServers",
    ] {
        assert!(!registry.contains(prohibited));
    }
    let generated: Value = serde_json::from_str(&registry).unwrap();
    let provider = &generated["providers"][PROVIDER];
    assert_eq!(provider["models"].as_array().unwrap().len(), 1);
    assert_eq!(provider["models"][0]["id"], FIRST);
    assert_eq!(
        provider["apiKey"],
        r#"!exec /usr/bin/env -i PATH=/usr/bin:/bin "$FM_SCOUTR_PI_KEY_HELPER""#
    );
    let opts: Value =
        serde_json::from_slice(&fs::read(temp.0.join("settings.json")).unwrap()).unwrap();
    assert_eq!(
        opts,
        json!({"cacheWarming":"off","compaction":{"enabled":false},"retry":{"enabled":false,"provider":{"maxRetries":0}}})
    );
    assert!(!temp.0.join("auth.json").exists());
    assert_eq!(
        fs::read_to_string(temp.0.join("transport.cjs")).unwrap(),
        GUARD
    );
}

#[test]
fn rpc_cannot_switch_provider_model_endpoint_or_effort() {
    let (docs, prefs) = docs();
    let selected = parse(&docs, &prefs)
        .unwrap()
        .selected(&Default::default())
        .unwrap();
    let state = json!({"model":{"provider":PROVIDER,"id":FIRST,"api":API,"baseUrl":LOCAL,"reasoning":true},"thinkingLevel":"high"});
    assert!(selected.matches_state(&state));
    for (field, value) in [
        ("provider", json!("other")),
        ("id", json!(DEFAULT)),
        ("baseUrl", json!("http://127.0.0.1:8080/v1")),
        ("api", json!("openai-completions")),
        ("reasoning", json!(false)),
    ] {
        let mut bad = state.clone();
        bad["model"][field] = value;
        assert!(!selected.matches_state(&bad));
    }
    let mut bad = state;
    bad["thinkingLevel"] = json!("medium");
    assert!(!selected.matches_state(&bad));
}

#[test]
fn local_launch_requires_exact_npm_layout_and_version() {
    use std::os::unix::fs::PermissionsExt;
    let temp = super::super::Temp::new().unwrap();
    let cli = temp.0.join("dist/bundle/cli.js");
    assert!(npm_entry(&temp.0.join("shim")).is_err());
    let file = temp.0.join("package.json");
    for version in ["1.9.9", "1.10.0", "1.10.1"] {
        fs::write(&file,json!({"name":"@earendil-works/pi-coding-agent","version":version,"bin":{"pi":"dist/bundle/cli.js"}}).to_string()).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(npm_entry(&cli).is_ok(), version == "1.10.0");
    }
}

#[test]
fn mixed_23_responses_13_messages_keep_only_exact_compatible_models() {
    let (mut docs, mut prefs) = docs();
    let excluded_id = "anthropic-00";
    docs["providers"][PROVIDER]["models"] = json!(
        (0..23)
            .map(|i| json!({"id":format!("responses-{i:02}"),"reasoning":true}))
            .chain((0..13).map(
                |i| json!({"id":format!("anthropic-{i:02}"),"reasoning":true,
                "api":"anthropic-messages","baseUrl":"http://127.0.0.1:9417/v1"})
            ))
            .collect::<Vec<_>>()
    );
    // No quiet substitution for a scoped or saved excluded model.
    prefs["enabledModels"] = json!([format!("{PROVIDER}/{excluded_id}"), "responses-00"]);
    let profile = parse(&docs, &prefs).unwrap();
    assert_eq!(profile.models.len(), 23);
    assert!(
        profile
            .models
            .iter()
            .all(|m| m.id.starts_with("responses-"))
    );
    assert_eq!(profile.excluded.len(), 13);
    for (i, rejected) in profile.excluded.iter().enumerate() {
        assert_eq!(
            rejected.id.as_deref(),
            Some(format!("anthropic-{i:02}").as_str())
        );
        assert_eq!(rejected.position, i + 24);
        assert!(rejected.reason == Exclusion::Anthropic);
    }
    assert_eq!(profile.preferred.as_deref(), Some(excluded_id));
    let mut chat = crate::preferences::ChatPreferences::default();
    assert!(profile.selected(&chat).is_none());
    prefs["enabledModels"] = json!([]);
    prefs["defaultModel"] = json!(excluded_id);
    assert!(parse(&docs, &prefs).unwrap().selected(&chat).is_none());
    prefs["defaultModel"] = json!("responses-00");
    let profile = parse(&docs, &prefs).unwrap();
    chat.choices
        .entry(CHOICES.into())
        .or_default()
        .insert("model".into(), excluded_id.into());
    assert!(profile.selected(&chat).is_none());

    chat.choices
        .get_mut(CHOICES)
        .unwrap()
        .insert("model".into(), "responses-22".into());
    let selection = profile.selected(&chat).unwrap();
    let registry = selection.registry();
    assert_eq!(registry["providers"][PROVIDER]["api"], API);
    assert_eq!(registry["providers"][PROVIDER]["baseUrl"], LOCAL);
    assert_eq!(
        registry["providers"][PROVIDER]["models"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        registry["providers"][PROVIDER]["models"][0]["id"],
        "responses-22"
    );
    let shipped = registry.to_string();
    for prohibited in ["anthropic-", "anthropic-messages", ":9417", CMD] {
        assert!(!shipped.contains(prohibited));
    }
}

#[test]
fn malformed_binding_or_unknown_sensitive_fields_never_enter_the_allowlist() {
    let (mut docs, prefs) = docs();
    docs["providers"][PROVIDER]["models"] = json!([
        {"id":"bound","api":"openai-responses","reasoning":true},
        {"id":"foreign","api":"openai-completions"},
        {"id":"bad-api","api":null},
        {"id":"wrong-type","api":["openai-responses"]},
        {"id":"bad-url","baseUrl":0},
        {"id":"null-url","baseUrl":null},
        {"id":"same-url","baseUrl":LOCAL},
        {"id":"other-url","baseUrl":"http://127.0.0.1:9417/v1"},
        {"id":"credential","apiKey":"!DO_NOT_COPY"},
        {"id":"headers","headers":{"Authorization":"DO_NOT_COPY"}},
        ["apparently-valid-id"],
        {"id":"not a model ID"},
        {"id":"bound","api":"anthropic-messages","baseUrl":LOCAL},
        {"id":"good","api":"openai-responses","reasoning":true}
    ]);
    let profile = parse(&docs, &prefs).unwrap();
    assert_eq!(profile.models.len(), 1);
    assert_eq!(profile.models[0].id, "good");
    assert_eq!(profile.excluded.len(), 13);
    assert!(profile.excluded.iter().map(|m| m.reason).eq([
        Exclusion::Duplicate,
        Exclusion::Api,
        Exclusion::Binding,
        Exclusion::Binding,
        Exclusion::Binding,
        Exclusion::Binding,
        Exclusion::Endpoint,
        Exclusion::Endpoint,
        Exclusion::Metadata,
        Exclusion::Metadata,
        Exclusion::Identity,
        Exclusion::Identity,
        Exclusion::Duplicate
    ]));
    assert!(
        profile
            .excluded
            .iter()
            .filter_map(|m| m.id.as_ref())
            .all(|id| !id.contains("DO_NOT_COPY"))
    );
}

#[test]
fn raw_duplicate_binding_keys_are_excluded_without_harming_other_models() {
    let dir = super::super::Temp::new().unwrap();
    let (docs, prefs) = docs();
    save(&dir.0, &docs, &prefs);
    let doc = format!(
        r#"{{"providers":{{"cliproxyapi":{{"baseUrl":"{LOCAL}",
        "api":"openai-responses","apiKey":"{CMD}","models":[
        {{"id":"ambiguous-api","api":"anthropic-messages","api":"openai-responses"}},
        {{"id":"ambiguous-route","baseUrl":"{LOCAL}","baseUrl":"{LOCAL}"}},
        {{"id":"A","id":"B"}},
        {{"id":"B","reasoning":true}},
        {{"id":"C","id":1e999}},
        {{"id":"C","reasoning":true}},
        {{"id":"available","reasoning":true}}
    ]}}}}}}"#
    );
    fs::write(dir.0.join("models.json"), doc).unwrap();
    let profile = Profile::load(&dir.0).unwrap();
    assert_eq!(profile.models.len(), 1);
    assert_eq!(profile.models[0].id, "available");
    assert_eq!(profile.excluded.len(), 6);
    assert!(profile.excluded[0].reason == Exclusion::Binding);
    assert!(profile.excluded[1].reason == Exclusion::Binding);
    assert!(profile.excluded[2].reason == Exclusion::Identity);
    assert!(profile.excluded[3].reason == Exclusion::Duplicate);
    assert!(profile.excluded[4].reason == Exclusion::Identity);
    assert!(profile.excluded[5].reason == Exclusion::Duplicate);
}
