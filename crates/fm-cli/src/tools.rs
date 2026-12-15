//! The MCP server's tools on the command line: `fm tools` lists the tool registry, `fm tool`
//! runs one, `fm live` asks the game bridge what the game is doing, and `fm doctor` checks the
//! chain the bridge needs. Every call goes through `fm_mcp::engine`, in process, as the window
//! makes it: the same schema validation, fog of war and write guard, and no MCP client.
//!
//! `save_*` tools read a save file. `game_*` tools need the game running with the bridge plugin,
//! and `desktop_*` tools click on the desktop, so those two need what the MCP server needs.

mod aliases;
mod questions;

use std::path::PathBuf;
use std::process::ExitCode;

use fm_mcp::engine::{self, ActionSpec, LiveSnapshot, ParamKind, ParamSpec};
use fm_mcp::fog::{self, FogOfWar};
use fm_mcp::reply::Backend;
use fm_mcp::setup::{self, Check, Live, Machine, Status};
use serde_json::{Map, Value, json};

pub(super) fn run(command: &str, args: &[String]) -> Option<ExitCode> {
    Some(match command {
        command if command.starts_with("newgen_") => {
            let name = format!("save_{command}");
            if !engine::catalog().iter().any(|t| t.name == name) {
                return None;
            }
            let mut forwarded = vec![name];
            forwarded.extend_from_slice(args);
            call(&forwarded)
        }
        "tools" => list(args),
        "tool" => call(args),
        "live" => live(args),
        "doctor" => doctor(args),
        command if aliases::recognizes(command) => aliases::run(command, args),
        _ => return None,
    })
}

fn backend_name(backend: Backend) -> &'static str {
    match backend {
        Backend::SaveReader => "save_reader",
        Backend::GameBridge => "game_bridge",
        Backend::DesktopFallback => "desktop_fallback",
        Backend::None => "none",
    }
}

/// `fm tools [--domain SLUG] [--json]`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct ListRequest {
    domain: Option<String>,
    json: bool,
    /// The aligned table even when stdout is not a terminal.
    text: bool,
}

impl ListRequest {
    pub(super) fn parse(options: &[String]) -> Option<Self> {
        let mut request = Self::default();
        let mut rest = options.iter();
        while let Some(flag) = rest.next() {
            match flag.as_str() {
                "--json" if !request.json && !request.text => request.json = true,
                "--text" if !request.text && !request.json => request.text = true,
                "--domain" if request.domain.is_none() => {
                    request.domain = Some(rest.next()?.clone());
                }
                _ => return None,
            }
        }
        Some(request)
    }
}

fn list(args: &[String]) -> ExitCode {
    let Some(request) = ListRequest::parse(args) else {
        return super::usage_error();
    };
    let tools = engine::catalog();
    if let Some(domain) = &request.domain
        && !tools.iter().any(|tool| tool.domain.slug() == domain)
    {
        let mut slugs: Vec<&str> = tools.iter().map(|tool| tool.domain.slug()).collect();
        slugs.sort_unstable();
        slugs.dedup();
        fail!(
            "no tool is in domain {domain:?}; the domains are {}",
            slugs.join(", ")
        );
        return ExitCode::FAILURE;
    }
    let listed = tools.iter().filter(|tool| {
        request
            .domain
            .as_deref()
            .is_none_or(|d| tool.domain.slug() == d)
    });
    if request.json {
        for tool in listed {
            println!("{}", tool_json(tool));
        }
        return ExitCode::SUCCESS;
    }
    let rows: Vec<Vec<Option<String>>> = listed.map(tool_cells).collect();
    super::table::print_listing(
        &TOOL_COLUMNS,
        &rows,
        request.text || super::table::stdout_is_terminal(),
    );
    ExitCode::SUCCESS
}

const TOOL_COLUMNS: [super::table::Column; 5] = [
    super::table::Column::text("Tool", 40),
    super::table::Column::text("Domain", 16),
    super::table::Column::text("Backend", 16),
    super::table::Column::text("Mode", 5),
    super::table::Column::text("Title", 60),
];

