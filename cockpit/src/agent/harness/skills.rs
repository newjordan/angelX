//! Skills: discovery, catalog, and the `skill` tool.

use super::*;

#[path = "skill_router_native.rs"]
mod skill_router_native;

pub(crate) const MAX_SKILL_FILE_BYTES: usize = 256 * 1024;
pub(crate) const MAX_SKILL_BODY_BYTES: usize = 64 * 1024;
const MAX_PLUGIN_METADATA_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_SKILLS_PER_DIR: usize = 256;

pub(crate) const EMBEDDED_SKILL_SOURCES: &[(&str, &str)] = &[
    (
        "benchmark-inference",
        include_str!("../../../skills/benchmark-inference/SKILL.md"),
    ),
    (
        "competition-loop",
        include_str!("../../../skills/competition-loop/SKILL.md"),
    ),
    (
        "gpu-fleet-recon",
        include_str!("../../../skills/gpu-fleet-recon/SKILL.md"),
    ),
    (
        "hf-model-ops",
        include_str!("../../../skills/hf-model-ops/SKILL.md"),
    ),
    (
        "navigate-code",
        include_str!("../../../skills/navigate-code/SKILL.md"),
    ),
    (
        "research-answer",
        include_str!("../../../skills/research-answer/SKILL.md"),
    ),
    ("plan", include_str!("../../../skills/plan/SKILL.md")),
    (
        "quantize-model",
        include_str!("../../../skills/quantize-model/SKILL.md"),
    ),
    (
        "requesting-code-review",
        include_str!("../../../skills/requesting-code-review/SKILL.md"),
    ),
    (
        "self-modify",
        include_str!("../../../skills/self-modify/SKILL.md"),
    ),
    (
        "serve-local-llm",
        include_str!("../../../skills/serve-local-llm/SKILL.md"),
    ),
    (
        "simplify-code",
        include_str!("../../../skills/simplify-code/SKILL.md"),
    ),
    (
        "systematic-debugging",
        include_str!("../../../skills/systematic-debugging/SKILL.md"),
    ),
    (
        "test-driven-development",
        include_str!("../../../skills/test-driven-development/SKILL.md"),
    ),
    (
        "verify-changes",
        include_str!("../../../skills/verify-changes/SKILL.md"),
    ),
    (
        "write-skill",
        include_str!("../../../skills/write-skill/SKILL.md"),
    ),
];

