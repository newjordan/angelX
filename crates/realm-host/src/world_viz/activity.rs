use super::Building;
use crate::telemetry::{ToolEventId, ToolOutcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RealmActivity {
    Study,
    Forge,
    Chronicle,
    Dispatch,
    Council,
    Memory,
    Research,
    Errand,
}

impl RealmActivity {
    pub(super) fn running_label(self) -> &'static str {
        match self {
            Self::Study => "study running",
            Self::Forge => "forge running",
            Self::Chronicle => "chronicle running",
            Self::Dispatch => "dispatch running",
            Self::Council => "council running",
            Self::Memory => "memory running",
            Self::Research => "research running",
            Self::Errand => "errand running",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassifiedActivity {
    pub building: Building,
    pub activity: RealmActivity,
}

pub(super) fn tool_leaf(name: &str) -> &str {
    let namespace_leaf = name.rsplit("__").next().unwrap_or(name);
    namespace_leaf
        .rsplit([':', '/', '.'])
        .next()
        .unwrap_or(namespace_leaf)
}

pub fn classify_tool_activity(name: &str, args_summary: &str) -> ClassifiedActivity {
    let leaf = tool_leaf(name).to_ascii_lowercase();
    let args = args_summary
        .chars()
        .take(512)
        .collect::<String>()
        .to_ascii_lowercase();
    let classified = |building, activity| ClassifiedActivity { building, activity };

    if leaf.contains("science")
        || leaf.contains("literature")
        || leaf.contains("research")
        || matches!(
            leaf.as_str(),
            "arxiv"
                | "scholar"
                | "openalex"
                | "crossref"
                | "pubmed"
                | "uniprot"
                | "europepmc"
                | "vision_look"
                | "imagegen"
                | "video"
                | "desktop"
                | "graph"
                | "gpu_stat"
                | "benchmark_compare"
        )
    {
        return classified(Building::Observatory, RealmActivity::Research);
    }
    if leaf.contains("delegate")
        || leaf.contains("swarm")
        || leaf.contains("formation")
        || matches!(
            leaf.as_str(),
            "present"
                | "moa"
                | "consult_model"
                | "code_review"
                | "spawn"
                | "wait_agent"
                | "join_agents"
        )
    {
        return classified(Building::RoundTable, RealmActivity::Council);
    }
    if leaf.contains("memory")
        || leaf.contains("memor")
        || leaf.contains("recall")
        || leaf.contains("compact")
        || leaf.contains("deposit")
    {
        return classified(Building::Chapel, RealmActivity::Memory);
    }
    if leaf.contains("web")
        || leaf == "run"
        || leaf.contains("http")
        || leaf.contains("remote")
        || matches!(
            leaf.as_str(),
            "browser"
                | "push"
                | "fetch"
                | "git_push"
                | "git_fetch"
                | "git_pull"
                | "git_clone"
                | "fleet_status"
                | "vast_instances"
        )
    {
        return classified(Building::Gatehouse, RealmActivity::Dispatch);
    }
    if leaf.starts_with("git_")
        || matches!(
            leaf.as_str(),
            "git" | "git_status" | "git_log" | "git_diff" | "todo" | "notes" | "plan"
        )
    {
        return classified(Building::Rookery, RealmActivity::Chronicle);
    }
    if leaf.contains("write")
        || leaf.contains("edit")
        || leaf.contains("patch")
        || leaf.contains("build")
        || leaf.contains("test")
        || matches!(
            leaf.as_str(),
            "cargo"
                | "check"
                | "lint"
                | "fmt"
                | "str_replace"
                | "tool_repair"
                | "code_mode"
                | "proc_status"
                | "proc_stop"
                | "proc_list"
        )
    {
        return classified(Building::Smithy, RealmActivity::Forge);
    }
    if leaf.contains("read")
        || leaf.contains("search")
        || leaf.contains("grep")
        || leaf.contains("find")
        || leaf.contains("symbol")
        || leaf.contains("definition")
        || leaf.starts_with("lsp_")
        || matches!(
            leaf.as_str(),
            "list_dir" | "outline" | "defs" | "self_map" | "hover" | "references" | "labyrinth"
        )
    {
        return classified(Building::Scriptorium, RealmActivity::Study);
    }

    if matches!(
        leaf.as_str(),
        "shell" | "exec" | "exec_command" | "proc_run"
    ) {
        if [
            "git push",
            "git fetch",
            "git pull",
            "git clone",
            "curl ",
            "wget ",
            "ssh ",
            "scp ",
            "gh ",
        ]
        .iter()
        .any(|verb| args.contains(verb))
        {
            return classified(Building::Gatehouse, RealmActivity::Dispatch);
        }
        if ["git status", "git log", "git commit", "git add", "git diff"]
            .iter()
            .any(|verb| args.contains(verb))
        {
            return classified(Building::Rookery, RealmActivity::Chronicle);
        }
        if [
            "cargo ",
            "cargo",
            "rustc ",
            "make ",
            "ninja ",
            "cmake ",
            "gcc ",
            "clang ",
            "go test",
            "go build",
            "npm test",
            "npm run",
            "pnpm ",
            "yarn ",
            "pytest",
            "unittest",
            "ruff ",
            "mypy ",
            "vitest",
            "jest",
            "tsc",
            "zig ",
        ]
        .iter()
        .any(|verb| args.contains(verb))
        {
            return classified(Building::Smithy, RealmActivity::Forge);
        }
        if ["rg ", "grep ", "fd ", "find "]
            .iter()
            .any(|verb| args.contains(verb))
        {
            return classified(Building::Scriptorium, RealmActivity::Study);
        }
    }

    classified(Building::Keep, RealmActivity::Errand)
}

#[derive(Clone, Debug)]
pub struct ActiveWork {
    pub id: ToolEventId,
    pub operation: String,
    pub literal: String,
    pub landmark: Building,
    pub activity: RealmActivity,
    pub summary: String,
    pub outcome: Option<ToolOutcome>,
    pub(super) seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Herald {
    pub deed: Deed,
    pub running: &'static str,
    pub settled: &'static str,
    pub object: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Deed {
    Study,
    Seek,
    Forge,
    Trial,
    Chronicle,
    Seal,
    Dispatch,
    Council,
    Memory,
    Research,
    Errand,
}

impl Deed {
    pub fn glyph(self) -> char {
        match self {
            Deed::Study | Deed::Seek => '¶',
            Deed::Forge => '⚒',
            Deed::Trial => '⚔',
            Deed::Chronicle | Deed::Seal => '✎',
            Deed::Dispatch => '✉',
            Deed::Council => '⚜',
            Deed::Memory => '☩',
            Deed::Research => '☽',
            Deed::Errand => '♜',
        }
    }
}

impl Herald {
    pub fn text(&self, settled: bool) -> String {
        let verb = if settled { self.settled } else { self.running };
        if self.object.is_empty() {
            format!("{} {verb}", self.deed.glyph())
        } else {
            format!("{} {verb} {}", self.deed.glyph(), self.object)
        }
    }

    pub fn lead_len(&self, settled: bool) -> usize {
        let verb = if settled { self.settled } else { self.running };
        self.deed.glyph().len_utf8() + 1 + verb.len()
    }
}

const HERALD_OBJECT_CHARS: usize = 40;

pub fn herald(name: &str, args_summary: &str) -> Herald {
    let leaf = tool_leaf(name).to_ascii_lowercase();
    let args = parse_args(args_summary);
    let shell = matches!(
        leaf.as_str(),
        "shell" | "exec" | "exec_command" | "proc_run"
    );
    let command = if shell {
        command_head(args.command())
    } else {
        String::new()
    };
    let heralded = |deed, running, settled, object: String| Herald {
        deed,
        running,
        settled,
        object: clip(&object),
    };

    if matches!(
        leaf.as_str(),
        "spawn" | "delegate" | "wait" | "wait_agent" | "wait-agent" | "join_agents"
    ) {
        return heralded(Deed::Council, "Awaiting", "Heard", "the council".into());
    }
    if let Some(object) = trial_object(&leaf, &args) {
        return heralded(Deed::Trial, "Trial by", "Trial by", object);
    }

    let classified = classify_tool_activity(name, args_summary);
    let named = || leaf.replace('_', " ");
    match classified.activity {
        RealmActivity::Study => {
            if [
                "search",
                "grep",
                "find",
                "symbol",
                "definition",
                "references",
            ]
            .iter()
            .any(|verb| leaf.contains(verb))
            {
                let object = args
                    .quoted(&["pattern", "query", "q", "regex", "symbol", "name"])
                    .or_else(|| args.file())
                    .unwrap_or_else(named);
                heralded(Deed::Seek, "Seeking", "Sought", object)
            } else {
                heralded(
                    Deed::Study,
                    "Studying",
                    "Studied",
                    args.file().unwrap_or_else(named),
                )
            }
        }
        RealmActivity::Forge if shell => heralded(Deed::Trial, "Trial by", "Trial by", command),
        RealmActivity::Forge if leaf == "tool_repair" => {
            heralded(Deed::Forge, "Mending", "Mended", "a tool call".into())
        }
        RealmActivity::Forge if leaf == "code_mode" => {
            heralded(Deed::Forge, "Running", "Ran", "code_mode batch".into())
        }
        RealmActivity::Forge => heralded(
            Deed::Forge,
            "Forging",
            "Forged",
            args.file().unwrap_or_else(named),
        ),
        RealmActivity::Chronicle
            if command == "git commit" || matches!(leaf.as_str(), "git_commit" | "commit") =>
        {
            heralded(Deed::Seal, "Sealing", "Sealed", "a commit".into())
        }
        RealmActivity::Chronicle if shell => {
            heralded(Deed::Chronicle, "Chronicling", "Chronicled", command)
        }
        RealmActivity::Chronicle => {
            let object = if leaf.starts_with("git") {
                named()
            } else {
                format!("the {}", named())
            };
            heralded(Deed::Chronicle, "Chronicling", "Chronicled", object)
        }
        RealmActivity::Dispatch if shell => {
            heralded(Deed::Dispatch, "Dispatching", "Dispatched", command)
        }
        RealmActivity::Dispatch if leaf.contains("search") => heralded(
            Deed::Dispatch,
            "Seeking",
            "Sought",
            args.quoted(&["query", "q"]).unwrap_or_else(named),
        ),
        RealmActivity::Dispatch if leaf == "browser" => {
            let target = args
                .host()
                .or_else(|| args.get(&["action"]).map(str::to_string))
                .unwrap_or_else(|| "browser".into());
            heralded(Deed::Dispatch, "Browsing", "Browsed", target)
        }
        RealmActivity::Dispatch => match args.host() {
            Some(host) => heralded(Deed::Dispatch, "Riding to", "Back from", host),
            None => heralded(Deed::Dispatch, "Dispatching", "Dispatched", named()),
        },
        RealmActivity::Council => {
            heralded(Deed::Council, "Convening", "Convened", "the council".into())
        }
        RealmActivity::Memory if leaf.contains("compact") => {
            heralded(Deed::Memory, "Condensing", "Condensed", "the record".into())
        }
        RealmActivity::Memory if leaf.contains("deposit") => heralded(
            Deed::Memory,
            "Enshrining",
            "Enshrined",
            args.quoted(&["key", "title", "name"])
                .unwrap_or_else(|| "a memory".into()),
        ),
        RealmActivity::Memory => heralded(
            Deed::Memory,
            "Recalling",
            "Recalled",
            args.quoted(&["query", "q", "key", "topic"])
                .unwrap_or_else(|| "a memory".into()),
        ),
        RealmActivity::Research if leaf == "vision_look" => {
            let target = args.file().unwrap_or_else(|| "image".into());
            heralded(Deed::Research, "Inspecting", "Inspected", target)
        }
        RealmActivity::Research if leaf == "desktop" => {
            let action = args.get(&["action"]).unwrap_or("desktop");
            let verb = if matches!(action, "status" | "windows" | "cursor" | "screenshot") {
                ("Observing", "Observed")
            } else {
                ("Operating", "Operated")
            };
            heralded(Deed::Research, verb.0, verb.1, format!("desktop {action}"))
        }
        RealmActivity::Research if leaf == "graph" => {
            heralded(Deed::Research, "Charting", "Charted", "live plot".into())
        }
        RealmActivity::Research => heralded(
            Deed::Research,
            "Consulting",
            "Consulted",
            args.quoted(&["query", "q", "term", "search"])
                .map(|query| format!("{} on {query}", named()))
                .unwrap_or_else(named),
        ),
        RealmActivity::Errand if shell => heralded(Deed::Errand, "Running", "Ran", command),
        RealmActivity::Errand => heralded(Deed::Errand, "Wielding", "Wielded", named()),
    }
}

fn trial_object(leaf: &str, args: &ParsedArgs) -> Option<String> {
    match leaf {
        "run_tests" => Some("the test suite".into()),
        "check" => Some("the checker".into()),
        "lint" => Some("the linter".into()),
        "clippy" => Some("clippy".into()),
        "fmt" => Some("the formatter".into()),
        "cargo" => {
            let sub = args
                .raw
                .split_whitespace()
                .next()
                .filter(|word| !word.contains('='))
                .unwrap_or("");
            Some(format!("cargo {sub}").trim_end().to_string())
        }
        _ if leaf.contains("test") => Some("the tests".into()),
        _ if leaf.contains("build") => Some("the build".into()),
        _ => None,
    }
}

struct ParsedArgs<'a> {
    raw: &'a str,
    pairs: Vec<(&'a str, String)>,
}

fn parse_args(raw: &str) -> ParsedArgs<'_> {
    let raw = raw.trim();
    let mut pairs: Vec<(&str, String)> = Vec::new();
    for piece in raw.split(", ") {
        let key = piece.split_once('=').map(|(key, _)| key).filter(|key| {
            !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        match (key, pairs.last_mut()) {
            (Some(key), _) => pairs.push((key, piece[key.len() + 1..].to_string())),
            (None, Some((_, value))) => {
                value.push_str(", ");
                value.push_str(piece);
            }
            (None, None) => {}
        }
    }
    ParsedArgs { raw, pairs }
}

impl ParsedArgs<'_> {
    fn get(&self, keys: &[&str]) -> Option<&str> {
        keys.iter().find_map(|want| {
            self.pairs
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(want))
                .map(|(_, value)| value.trim())
                .filter(|value| !value.is_empty())
        })
    }

    fn command(&self) -> &str {
        self.get(&["cmd", "command", "script"]).unwrap_or(self.raw)
    }

    fn file(&self) -> Option<String> {
        let path = self
            .get(&["path", "file", "file_path", "filename", "target", "dir"])
            .or_else(|| (self.pairs.is_empty() && !self.raw.is_empty()).then_some(self.raw))?;
        let path = path.trim_end_matches('/');
        if matches!(path, "" | ".") {
            return Some("the workspace".into());
        }
        let leaf = path.rsplit('/').next().unwrap_or(path);
        Some(if leaf.is_empty() { path } else { leaf }.to_string())
    }

    fn quoted(&self, keys: &[&str]) -> Option<String> {
        self.get(keys).map(|value| format!("\"{value}\""))
    }

    fn host(&self) -> Option<String> {
        let url = self.get(&["url", "uri", "href"]).unwrap_or(self.raw);
        let rest = url.split_once("://")?.1;
        let host = rest.split(['/', '?', '#']).next()?;
        (!host.is_empty()).then(|| host.to_string())
    }
}

fn command_head(command: &str) -> String {
    let segment = command
        .split(['&', ';', '|'])
        .map(str::trim)
        .find(|segment| {
            !segment.is_empty()
                && !["cd ", "export ", "source ", "set "]
                    .iter()
                    .any(|skip| segment.starts_with(skip))
        })
        .unwrap_or("");
    let short = |word: &str| {
        let word = word.trim_matches(['"', '\'']);
        word.rsplit('/').next().unwrap_or(word).to_string()
    };
    let mut words = segment
        .split_whitespace()
        .skip_while(|word| word.contains('=') && !word.starts_with('-'));
    let Some(program) = words.next() else {
        return String::new();
    };
    let mut head = short(program);
    if let Some(next) = words.next().filter(|word| !word.starts_with('-')) {
        head.push(' ');
        head.push_str(&short(next));
    }
    head
}

fn clip(object: &str) -> String {
    if object.chars().count() <= HERALD_OBJECT_CHARS {
        return object.to_string();
    }
    let mut clipped: String = object.chars().take(HERALD_OBJECT_CHARS - 1).collect();
    clipped.push('…');
    clipped
}