pub(super) fn tool_cells(tool: &ActionSpec) -> Vec<Option<String>> {
    let mode = if tool.read_only { "read" } else { "write" };
    vec![
        Some(tool.name.to_owned()),
        Some(tool.domain.slug().to_owned()),
        Some(backend_name(tool.backend).to_owned()),
        Some(mode.to_owned()),
        Some(tool.title.to_owned()),
    ]
}

#[cfg(test)]
fn tool_text(tool: &ActionSpec) -> String {
    super::table::emit(&TOOL_COLUMNS, &[tool_cells(tool)], false).remove(0)
}

pub(super) fn tool_json(tool: &ActionSpec) -> Value {
    json!({
        "name": tool.name,
        "title": tool.title,
        "domain": tool.domain.slug(),
        "backend": backend_name(tool.backend),
        "read_only": tool.read_only,
        "destructive": tool.destructive,
        "description": tool.description,
        "params": tool.params.iter().map(param_json).collect::<Vec<_>>(),
    })
}

fn param_json(param: &ParamSpec) -> Value {
    let mut object = Map::new();
    object.insert("name".into(), json!(param.name));
    let kind = match &param.kind {
        ParamKind::String => "string",
        ParamKind::Integer { minimum, maximum } => {
            object.insert("minimum".into(), json!(minimum));
            object.insert("maximum".into(), json!(maximum));
            "integer"
        }
        ParamKind::Number => "number",
        ParamKind::Boolean => "boolean",
        ParamKind::Enum(values) => {
            object.insert("values".into(), json!(values));
            "enum"
        }
        ParamKind::Json => "json",
    };
    object.insert("kind".into(), json!(kind));
    object.insert("required".into(), json!(param.required));
    object.insert(
        "default".into(),
        param.default.clone().unwrap_or(Value::Null),
    );
    object.insert("description".into(), json!(param.description));
    Value::Object(object)
}

/// `fm tool <name> [--schema | [--args JSON] [--arg KEY=VALUE ...] [--fog on|off] [--apply]
/// [--yes] [--pretty]]`.
#[derive(Debug, Default, PartialEq)]
pub(super) struct CallRequest {
    name: String,
    schema: bool,
    arguments: Map<String, Value>,
    fog: Option<FogOfWar>,
    apply: bool,
    /// `--yes`: skip the question before an `--apply` on a terminal.
    yes: bool,
    pretty: bool,
    /// Each `--arg` as typed, so a parameter the schema types as text can keep its text.
    texts: Vec<(String, String)>,
}

impl CallRequest {
    /// The request, or what is wrong with it.
    pub(super) fn parse(args: &[String]) -> Result<Self, String> {
        const USAGE: &str = "usage";
        let (name, options) = args.split_first().ok_or(USAGE)?;
        let mut request = Self {
            name: name.clone(),
            ..Self::default()
        };
        let mut seen_args = false;
        let mut rest = options.iter();
        while let Some(flag) = rest.next() {
            match flag.as_str() {
                "--schema" if !request.schema => request.schema = true,
                "--apply" if !request.apply => request.apply = true,
                "--yes" | "-y" if !request.yes => request.yes = true,
                "--pretty" if !request.pretty => request.pretty = true,
                "--fog" if request.fog.is_none() => {
                    let mode = rest.next().ok_or(USAGE)?;
                    request.fog = Some(
                        FogOfWar::parse(mode)
                            .ok_or_else(|| format!("--fog takes on or off, not {mode:?}"))?,
                    );
                }
                "--args" if !seen_args => {
                    seen_args = true;
                    let text = rest.next().ok_or(USAGE)?;
                    let Ok(Value::Object(object)) = serde_json::from_str(text) else {
                        return Err(format!("--args takes a JSON object, not {text:?}"));
                    };
                    for (key, value) in object {
                        request.insert(key, value)?;
                    }
                }
                "--arg" => {
                    let pair = rest.next().ok_or(USAGE)?;
                    let (key, value) = pair
                        .split_once('=')
                        .filter(|(key, _)| !key.is_empty())
                        .ok_or_else(|| format!("--arg takes KEY=VALUE, not {pair:?}"))?;
                    request.insert(key.to_owned(), argument_value(value))?;
                    request.texts.push((key.to_owned(), value.to_owned()));
                }
                _ => return Err(USAGE.into()),
            }
        }
        if request.schema
            && (request.apply
                || request.yes
                || request.fog.is_some()
                || !request.arguments.is_empty())
        {
            return Err("--schema takes no arguments".into());
        }
        Ok(request)
    }