pub(crate) fn embedded_skills() -> Vec<Skill> {
    EMBEDDED_SKILL_SOURCES
        .iter()
        .filter_map(|(fallback, text)| {
            let skill = parse_skill(text, fallback);
            safe_skill_name(&skill.name).then_some(skill)
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub body: String,
    pub(crate) project_scoped: bool,
    pub(crate) project_key: Option<String>,
    pub(crate) project_root: Option<PathBuf>,
    pub(crate) manual_only: bool,
    pub(crate) base_dir: Option<PathBuf>,
}

impl Skill {
    fn applies_to(&self, workspace: &Path) -> bool {
        if !self.project_scoped {
            return true;
        }
        let identity = crate::platform::workspace_store::repo_identity(workspace);
        self.project_key.as_deref() == Some(identity.key.as_str())
            && self.project_root.as_deref() == Some(identity.root.as_path())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillSummary {
    name: String,
    description: String,
}

pub(crate) const SKILL_HINT_HEADER: &str = "⠥⠉";
pub(crate) const SKILL_HINT_SENTINEL: &str = "⠥⠉";
pub(crate) const MAX_SKILL_AUDIT_ISSUES: usize = 24;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SkillCatalogAudit {
    pub(crate) configured_sources: usize,
    pub(crate) available_sources: usize,
    pub(crate) usable_entries: usize,
    pub(crate) active_skills: usize,
    pub(crate) manual_only_skills: usize,
    pub(crate) rejected_entries: usize,
    pub(crate) capped_entries: usize,
    pub(crate) issues: Vec<SkillAuditIssue>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillAuditIssue {
    pub(crate) source: PathBuf,
    pub(crate) entry: String,
    pub(crate) reason: &'static str,
}

#[derive(Clone, Default)]
struct SkillScan {
    available: bool,
    skills: Vec<Skill>,
    rejected_entries: usize,
    capped_entries: usize,
    issues: Vec<(String, &'static str)>,
}

pub(crate) fn skill_summaries(skills: &[Skill]) -> Vec<SkillSummary> {
    skills
        .iter()
        .filter(|skill| !skill.manual_only)
        .map(|skill| SkillSummary {
            name: skill.name.clone(),
            description: skill.description.clone(),
        })
        .collect()
}

pub(crate) fn safe_skill_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

pub(crate) fn relevant_skill_hint(skills: &[SkillSummary], task: &str) -> Option<String> {
    let name = relevant_skill_name(skills, task)?;
    Some(format!(
        "{SKILL_HINT_HEADER}\n`{name}`\n{SKILL_HINT_SENTINEL}\n\n"
    ))
}

pub(crate) fn relevant_skill_name<'a>(skills: &'a [SkillSummary], task: &str) -> Option<&'a str> {
    skill_router_native::route(skills, task)
}

pub fn load_skills_for(workspace: &Path) -> Vec<Skill> {
    let scoped = |dir: &Path, allow_top_level_dir_symlinks: bool| {
        cached_skill_scan_with_policy(dir, allow_top_level_dir_symlinks)
            .skills
            .into_iter()
            .filter(|skill| skill.applies_to(workspace))
            .collect::<Vec<_>>()
    };
    let mut skills = embedded_skills();
    for (dir, allow_top_level_dir_symlinks) in skill_source_dirs_with_policy(workspace) {
        skills = merge_skills(skills, scoped(&dir, allow_top_level_dir_symlinks));
    }
    skills
}

fn configured_user_skill_dir() -> PathBuf {
    std::env::var_os("ANGEL_SKILLS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".angelX/skills")
        })
}

fn skill_source_dirs_with_policy(workspace: &Path) -> Vec<(PathBuf, bool)> {
    let bundled = std::env::var_os("ANGEL_BUNDLED_SKILLS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::platform::runtime_paths::cockpit_dir().join("skills"));
    let mut dirs = vec![(bundled, false)];
    dirs.extend(repo_skill_dirs(workspace).into_iter().map(|d| (d, false)));
    dirs.extend(plugin_skill_dirs(workspace).into_iter().map(|d| (d, false)));
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for user_dir in [
            home.join(".claude/skills"),
            home.join(".config/opencode/skills"),
            home.join(".agents/skills"),
        ] {
            let allow = user_dir.is_absolute();
            dirs.push((user_dir, allow));
        }
    }
    let configured = configured_user_skill_dir();
    let allow = configured.is_absolute();
    dirs.push((configured, allow));
    dirs
}

pub(crate) fn audit_skills_for(workspace: &Path) -> SkillCatalogAudit {
    let sources = skill_source_dirs_with_policy(workspace);
    let embedded = embedded_skills();
    let mut audit = SkillCatalogAudit {
        configured_sources: sources.len().saturating_add(1),
        available_sources: 1,
        usable_entries: embedded.len(),
        ..SkillCatalogAudit::default()
    };
    let mut active = embedded;
    for (source, allow_top_level_dir_symlinks) in sources {
        let scan = cached_skill_scan_with_policy(&source, allow_top_level_dir_symlinks);
        audit.available_sources += usize::from(scan.available);
        audit.usable_entries += scan.skills.len();
        audit.rejected_entries += scan.rejected_entries;
        audit.capped_entries += scan.capped_entries;
        let applicable = scan
            .skills
            .iter()
            .filter(|skill| skill.applies_to(workspace))
            .cloned()
            .collect();
        active = merge_skills(active, applicable);
        for (entry, reason) in scan.issues {
            if audit.issues.len() >= MAX_SKILL_AUDIT_ISSUES {
                break;
            }
            audit.issues.push(SkillAuditIssue {
                source: source.clone(),
                entry,
                reason,
            });
        }
    }
    audit.active_skills = active.len();
    audit.manual_only_skills = active.iter().filter(|skill| skill.manual_only).count();
    audit
}

pub(crate) fn repo_skill_dirs(workspace: &Path) -> Vec<PathBuf> {
    let start = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf());
    let mut git_root: Option<PathBuf> = None;
    let mut probe: Option<&Path> = Some(start.as_path());
    while let Some(dir) = probe {
        if is_git_root(dir) {
            git_root = Some(dir.to_path_buf());
            break;
        }
        probe = dir.parent();
    }
    let (chain, confinement_root): (Vec<PathBuf>, PathBuf) = match git_root {
        Some(root) => {
            let mut v = Vec::new();
            let mut cur = start.as_path();
            loop {
                v.push(cur.to_path_buf());
                if cur == root {
                    break;
                }
                match cur.parent() {
                    Some(p) => cur = p,
                    None => break,
                }
            }
            v.reverse();
            (v, root)
        }
        None => (vec![start.clone()], start),
    };
    chain
        .into_iter()
        .flat_map(|dir| {
            [
                dir.join(".claude/skills"),
                dir.join(".opencode/skills"),
                dir.join(".agents/skills"),
            ]
        })
        .filter(|dir| {
            dir.canonicalize()
                .is_ok_and(|resolved| resolved.starts_with(&confinement_root))
        })
        .collect()
}

pub(crate) fn plugin_skill_dirs(workspace: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(root) = git_root_for(workspace) {
        let marketplace = root.join(".agents/plugins/marketplace.json");
        if marketplace
            .canonicalize()
            .is_ok_and(|resolved| resolved.starts_with(&root))
        {
            out.extend(
                plugin_skill_dirs_from_marketplace(&marketplace)
                    .into_iter()
                    .filter(|dir| {
                        dir.canonicalize()
                            .is_ok_and(|resolved| resolved.starts_with(&root))
                    }),
            );
        }
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        out.extend(plugin_skill_dirs_from_marketplace(
            &home.join(".agents/plugins/marketplace.json"),
        ));
    }
    out
}

pub(crate) fn git_root_for(start: &Path) -> Option<PathBuf> {
    let start = start.canonicalize().unwrap_or_else(|_| start.to_path_buf());
    let mut probe: Option<&Path> = Some(start.as_path());
    while let Some(dir) = probe {
        if is_git_root(dir) {
            return Some(dir.to_path_buf());
        }
        probe = dir.parent();
    }
    None
}

pub(crate) fn plugin_skill_dirs_from_marketplace(path: &Path) -> Vec<PathBuf> {
    let Some(text) = read_bounded_utf8_file(path, MAX_PLUGIN_METADATA_BYTES) else {
        return Vec::new();
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let root = marketplace_root(path);
    let Some(plugins) = v.get("plugins").and_then(|p| p.as_array()) else {
        return Vec::new();
    };
    plugins
        .iter()
        .filter_map(|entry| {
            let rel = entry.pointer("/source/path").and_then(|p| p.as_str())?;
            let plugin_dir = expand_marketplace_path(&root, rel);
            plugin_skill_dir(&plugin_dir)
        })
        .collect()
}

pub(crate) fn marketplace_root(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if parent.file_name().and_then(|s| s.to_str()) == Some("plugins")
        && parent
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            == Some(".agents")
    {
        return parent
            .parent()
            .and_then(|p| p.parent())
            .unwrap_or(parent)
            .to_path_buf();
    }
    parent.to_path_buf()
}

pub(crate) fn expand_marketplace_path(root: &Path, raw: &str) -> PathBuf {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
    {
        return home.join(rest);
    }
    let path = PathBuf::from(raw);
    if path.is_absolute() {
        path
    } else {
        root.join(path)
    }
}

pub(crate) fn plugin_skill_dir(plugin_dir: &Path) -> Option<PathBuf> {
    let manifest = plugin_dir.join(".codex-plugin/plugin.json");
    let text = read_bounded_utf8_file(&manifest, MAX_PLUGIN_METADATA_BYTES)?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let skills = v
        .get("skills")
        .and_then(|s| s.as_str())
        .unwrap_or("./skills/");
    Some(expand_marketplace_path(plugin_dir, skills))
}

fn read_bounded_utf8_file(path: &Path, max_bytes: usize) -> Option<String> {
    let parent = path.parent()?;
    let name = Path::new(path.file_name()?);
    let bytes = confined_read_limited(parent, name, max_bytes).ok()??;
    String::from_utf8(bytes).ok()
}

pub(crate) fn merge_skills(bundled: Vec<Skill>, user: Vec<Skill>) -> Vec<Skill> {
    let mut by_name: std::collections::BTreeMap<String, Skill> = std::collections::BTreeMap::new();
    for s in bundled {
        by_name.insert(s.name.clone(), s);
    }
    for s in user {
        by_name.insert(s.name.clone(), s);
    }
    by_name.into_values().collect()
}

pub(crate) fn load_skills_from(dir: &Path) -> Vec<Skill> {
    scan_skills_from(dir).skills
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SkillSourceSignature {
    entry_count: usize,
    entries: Vec<SkillEntrySignature>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SkillEntrySignature {
    name: std::ffi::OsString,
    is_dir: bool,
    file: Option<SkillFileSignature>,
    resolved_target: Option<(PathBuf, SkillFileSignature)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SkillFileSignature {
    len: u64,
    modified_nanos: Option<u128>,
    readonly: bool,
    is_file: bool,
    is_symlink: bool,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    change_secs: i64,
    #[cfg(unix)]
    change_nanos: i64,
}

impl SkillFileSignature {
    fn from_metadata(metadata: std::fs::Metadata) -> Self {
        let modified_nanos = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos());
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: metadata.len(),
            modified_nanos,
            readonly: metadata.permissions().readonly(),
            is_file: metadata.file_type().is_file(),
            is_symlink: metadata.file_type().is_symlink(),
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
            #[cfg(unix)]
            change_secs: metadata.ctime(),
            #[cfg(unix)]
            change_nanos: metadata.ctime_nsec(),
        }
    }
}

#[derive(Clone)]
struct CachedSkillScan {
    signature: SkillSourceSignature,
    scan: SkillScan,
    #[cfg(test)]
    hits: usize,
}

const MAX_SKILL_SCAN_CACHE_SOURCES: usize = 64;

fn skill_scan_cache()
-> &'static std::sync::Mutex<std::collections::HashMap<PathBuf, CachedSkillScan>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<PathBuf, CachedSkillScan>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn resolve_user_symlink_skill_dir(dir: &Path, entry_name: &std::ffi::OsStr) -> Option<PathBuf> {
    if !dir.is_absolute() {
        return None;
    }
    let link_path = dir.join(entry_name);
    let meta = std::fs::symlink_metadata(&link_path).ok()?;
    if !meta.file_type().is_symlink() {
        return None;
    }
    let resolved = link_path.canonicalize().ok()?;
    resolved.is_dir().then_some(resolved)
}

fn skill_source_signature(
    dir: &Path,
    allow_top_level_dir_symlinks: bool,
) -> Option<SkillSourceSignature> {
    let canonical_dir = dir.canonicalize().ok()?;
    let mut entries = confined_read_dir(dir, Path::new("")).ok()?;
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    let entry_count = entries.len();
    let entries = entries
        .into_iter()
        .take(MAX_SKILLS_PER_DIR)
        .map(|entry| {
            let path = PathBuf::from(&entry.name);
            let symlinked_dir = (!entry.is_dir && allow_top_level_dir_symlinks)
                .then(|| resolve_user_symlink_skill_dir(dir, &entry.name))
                .flatten();
            if let Some(target_dir) = symlinked_dir {
                let link_meta = std::fs::symlink_metadata(dir.join(&path))
                    .ok()
                    .map(SkillFileSignature::from_metadata);
                let target_skill = target_dir.join("SKILL.md");
                let resolved_target = std::fs::symlink_metadata(&target_skill)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| (target_skill, SkillFileSignature::from_metadata(m)));
                return SkillEntrySignature {
                    name: entry.name,
                    is_dir: true,
                    file: link_meta,
                    resolved_target,
                };
            }
            let candidate = if entry.is_dir {
                Some(path.join("SKILL.md"))
            } else if path.extension().and_then(|extension| extension.to_str()) == Some("md")
                && !path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem.eq_ignore_ascii_case("readme"))
            {
                Some(path)
            } else {
                None
            };
            let file = candidate
                .as_ref()
                .and_then(|path| std::fs::symlink_metadata(dir.join(path)).ok())
                .map(SkillFileSignature::from_metadata);
            let resolved_target = file
                .as_ref()
                .filter(|metadata| metadata.is_symlink)
                .and_then(|_| {
                    let target = dir.join(candidate.as_ref()?).canonicalize().ok()?;
                    if !target.starts_with(&canonical_dir) {
                        return None;
                    }
                    let metadata = std::fs::symlink_metadata(&target).ok()?;
                    if !metadata.is_file() {
                        return None;
                    }
                    Some((target, SkillFileSignature::from_metadata(metadata)))
                });
            SkillEntrySignature {
                name: entry.name,
                is_dir: entry.is_dir,
                file,
                resolved_target,
            }
        })
        .collect();
    Some(SkillSourceSignature {
        entry_count,
        entries,
    })
}

fn cached_skill_scan_with_policy(dir: &Path, allow_top_level_dir_symlinks: bool) -> SkillScan {
    let cache_key = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let Some(before) = skill_source_signature(dir, allow_top_level_dir_symlinks) else {
        return scan_skills_from_with_policy(dir, allow_top_level_dir_symlinks);
    };
    if let Ok(mut cache) = skill_scan_cache().lock()
        && let Some(cached) = cache.get_mut(&cache_key)
        && cached.signature == before
    {
        #[cfg(test)]
        {
            cached.hits = cached.hits.saturating_add(1);
        }
        return cached.scan.clone();
    }

    let scan = scan_skills_from_with_policy(dir, allow_top_level_dir_symlinks);
    let Some(after) = skill_source_signature(dir, allow_top_level_dir_symlinks) else {
        return scan;
    };
    if before != after {
        return scan;
    }
    if let Ok(mut cache) = skill_scan_cache().lock() {
        if cache.len() >= MAX_SKILL_SCAN_CACHE_SOURCES && !cache.contains_key(&cache_key) {
            cache.clear();
        }
        cache.insert(
            cache_key,
            CachedSkillScan {
                signature: after,
                scan: scan.clone(),
                #[cfg(test)]
                hits: 0,
            },
        );
    }
    scan
}

#[cfg(test)]
pub(crate) fn skill_scan_cache_hits(dir: &Path) -> Option<usize> {
    let cache_key = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    skill_scan_cache()
        .lock()
        .ok()?
        .get(&cache_key)
        .map(|cached| cached.hits)
}

fn scan_skills_from(dir: &Path) -> SkillScan {
    scan_skills_from_with_policy(dir, false)
}

fn scan_skills_from_with_policy(dir: &Path, allow_top_level_dir_symlinks: bool) -> SkillScan {
    let mut scan = SkillScan::default();
    let mut entries = match confined_read_dir(dir, Path::new("")) {
        Ok(entries) => entries,
        Err(_) => return scan,
    };
    scan.available = true;
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    scan.capped_entries = entries.len().saturating_sub(MAX_SKILLS_PER_DIR);
    for entry in entries.into_iter().take(MAX_SKILLS_PER_DIR) {
        let path = PathBuf::from(&entry.name);
        let symlinked_dir = (!entry.is_dir && allow_top_level_dir_symlinks)
            .then(|| resolve_user_symlink_skill_dir(dir, &entry.name))
            .flatten();
        let (read_root, md_path, fallback_name, skill_base_dir) = if let Some(target_dir) =
            symlinked_dir
        {
            (
                target_dir.clone(),
                PathBuf::from("SKILL.md"),
                entry.name.to_string_lossy().to_string(),
                Some(target_dir),
            )
        } else if entry.is_dir {
            (
                dir.to_path_buf(),
                path.join("SKILL.md"),
                entry.name.to_string_lossy().to_string(),
                Some(dir.join(&path)),
            )
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if stem.eq_ignore_ascii_case("readme") {
                continue;
            }
            (dir.to_path_buf(), path.clone(), stem.to_string(), None)
        } else {
            continue;
        };
        let bytes = match confined_read_limited(&read_root, &md_path, MAX_SKILL_FILE_BYTES) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                scan.reject(&entry.name, "file exceeds 256 KiB");
                continue;
            }
            Err(_) => {
                scan.reject(&entry.name, "not a confined readable regular file");
                continue;
            }
        };
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => {
                scan.reject(&entry.name, "not valid UTF-8");
                continue;
            }
        };
        let mut skill = parse_skill(&text, &fallback_name);
        skill.base_dir = skill_base_dir;
        if safe_skill_name(&skill.name) {
            scan.skills.push(skill);
        } else {
            scan.reject(&entry.name, "unsafe or empty skill name");
        }
    }
    scan.skills.sort_by(|a, b| a.name.cmp(&b.name));
    scan
}

