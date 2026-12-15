//! A local model is NOT the user's Pi agent. Import only validated, declarative
//! model metadata. A helper path is untrusted until explicitly reviewed.
use super::{Path, PathBuf, THINKING, Value, io, json};
use serde::Deserialize;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::io::Read;

pub(crate) const PROVIDER: &str = "cliproxyapi";
const API: &str = "openai-responses";
pub(crate) const CHOICES: &str = "pi-local";
pub(crate) const FLAG: &str = "--local";
pub(crate) const APPROVAL: &str = "FM_SCOUTR_PI_APPROVED";
const MAX_FILE: u64 = 1 << 20;
fn invalid() -> io::Error {
    io::Error::other(
        "Unsupported local Pi configuration. Check models.json and settings.json; no fallback.",
    )
}

#[derive(Deserialize)]
struct Registry {
    providers: Providers,
}
#[derive(Deserialize)]
struct Providers {
    cliproxyapi: Provider,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Provider {
    base_url: String,
    api: String,
    api_key: String,
    models: Vec<Box<RawValue>>,
    #[serde(default)]
    auth_header: Option<bool>,
}

// Keep each raw entry separate. Deserializing to Value first would collapse
// duplicate keys, including duplicate api and baseUrl fields.
#[derive(Default)]
struct Identity {
    claims: Vec<String>,
    fields: usize,
}

impl<'de> Deserialize<'de> for Identity {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{IgnoredAny, MapAccess, Visitor};

        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Identity;

            fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
                out.write_str("a model object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Identity, A::Error> {
                let mut identity = Identity::default();
                while let Some(key) = map.next_key::<String>()? {
                    if key == "id" {
                        identity.fields += 1;
                        let raw = map.next_value::<Box<RawValue>>()?;
                        if let Ok(id) = serde_json::from_str::<String>(raw.get())
                            && valid_id(&id)
                        {
                            identity.claims.push(id);
                        }
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(identity)
            }
        }
        d.deserialize_map(Object)
    }
}

impl Identity {
    fn id(self) -> Option<String> {
        if self.fields != 1 {
            return None;
        }
        self.claims.into_iter().next()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Binding {
    #[serde(default, deserialize_with = "present_string")]
    api: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    base_url: Option<String>,
}

fn present_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    // When present, null and non-string values are not inheritance.
    String::deserialize(d).map(Some)
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ExcludedModel {
    pub id: Option<String>,
    pub position: usize,
    pub reason: Exclusion,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exclusion {
    Identity,
    Duplicate,
    Binding,
    Anthropic,
    Api,
    Endpoint,
    Metadata,
}

impl Exclusion {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Identity => "Missing or invalid model ID",
            Self::Duplicate => "Ambiguous model ID",
            Self::Binding => "Invalid or duplicate API or destination",
            Self::Anthropic => "Anthropic Messages transport is not supported",
            Self::Api => "Unsupported model transport",
            Self::Endpoint => "Model-specific destinations are not supported",
            Self::Metadata => "Invalid or unsupported model metadata",
        }
    }
}

fn valid_id(id: &str) -> bool {
    id.len() <= 96
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn compatible(raw: &RawValue) -> Result<Model, Exclusion> {
    let Binding { api, base_url } =
        serde_json::from_str(raw.get()).map_err(|_| Exclusion::Binding)?;
    match api.as_deref() {
        Some("anthropic-messages") => return Err(Exclusion::Anthropic),
        Some(other) if other != API => return Err(Exclusion::Api),
        _ => {}
    }
    if base_url.is_some() {
        return Err(Exclusion::Endpoint);
    }
    let m: Model = serde_json::from_str(raw.get()).map_err(|_| Exclusion::Metadata)?;
    if !m.valid_levels()
        || m.input
            .iter()
            .any(|v| !matches!(v.as_str(), "text" | "image"))
        || m.context_window == Some(0)
        || m.max_tokens == Some(0)
    {
        return Err(Exclusion::Metadata);
    }
    Ok(m)
}

// Do not pass names, cost, paths, shell expressions, extra headers, model-
// specific endpoints, arbitrary compatibility switches, settings, etc. to Pi.
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Model {
    #[serde(default)]
    thinking_level_map: std::collections::BTreeMap<String, Option<String>>,
    pub id: String,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    api: Option<String>,
    #[serde(default)]
    context_window: Option<u32>,
    #[serde(default)]
    max_tokens: Option<u32>,
    #[serde(default)]
    input: Vec<String>,
    #[serde(default, deserialize_with = "discard")]
    cost: (),
}
fn discard<'de, D: serde::Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    serde::de::IgnoredAny::deserialize(d).map(|_| ())
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Preferences {
    model_thinking_levels: std::collections::BTreeMap<String, String>,
    default_provider: Option<String>,
    default_model: Option<String>,
    default_thinking_level: Option<String>,
    enabled_models: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Profile {
    pub models: Vec<Model>,
    pub excluded: Vec<ExcludedModel>,
    pub command: String,
    pub base_url: String,
    pub preferred: Option<String>,
    pub effort: Option<String>,
    per_model: std::collections::BTreeMap<String, String>,
    digest: String,
}

impl Model {
    // Pi v1.10.0, packages/ai/src/models.ts getSupportedThinkingLevels.
    pub(crate) fn levels(&self) -> Vec<&'static str> {
        if !self.reasoning {
            return vec!["off"];
        }
        THINKING
            .iter()
            .copied()
            .filter(|level| match self.thinking_level_map.get(*level) {
                Some(value) => value.is_some(),
                None => !matches!(*level, "xhigh" | "max"),
            })
            .collect()
    }
    fn valid_levels(&self) -> bool {
        !self.levels().is_empty()
            && self.thinking_level_map.iter().all(|(level, value)| {
                THINKING.contains(&level.as_str())
                    && value.as_ref().is_none_or(|v| {
                        !v.is_empty()
                            && v.len() <= 32
                            && v.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                    })
            })
    }
}

fn document(path: &Path) -> io::Result<Vec<u8>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 || meta.mode() & 0o022 != 0 {
            return Err(invalid());
        }
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(invalid());
    }
    Ok(bytes)
}

fn valid_base(base: &str) -> bool {
    let Some(port) = base
        .strip_prefix("http://127.0.0.1:")
        .and_then(|v| v.strip_suffix("/v1"))
    else {
        return false;
    };
    port.parse::<u16>()
        .is_ok_and(|p| p != 0 && p != 80 && p.to_string() == port)
}

fn helper(command: &str) -> bool {
    // One absolute argument-free program, no shell syntax, variable
    // interpolation, hidden characters, credentials in arguments or options.
    command.len() <= 256
        && command.strip_prefix("!/").is_some_and(|s| {
            s.split('/').all(|segment| {
                !matches!(segment, "" | "." | "..")
                    && segment
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            })
        })
}

impl Profile {
    pub(crate) fn current() -> io::Result<Self> {
        if !cfg!(unix) {
            return Err(invalid());
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(invalid)?;
        Self::load(&home.join(".pi/agent")).map_err(|_| invalid())
    }

    pub(crate) fn load(dir: &Path) -> io::Result<Self> {
        if !cfg!(unix) || std::fs::canonicalize(dir)? != dir {
            return Err(invalid());
        }
        let registry = document(&dir.join("models.json"))?;
        let settings = match document(&dir.join("settings.json")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => b"{}".to_vec(),
            other => other?,
        };
        let provider = serde_json::from_slice::<Registry>(&registry)
            .map_err(|_| invalid())?
            .providers
            .cliproxyapi;
        let prefs: Preferences = serde_json::from_slice(&settings).map_err(|_| invalid())?;
        if provider.api != API
            || !valid_base(&provider.base_url)
            || !helper(&provider.api_key)
            || provider.auth_header == Some(false)
            || provider.models.is_empty()
            || provider.models.len() > 512
        {
            return Err(invalid());
        }
        let identities = provider
            .models
            .iter()
            .map(|raw| serde_json::from_str::<Identity>(raw.get()).unwrap_or_default())
            .collect::<Vec<_>>();
        let mut id_counts = std::collections::BTreeMap::new();
        // Even a malformed row can purport to claim a sibling ID. Quarantine
        // those siblings too; do not treat first-wins or last-wins as identity.
        for id in identities.iter().flat_map(|entry| &entry.claims) {
            *id_counts.entry(id.to_ascii_lowercase()).or_insert(0_u32) += 1;
        }
        let mut models = Vec::new();
        let mut excluded = Vec::new();
        for (index, (identity, raw)) in identities.into_iter().zip(&provider.models).enumerate() {
            let id = identity.id();
            let item = match &id {
                None => Err(Exclusion::Identity),
                Some(id) if id_counts[&id.to_ascii_lowercase()] > 1 => Err(Exclusion::Duplicate),
                Some(_) => compatible(raw),
            };
            match item {
                Ok(m) => models.push(m),
                Err(reason) => excluded.push(ExcludedModel {
                    id,
                    position: index + 1,
                    reason,
                }),
            }
        }
        // Keep the intended model even if excluded. Selection never walks the
        // accepted subset looking for a replacement for a blocked default.
        let requested = if let Some(first) = prefs.enabled_models.first() {
            Some(first.strip_prefix("cliproxyapi/").unwrap_or(first))
        } else if prefs.default_provider.as_deref() == Some(PROVIDER) {
            prefs.default_model.as_deref()
        } else {
            None
        };
        let preferred = requested.and_then(|name| {
            models
                .iter()
                .map(|m| &m.id)
                .chain(excluded.iter().filter_map(|m| m.id.as_ref()))
                .find(|id| id.as_str() == name)
                .cloned()
        });
        let effort = prefs
            .default_thinking_level
            .filter(|s| THINKING.contains(&s.as_str()));
        let mut hash = Sha256::new();
        hash.update((registry.len() as u64).to_le_bytes());
        hash.update(&registry);
        hash.update(&settings);
        Ok(Self {
            models,
            excluded,
            command: provider.api_key,
            base_url: provider.base_url,
            preferred,
            effort,
            per_model: prefs.model_thinking_levels,
            digest: format!("{:x}", hash.finalize()),
        })
    }

    pub(crate) fn current_model(
        &self,
        chat: &crate::preferences::ChatPreferences,
    ) -> Option<&Model> {
        let saved = chat.choices.get(CHOICES);
        let id = saved
            .and_then(|m| m.get("model"))
            .or(self.preferred.as_ref())?;
        self.models.iter().find(|m| &m.id == id)
    }
    pub(crate) fn selected(&self, chat: &crate::preferences::ChatPreferences) -> Option<Selection> {
        let model = self.current_model(chat)?;
        let saved = chat.choices.get(CHOICES);
        let effort = if model.reasoning {
            let choice = saved
                .and_then(|m| m.get("effort"))
                .or_else(|| self.per_model.get(&format!("{PROVIDER}/{}", model.id)))
                .or(self.effort.as_ref())
                .map_or("medium", String::as_str);
            if !model.levels().contains(&choice) {
                return None;
            }
            choice
        } else {
            "off"
        };

        Some(Selection {
            profile: self.clone(),
            model: model.clone(),
            effort: effort.into(),
        })
    }
}

// Compare the **reviewed** tuple rather than trusting a persistent "consent"
// boolean. The digest also binds all bytes of both files across the ACP boundary.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Selection {
    pub profile: Profile,
    pub model: Model,
    pub effort: String,
}
impl Selection {
    pub(crate) fn approval(&self) -> io::Result<String> {
        self.validate()?;
        let path = Path::new(&self.profile.command[1..]);
        if std::fs::canonicalize(path)? != path {
            return Err(invalid());
        }
        let meta = std::fs::symlink_metadata(path)?;
        if !meta.is_file() {
            return Err(invalid());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() != 1 || meta.mode() & 0o022 != 0 || meta.mode() & 0o111 == 0 {
                return Err(invalid());
            }
            Ok(json!([
                self.profile.digest,
                self.model.id,
                self.effort,
                meta.dev(),
                meta.ino(),
                meta.ctime(),
                meta.ctime_nsec()
            ])
            .to_string())
        }
        #[cfg(not(unix))]
        {
            Err(invalid())
        }
    }