    fn insert(&mut self, key: String, value: Value) -> Result<(), String> {
        if key == "apply" {
            return Err("pass --apply rather than an apply argument".into());
        }
        if key == "fog_of_war" {
            return Err("pass --fog on|off rather than a fog_of_war argument".into());
        }
        if self.arguments.contains_key(&key) {
            return Err(format!("argument {key:?} is given twice"));
        }
        self.arguments.insert(key, value);
        Ok(())
    }

    /// Read each `--arg` again as the tool's schema types it: a parameter that takes text keeps
    /// the text as given, so `--arg query=2024` is the string `"2024"`, not the number.
    pub(super) fn type_by(&mut self, params: &[ParamSpec]) {
        for (key, text) in &self.texts {
            let takes_text = params.iter().any(|param| {
                param.name == *key && matches!(param.kind, ParamKind::String | ParamKind::Enum(_))
            });
            if takes_text {
                self.arguments
                    .insert(key.clone(), Value::String(text.clone()));
            }
        }
    }

    /// The arguments the engine is called with: `apply` is set only by `--apply`.
    pub(super) fn engine_arguments(&self) -> Value {
        let mut arguments = self.arguments.clone();
        if self.apply {
            arguments.insert("apply".into(), Value::Bool(true));
        }
        Value::Object(arguments)
    }
}

/// A `--arg` value: JSON when it parses as JSON (a number, `true`, an array, a quoted string),
/// and the text itself otherwise.
pub(super) fn argument_value(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
}

fn printed(value: &Value, pretty: bool) -> String {
    if pretty {
        serde_json::to_string_pretty(value).unwrap_or_default()
    } else {
        value.to_string()
    }
}

fn call(args: &[String]) -> ExitCode {
    let request = match CallRequest::parse(args) {
        Ok(request) => request,
        Err(message) if message == "usage" => return super::usage_error(),
        Err(message) => {
            fail!("{message}");
            return ExitCode::from(2);
        }
    };
    let interactive_args = prompt_for_arguments(args, crate::prompt::interactive());
    execute_request(request, interactive_args, false)
}

fn prompt_for_arguments(args: &[String], interactive: bool) -> bool {
    interactive
        && !args
            .iter()
            .skip(1)
            .any(|s| matches!(s.as_str(), "--args" | "--arg"))
}

fn execute_request(mut request: CallRequest, interactive_args: bool, as_text: bool) -> ExitCode {
    let Some(tool) = engine::action(&request.name) else {
        fail!("no tool is named {:?}; `fm tools` lists them", request.name);
        return ExitCode::FAILURE;
    };
    if request.schema {
        println!("{}", printed(&tool.input_schema, true));
        return ExitCode::SUCCESS;
    }
    if interactive_args && let Err(stop) = questions::fill(&mut request, &tool.params) {
        return stop.exit();
    }
    request.type_by(&tool.params);
    if let Some(mode) = request.fog {
        fog::set(mode);
    }
    if request.apply
        && let Err(code) = confirm_apply(&request, tool.name)
    {
        return code;
    }
    let arguments = request.engine_arguments();
    let preview = !request.apply && engine::requires_apply(tool.name, &arguments);
    match engine::execute(tool.name, &arguments) {
        Ok(result) => {
            println!(
                "{}",
                if as_text {
                    human_text(&result)
                } else {
                    printed(&result, request.pretty)
                }
            );
            if preview {
                warn!("a preview; nothing was written. Pass --apply to run it.");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "{}",
                serde_json::to_string(&error).unwrap_or_else(|_| error.to_string())
            );
            // The engine's next step names server_fog_of_war_set, which lasts only as long as
            // the process: on the command line the flag is the way.
            if error
                .details
                .as_deref()
                .is_some_and(|details| details["fog_of_war"] == "unset")
            {
                note!("pass --fog on (what the game shows) or --fog off (full save data)");
            }
            ExitCode::FAILURE
        }
    }
}