impl SkillScan {
    fn reject(&mut self, entry: &std::ffi::OsStr, reason: &'static str) {
        self.rejected_entries += 1;
        if self.issues.len() < MAX_SKILL_AUDIT_ISSUES {
            self.issues.push((safe_audit_entry_label(entry), reason));
        }
    }
}

pub(crate) fn safe_audit_entry_label(entry: &std::ffi::OsStr) -> String {
    let mut label = entry
        .to_string_lossy()
        .chars()
        .filter(|character| !character.is_control() && !unsafe_audit_format(*character))
        .take(80)
        .collect::<String>();
    if label.is_empty() {
        label.push_str("<unnamed>");
    }
    label
}

fn unsafe_audit_format(character: char) -> bool {
    matches!(
        character,
        '\u{061c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
    )
}

pub(crate) fn parse_skill(text: &str, fallback_name: &str) -> Skill {
    let mut name = fallback_name.to_string();
    let mut description = String::new();
    let mut body = text;
    let mut project_scoped = false;
    let mut project_key = None;
    let mut project_root = None;
    let mut machine_derived_project_skill = false;
    let mut manual_only = false;
    if let Some(rest) = text.strip_prefix("---")
        && let Some(end) = rest.find("\n---")
    {
        let front = &rest[..end];
        body = rest[end + 4..].trim_start_matches(['\r', '\n']);
        for line in front.lines() {
            if let Some(v) = line.strip_prefix("name:") {
                let v = v.trim().trim_matches('"').trim();
                if !v.is_empty() {
                    name = v.to_string();
                }
            } else if let Some(v) = line.strip_prefix("description:") {
                let v = v.trim().trim_matches('"').trim();
                if !v.is_empty() {
                    description = v.to_string();
                }
            } else if let Some(v) = line.strip_prefix("scope:") {
                project_scoped = v.trim().trim_matches('"') == "project";
            } else if let Some(v) = line.strip_prefix("repo_key:") {
                let v = v.trim().trim_matches('"').trim();
                if !v.is_empty() {
                    project_key = Some(v.to_string());
                }
            } else if let Some(v) = line.strip_prefix("repo_root:") {
                let v = v.trim().trim_matches('"').trim();
                if !v.is_empty() {
                    project_root = Some(PathBuf::from(v));
                }
            } else if let Some(v) = line.strip_prefix("fact:") {
                machine_derived_project_skill = v.trim().starts_with("hyp_habit_");
            }
            let line = line.trim();
            if let Some(v) = line
                .strip_prefix("opencode/autoinvoke:")
                .or_else(|| line.strip_prefix("metadata.opencode/autoinvoke:"))
            {
                manual_only = matches!(
                    v.trim().trim_matches('"').to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off"
                );
            }
        }
    }
    project_scoped |= machine_derived_project_skill;
    if description.is_empty() {
        description = body
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or("")
            .chars()
            .take(160)
            .collect();
    }
    let mut body = body.trim().to_string();
    if body.len() > MAX_SKILL_BODY_BYTES {
        truncate_to_char_boundary(&mut body, MAX_SKILL_BODY_BYTES);
        body.push_str(&format!(
            "\n\n{} bytes={MAX_SKILL_BODY_BYTES}",
            crate::agent::harness::book::u_skills::SKILL_TRUNCATED.cells()
        ));
    }
    description = description.chars().take(160).collect();
    Skill {
        name,
        description,
        body,
        project_scoped,
        project_key,
        project_root,
        manual_only,
        base_dir: None,
    }
}