    pub(super) fn restore() -> io::Result<Option<Self>> {
        let token = match std::env::var(APPROVAL) {
            Ok(token) => token,
            Err(std::env::VarError::NotPresent) => return Ok(None),
            Err(_) => return Err(invalid()),
        };
        let approved: Value = serde_json::from_str(&token).map_err(|_| invalid())?;
        let effort = approved[2].as_str().ok_or_else(invalid)?;
        let profile = Profile::current()?;
        let model = profile
            .models
            .iter()
            .find(|m| approved[1] == m.id)
            .ok_or_else(invalid)?
            .clone();
        if !model.levels().contains(&effort) {
            return Err(invalid());
        }
        let selection = Self {
            profile,
            model,
            effort: effort.into(),
        };
        selection.recheck()?;
        Ok(Some(selection))
    }

    pub(super) fn recheck(&self) -> io::Result<()> {
        if std::env::var(APPROVAL).ok().as_deref() != Some(&self.approval().map_err(|_| invalid())?)
        {
            return Err(invalid());
        }
        Ok(())
    }

    fn validate(&self) -> io::Result<()> {
        if Profile::current()? != self.profile {
            return Err(invalid());
        }
        Ok(())
    }

    pub(super) fn matches_state(&self, state: &Value) -> bool {
        let m = &state["model"];
        m["provider"] == PROVIDER
            && m["id"] == self.model.id
            && m["api"] == API
            && m["baseUrl"] == self.profile.base_url
            && m["reasoning"] == self.model.reasoning
            && (!self.model.reasoning || state["thinkingLevel"] == self.effort)
    }