/// A readable outline for people. JSON output stays untouched for scripts.
pub(crate) fn human_text(value: &Value) -> String {
    fn lines(out: &mut Vec<String>, prefix: &str, label: &str, value: &Value) {
        let nested = format!("{prefix}  ");
        match value {
            Value::Object(entries) if !entries.is_empty() => {
                let indent = if label.is_empty() {
                    prefix
                } else {
                    out.push(format!("{prefix}{label}"));
                    &nested
                };
                for (key, v) in entries {
                    lines(out, indent, &format!("{}:", clean(key)), v);
                }
            }
            Value::Array(entries) if !entries.is_empty() => {
                out.push(format!("{prefix}{label} ({})", entries.len()));
                for (i, v) in entries.iter().enumerate() {
                    lines(out, &nested, &format!("[{}]", i + 1), v);
                }
            }
            other => {
                let text = other
                    .as_str()
                    .map(clean)
                    .unwrap_or_else(|| other.to_string());
                out.push(format!("{prefix}{label} {text}").trim_end().to_owned());
            }
        }
    }
    fn clean(s: &str) -> String {
        s.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    }
    let mut out = Vec::new();
    lines(&mut out, "", "", value);
    out.join("\n")
}

/// Before `--apply` runs a write tool on a terminal: run it as a preview, show what it reports,
/// and ask. A tool that only reads, a run with `--yes` and a run with no terminal go straight on.
fn confirm_apply(request: &CallRequest, name: &str) -> Result<(), ExitCode> {
    let previewed = Value::Object(request.arguments.clone());
    if !crate::prompt::should_ask(crate::prompt::interactive(), request.yes)
        || !engine::requires_apply(name, &previewed)
    {
        return Ok(());
    }
    match engine::execute(name, &previewed) {
        Ok(result) => eprintln!("{}", printed(&result, true)),
        Err(error) => {
            fail!("the preview failed: {error}");
            return Err(ExitCode::FAILURE);
        }
    }
    crate::prompt::confirm(&format!("Apply {name}?"), false).map_err(|message| {
        fail!("{message}");
        ExitCode::FAILURE
    })
}

pub(super) fn live_json(snapshot: &LiveSnapshot) -> Value {
    json!({
        "connected": snapshot.connected,
        "addr": snapshot.addr,
        "phase": snapshot.phase,
        "flow_state": snapshot.flow_state,
        "is_live_match": snapshot.is_live_match,
        "match_screen": snapshot.match_screen,
        "open_panels": snapshot.open_panels,
        "error": snapshot.error,
    })
}