pub fn skills_catalog(skills: &[Skill]) -> String {
    let visible = skills
        .iter()
        .filter(|skill| !skill.manual_only && safe_skill_name(&skill.name));
    if visible.clone().next().is_none() {
        return String::new();
    }
    let mut s = format!("\n\n{}\n", super::book::u_skills::CATALOG.cells());
    for sk in visible {
        s.push_str(&format!("- `{}`\n", sk.name));
    }
    s
}

pub fn skills_referral_card(skills: &[Skill]) -> String {
    let visible = skills
        .iter()
        .filter(|skill| !skill.manual_only && safe_skill_name(&skill.name));
    if visible.clone().next().is_none() {
        return String::new();
    }
    let count = visible.clone().count();
    format!("\n\n{}\n{count}\n", super::book::u_skills::REFERRAL.cells())
}

pub struct SkillTool {
    skills: Vec<Skill>,
    workspace: PathBuf,
}

impl SkillTool {
    #[cfg(test)]
    pub fn new(skills: Vec<Skill>) -> Self {
        Self::for_workspace(skills, current_dir_workspace())
    }

    pub fn for_workspace(skills: Vec<Skill>, workspace: PathBuf) -> Self {
        Self { skills, workspace }
    }
}

const MAX_SKILL_SUPPORT_PATHS: usize = 10;
const MAX_SKILL_SUPPORT_DIRS: usize = 16;
const MAX_SKILL_SUPPORT_ENTRIES_PER_DIR: usize = 256;

