//! Command-line option parsing: which options each command accepts, and its positionals.

/// `--limit=200` and `--limit 200` mean the same thing.
///
/// A joined flag is expanded before any command parses its arguments, so every flag accepts both
/// spellings — and a flag written the joined way can no longer disappear without a word. Only
/// arguments that begin with `--` are split, so a value that holds an `=` (`--set uid.field=5`)
/// is untouched.
pub(crate) fn expand_option_values(args: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    for argument in args {
        match argument.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                out.push(flag.to_owned());
                out.push(value.to_owned());
            }
            _ => out.push(argument),
        }
    }
    out
}

/// The flags every table command shares, once parsed.
pub(crate) struct Options {
    pub(crate) json: bool,
    pub(crate) all: bool,
    pub(crate) active: bool,
    pub(crate) limit: Option<usize>,
    pub(crate) season: Option<u16>,
}

/// The flags one command reads. A flag it does not read is a usage error rather than a silent
/// no-op: `fm hashes --json` asking for machine-readable output must not print prose and exit 0.
pub(crate) fn accepts(command: &str) -> &'static [&'static str] {
    const TABLE: &[&str] = &["--json", "--limit", "--season", "--active", "--names"];
    match command {
        "info" => &["--json"],
        "sections" => &["--json", "--all"],
        "hashes" | "tables" | "perf" | "help" | "--help" | "-h" => &[],
        "players" => &["--json", "--limit", "--names"],
        "table" => TABLE,
        // An unknown command is not this function's job: the dispatch table refuses it below.
        _ => TABLE,
    }
}

/// Parse the shared flags, refusing a value that does not parse and a flag the command never reads.
///
/// `--limit abc` reading the whole table because the value was quietly dropped is the opposite of
/// what the caller asked for, so a bad value is a usage error the way a bad `--season` already is.
/// The same goes for a flag that parses but means nothing to this command.
pub(crate) fn options(command: &str, rest: &[String]) -> Result<Options, String> {
    let accepted = accepts(command);
    let mut parsed = Options {
        json: false,
        all: false,
        active: false,
        limit: None,
        season: None,
    };
    let mut index = 0;
    while index < rest.len() {
        let flag = rest[index].as_str();
        index += 1;
        if flag.starts_with("--") && !accepted.contains(&flag) {
            return Err(format!("{command} takes no {flag}"));
        }
        match flag {
            "--json" => parsed.json = true,
            "--all" => parsed.all = true,
            "--active" => parsed.active = true,
            "--limit" | "--season" | "--names" => {
                let value = rest
                    .get(index)
                    .ok_or_else(|| format!("{flag} needs a value"))?;
                index += 1;
                match flag {
                    "--limit" => {
                        parsed.limit = Some(
                            value
                                .parse()
                                .map_err(|_| format!("{value:?} is not a limit"))?,
                        )
                    }
                    "--season" => {
                        parsed.season = Some(
                            value
                                .parse()
                                .map_err(|_| format!("{value:?} is not a season year"))?,
                        )
                    }
                    // The name map is read before dispatch; this only keeps its value out of the
                    // positionals.
                    _ => {}
                }
            }
            other if other.starts_with("--") => {
                return Err(format!("{other} is not an option here"));
            }
            _ => {}
        }
    }
    Ok(parsed)
}

/// Every positional argument: the save, and for `fm table` the table name.
///
/// The value after an option is never one, which is what keeps `--season 2028` from being read as
/// a table name.
pub(crate) fn positionals(rest: &[String]) -> Vec<&String> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < rest.len() {
        let argument = &rest[index];
        index += 1;
        match argument.as_str() {
            "--limit" | "--season" | "--names" => index += 1,
            flag if flag.starts_with("--") => {}
            _ => out.push(argument),
        }
    }
    out
}