/// `fm live`: one `game_state` probe, as JSON; exits 1 when the bridge does not answer.
fn live(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        return super::usage_error();
    }
    let snapshot = engine::probe_live();
    println!("{}", live_json(&snapshot));
    if snapshot.connected {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `fm doctor [--game-dir DIR] [--json]`: the checks `fm-mcp doctor` runs, from the game files
/// to the bridge answering. Exits 1 when one fails.
fn doctor(args: &[String]) -> ExitCode {
    let mut game_dir = None;
    let mut as_json = false;
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--json" if !as_json => as_json = true,
            "--game-dir" if game_dir.is_none() => match rest.next() {
                Some(dir) => game_dir = Some(PathBuf::from(dir)),
                None => return super::usage_error(),
            },
            _ => return super::usage_error(),
        }
    }
    let machine = Machine::from_env(game_dir);
    let saves = newest_saves();
    let live = Live {
        bridge: fm_mcp::game::bridge::ping()
            .map(|reply| reply.to_string())
            .map_err(|error| error.to_string()),
        saves: saves.len(),
        newest_save: saves.first().cloned(),
    };
    let checks = setup::doctor(&machine, &live, &mcp_exe());
    for check in &checks {
        if as_json {
            println!("{}", check_json(check));
        } else {
            let on = super::style::out();
            // `Status` writes with `write_str`, which ignores a width, so pad its text.
            let status = format!("{:>4}", check.status.to_string());
            let status = match check.status {
                Status::Ok => super::style::green(&status, on),
                Status::Warn => super::style::yellow(&status, on),
                Status::Fail => super::style::alarm(&status, on),
            };
            println!("{status}  {:<15} {}", check.name, check.detail);
            if let Some(next) = &check.next {
                println!(
                    "      {:<15} {}",
                    "",
                    super::style::dim(&format!("→ {next}"), on)
                );
            }
        }
    }
    if checks.iter().any(|check| check.status == Status::Fail) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

pub(super) fn check_json(check: &Check) -> Value {
    json!({
        "name": check.name,
        "status": check.status.to_string().to_lowercase(),
        "detail": check.detail,
        "next": check.next,
    })
}