fn supporting_skill_paths(base: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut pending = std::collections::VecDeque::from([(PathBuf::new(), 0_usize)]);
    let mut visited_dirs = 0_usize;
    while let Some((relative_dir, depth)) = pending.pop_front() {
        if visited_dirs >= MAX_SKILL_SUPPORT_DIRS || paths.len() >= MAX_SKILL_SUPPORT_PATHS {
            break;
        }
        visited_dirs += 1;
        let Ok(mut entries) = confined_read_dir(base, &relative_dir) else {
            continue;
        };
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        for entry in entries.into_iter().take(MAX_SKILL_SUPPORT_ENTRIES_PER_DIR) {
            let Some(name) = entry.name.to_str() else {
                continue;
            };
            if name.chars().any(|character| character.is_control()) {
                continue;
            }
            if relative_dir.as_os_str().is_empty() && name == "SKILL.md" {
                continue;
            }
            let path = relative_dir.join(name);
            if entry.is_dir {
                if depth < 3 {
                    pending.push_back((path, depth + 1));
                }
            } else if confined_read_limited(base, &path, 0).is_ok() {
                paths.push(path);
                if paths.len() >= MAX_SKILL_SUPPORT_PATHS {
                    break;
                }
            }
        }
    }
    paths
}

fn loaded_skill_body(skill: &Skill) -> String {
    let Some(base) = skill.base_dir.as_deref() else {
        return skill.body.clone();
    };
    let paths = supporting_skill_paths(base);
    let mut output = skill.body.clone();
    output.push_str("\n\n");
    output.push_str(&crate::agent::harness::book::u_skills::SKILL_RESOURCES.cells());
    output.push_str("\nbase: ");
    output.push_str(&base.to_string_lossy());
    if paths.is_empty() {
        output.push_str("\nsupporting files: (none)");
    } else {
        output.push_str("\nsupporting files:");
        for path in paths {
            output.push_str("\n- ");
            output.push_str(&path.to_string_lossy());
        }
    }
    output
}