    fn registry(&self) -> Value {
        let mut model =
            json!({"id":self.model.id,"name":self.model.id,"reasoning":self.model.reasoning});
        if let Some(size) = self.model.context_window {
            model["contextWindow"] = json!(size);
        }
        if let Some(size) = self.model.max_tokens {
            model["maxTokens"] = json!(size);
        }
        if !self.model.input.is_empty() {
            model["input"] = json!(self.model.input);
        }
        if !self.model.thinking_level_map.is_empty() {
            model["thinkingLevelMap"] = json!(self.model.thinking_level_map);
        }

        json!({"providers":{ (PROVIDER):{
            "baseUrl":self.profile.base_url,"api":API,
            "apiKey":"!exec /usr/bin/env -i PATH=/usr/bin:/bin \"$FM_SCOUTR_PI_KEY_HELPER\"",
            "models":[model]
        }}})
    }
}

const GUARD: &str = include_str!("transport.cjs");

fn executable(name: &str) -> io::Result<PathBuf> {
    let path = std::env::var_os("PATH").ok_or_else(invalid)?;
    let path = std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
        .ok_or_else(invalid)?;
    std::fs::canonicalize(path)
}

fn npm_entry(cli: &Path) -> io::Result<()> {
    let bad = || io::Error::other("Local models require the pinned npm Pi 1.10.0 CLI on PATH.");
    if !cli.ends_with("dist/bundle/cli.js") {
        return Err(bad());
    }
    let root = cli.ancestors().nth(3).ok_or_else(bad)?;
    let package: Value =
        serde_json::from_slice(&document(&root.join("package.json"))?).map_err(|_| bad())?;
    if package["name"] != "@earendil-works/pi-coding-agent"
        || package["version"] != "1.10.0"
        || package["bin"]["pi"] != "dist/bundle/cli.js"
    {
        return Err(bad());
    }
    Ok(())
}

impl Selection {
    pub(super) fn command(&self, agent: &Path) -> io::Result<std::process::Command> {
        self.recheck()?;
        let cli = executable("pi")?;
        npm_entry(&cli)?;
        let mut command = std::process::Command::new(executable("node")?);
        self.prepare(&mut command, &cli, agent)?;
        Ok(command)
    }

    fn prepare(
        &self,
        command: &mut std::process::Command,
        cli: &Path,
        agent: &Path,
    ) -> io::Result<()> {
        // Never forward the personal profile, proxy variables, node preload
        // environment or API keys. Only Pi resolves the explicitly approved
        // helper at request time. Its text never enters generated JSON or argv.
        let guard = agent.join("transport.cjs");
        std::fs::write(&guard, GUARD)?;
        std::fs::write(
            agent.join("models.json"),
            serde_json::to_vec(&self.registry())?,
        )?;
        std::fs::write(
            agent.join("settings.json"),
            serde_json::to_vec(&json!({
                "cacheWarming":"off", "compaction":{"enabled":false},
                "retry":{"enabled":false,"provider":{"maxRetries":0}}
            }))?,
        )?;
        command
            .env_clear()
            .env("HOME", agent)
            .env("PATH", "/usr/bin:/bin")
            .env("FM_SCOUTR_PI_KEY_HELPER", &self.profile.command[1..])
            .env(
                "FM_SCOUTR_PI_DESTINATION",
                format!("{}/responses", self.profile.base_url),
            )
            .env("FM_SCOUTR_PI_MODEL", &self.model.id)
            .arg("--require")
            .arg(guard)
            .arg(cli)
            .args([
                "--provider",
                PROVIDER,
                "--model",
                &self.model.id,
                "--thinking",
                &self.effort,
            ]);
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests;