/// The file names of every save this machine holds, newest write first.
fn newest_saves() -> Vec<String> {
    let mut found: Vec<(Option<std::time::SystemTime>, PathBuf)> =
        fm_core::saves::find(&fm_core::saves::roots())
            .into_iter()
            .map(|path| {
                let modified = std::fs::metadata(&path)
                    .and_then(|metadata| metadata.modified())
                    .ok();
                (modified, path)
            })
            .collect();
    found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    found
        .into_iter()
        .map(|(_, path)| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect()
}

/// The `fm-mcp` binary the doctor's registration advice names: the one built beside `fm`, or
/// the bare name on `PATH`.
fn mcp_exe() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|exe| {
            let sibling = exe.with_file_name(format!("fm-mcp{}", std::env::consts::EXE_SUFFIX));
            sibling.exists().then(|| sibling.display().to_string())
        })
        .unwrap_or_else(|| "fm-mcp".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_argument_prompt_in_scripts_or_after_explicit_empty_arguments() {
        let a = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!prompt_for_arguments(&a(&["game_preferences_set"]), false));
        assert!(prompt_for_arguments(
            &a(&["game_preferences_set", "--pretty"]),
            true
        ));
        for options in [vec!["x", "--args", "{}"], vec!["x", "--arg", "a=b"]] {
            assert!(!prompt_for_arguments(&a(&options), true));
        }
    }

    #[test]
    fn human_output_keeps_nested_rows_and_sanitizes_terminal_controls() {
        let text = human_text(&json!({"messages":[{"title":"Test\u{1b}[2J"}]}));
        assert!(text.contains("messages: (1)") && text.contains("title: Test [2J"));
        assert!(!text.contains('\u{1b}'));
    }

    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn an_arg_the_schema_types_as_text_keeps_its_text() {
        let param = |name: &str, kind| ParamSpec {
            name: name.into(),
            kind,
            required: false,
            description: String::new(),
            default: None,
        };
        let params = [
            param("query", ParamKind::String),
            param(
                "limit",
                ParamKind::Integer {
                    minimum: None,
                    maximum: None,
                },
            ),
        ];
        let mut request =
            CallRequest::parse(&args(&["t", "--arg", "query=2024", "--arg", "limit=5"])).unwrap();
        request.type_by(&params);
        let arguments = request.engine_arguments();
        assert_eq!(arguments["query"], json!("2024"));
        assert_eq!(arguments["limit"], json!(5));
    }

    #[test]
    fn a_listing_takes_a_domain_and_json_once_each() {
        assert_eq!(ListRequest::parse(&[]), Some(ListRequest::default()));
        assert_eq!(
            ListRequest::parse(&args(&["--domain", "squad", "--json"])),
            Some(ListRequest {
                domain: Some("squad".into()),
                json: true,
                text: false,
            })
        );
        assert_eq!(ListRequest::parse(&args(&["--json", "--json"])), None);
        assert_eq!(ListRequest::parse(&args(&["--json", "--text"])), None);
        assert_eq!(ListRequest::parse(&args(&["--domain"])), None);
    }

    #[test]
    fn arguments_come_from_json_and_key_value_pairs() {
        let request = CallRequest::parse(&args(&[
            "save_info",
            "--args",
            r#"{"path": "/a.fm"}"#,
            "--arg",
            "limit=5",
            "--arg",
            "name=Benfica",
            "--arg",
            r#"quoted="12""#,
        ]))
        .unwrap();
        assert_eq!(request.name, "save_info");
        assert_eq!(
            request.engine_arguments(),
            json!({"path": "/a.fm", "limit": 5, "name": "Benfica", "quoted": "12"})
        );
    }

    #[test]
    fn yes_is_a_flag_of_its_own_and_takes_no_value() {
        let request = CallRequest::parse(&args(&["game_x", "--apply", "-y"])).unwrap();
        assert!(request.apply && request.yes);
        assert_eq!(request.engine_arguments(), json!({"apply": true}));
        assert!(CallRequest::parse(&args(&["game_x", "--yes", "--yes"])).is_err());
        assert!(CallRequest::parse(&args(&["game_x", "--schema", "--yes"])).is_err());
    }

    #[test]
    fn apply_and_fog_come_only_from_their_flags() {
        let request = CallRequest::parse(&args(&[
            "game_x", "--apply", "--fog", "off", "--arg", "a=1",
        ]))
        .unwrap();
        assert_eq!(request.fog, Some(FogOfWar::Off));
        assert_eq!(request.engine_arguments(), json!({"a": 1, "apply": true}));

        for refused in [
            &["game_x", "--arg", "apply=true"][..],
            &["game_x", "--args", r#"{"apply": true}"#],
            &["game_x", "--arg", "fog_of_war=off"],
            &["game_x", "--arg", "a=1", "--arg", "a=2"],
            &["game_x", "--args", "[1]"],
            &["game_x", "--arg", "=1"],
            &["game_x", "--fog", "maybe"],
            &["game_x", "--schema", "--apply"],
        ] {
            assert!(CallRequest::parse(&args(refused)).is_err(), "{refused:?}");
        }
        assert_eq!(
            CallRequest::parse(&args(&["game_x", "--bogus"])),
            Err("usage".into())
        );
        assert_eq!(CallRequest::parse(&[]), Err("usage".into()));
    }

    #[test]
    fn every_registered_tool_lists_with_its_domain_and_backend() {
        let tools = engine::catalog();
        assert!(!tools.is_empty());
        for tool in &tools {
            let line = tool_text(tool);
            assert!(line.starts_with(&format!("{}\t{}\t", tool.name, tool.domain.slug())));
            let object = tool_json(tool);
            assert_eq!(object["name"], tool.name);
            assert_eq!(
                object["params"].as_array().unwrap().len(),
                tool.params.len()
            );
        }
    }

    #[test]
    fn an_unknown_tool_is_refused_without_a_backend() {
        assert!(engine::action("no_such_tool").is_none());
    }

    #[test]
    fn a_disconnected_probe_prints_its_error() {
        let snapshot = LiveSnapshot::disconnected("127.0.0.1:1".into(), "refused".into());
        let line = live_json(&snapshot);
        assert_eq!(line["connected"], false);
        assert_eq!(line["error"], "refused");
        assert_eq!(line["open_panels"], json!([]));
    }
}