impl Tool for SkillTool {
    fn name(&self) -> &str {
        "skill"
    }
    fn def(&self) -> ToolDef {
        let names: Vec<&str> = self
            .skills
            .iter()
            .filter(|skill| !skill.manual_only)
            .map(|skill| skill.name.as_str())
            .collect();
        ToolDef {
            name: "skill".to_string(),
            description: format!(
                "Load a skill's full instructions by name. \
                 Available: {}. ⠹⠊",
                if names.is_empty() {
                    "(none)".to_string()
                } else {
                    names.join(", ")
                }
            ),
            params: serde_json::json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "⠹⠊⠃" }
                },
                "required": ["name"],
            }),
        }
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        let started = std::time::Instant::now();
        let name = args["name"].as_str().ok_or("missing 'name'")?;
        let found = self
            .skills
            .iter()
            .find(|s| s.name == name || s.name.eq_ignore_ascii_case(name));
        crate::knowledge::experience::record_skill_event(
            &crate::knowledge::experience::SkillExperience {
                name,
                ok: found.is_some(),
                dur_ms: started.elapsed().as_millis(),
            },
            &self.workspace,
        );
        if let Some(sk) = found {
            return Ok(loaded_skill_body(sk));
        }
        let names: Vec<&str> = self
            .skills
            .iter()
            .filter(|skill| !skill.manual_only)
            .map(|skill| skill.name.as_str())
            .collect();
        Err(format!(
            "unknown skill '{name}'. Available: {}",
            if names.is_empty() {
                "(none)".to_string()
            } else {
                names.join(", ")
            }
        ))
    }
}

#[cfg(all(test, unix))]
mod symlink_skill_tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn user_skill_root_loads_single_hop_symlinked_skill_dirs_but_workspace_root_rejects() {
        let base = std::env::temp_dir().join(format!(
            "angelx-skill-symlink-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let user_root = base.join("user-skills");
        let external_pkg = base.join("external-repo").join("linked-skill");
        let outside = base.join("outside-secret");
        std::fs::create_dir_all(&user_root).unwrap();
        std::fs::create_dir_all(external_pkg.join("references")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        std::fs::write(
            external_pkg.join("SKILL.md"),
            "---\nname: linked-skill\ndescription: A symlinked user skill\n---\n\nFollow linked instructions.\n",
        )
        .unwrap();
        std::fs::write(external_pkg.join("references/guide.md"), "guide\n").unwrap();
        std::fs::write(outside.join("secret.md"), "secret\n").unwrap();
        // Nested symlink inside the target pointing outside must stay excluded.
        symlink(outside.join("secret.md"), external_pkg.join("references/escape.md")).unwrap();
        // Top-level symlink inside user_root -> external_pkg.
        symlink(&external_pkg, user_root.join("linked-skill")).unwrap();

        // Untrusted / default policy does NOT follow top-level symlinks.
        let strict = scan_skills_from_with_policy(&user_root, false);
        assert!(strict.skills.is_empty());

        // Absolute user-owned skill root loads the top-level symlinked skill directory.
        let allowed = scan_skills_from_with_policy(&user_root, true);
        assert_eq!(allowed.skills.len(), 1);
        assert_eq!(allowed.skills[0].name, "linked-skill");
        let base_dir = allowed.skills[0]
            .base_dir
            .as_ref()
            .expect("base_dir populated");
        let supporting = supporting_skill_paths(base_dir);
        assert!(supporting.iter().any(|p| p == Path::new("references/guide.md")));
        assert!(!supporting.iter().any(|p| p == Path::new("references/escape.md")));

        let _ = std::fs::remove_dir_all(&base);
    }
}
