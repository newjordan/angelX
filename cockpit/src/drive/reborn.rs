//! Pick up an in-app update at a conversation boundary. There is no filesystem
//! watcher: compare the running cockpit's inputs across a completed turn, not
//! against HEAD or the age of the binary. Dirty checkouts and ordinary launches
//! therefore don't cause a restart, and a failed update isn't retried every tick.

use crate::agent::approval::Decision;
use crate::agent::harness::{env_flag, output_timed_fixed_captured};
use crate::app::{Overlay, flight::FlightOwner};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

#[derive(Clone)]
struct Source {
    root: PathBuf,
    output: PathBuf,
    profile: &'static str,
    build: bool,
}

impl Source {
    // bin/angelX launches a private hardlink in <profile>/run. Cargo never
    // updates that link. Also, cockpit/target itself is often a symlink.
    fn locate(root: &Path, exe: &Path) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        let target = root.join("target").canonicalize().ok()?;
        let exe = exe.canonicalize().ok()?;
        let relative = exe.strip_prefix(&target).ok()?;
        let profile = ["fast", "release", "debug", "devfast"]
            .into_iter()
            .find(|p| relative.starts_with(p))?;
        let file = relative.strip_prefix(profile).ok()?;
        if file != Path::new("angel")
            && !(file.parent()? == Path::new("run")
                && file.file_name()?.to_str()?.starts_with("angel-"))
        {
            return None;
        }
        Some(Self {
            root,
            output: target.join(profile).join("angel"),
            profile,
            build: true,
        })
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(&self.root)
            .args(["build", "--locked", "--bins", "--target-dir"])
            .arg(self.root.join("target"))
            // Never stamp a changed image with the old launcher's digest.
            .env_remove("ANGEL_BUILD_SOURCE_SHA256")
            .env("ANGEL_BUILD_PROFILE", self.profile);
        if self.profile != "debug" {
            cmd.args(["--profile", self.profile]);
        }
        if !cfg!(feature = "default") {
            cmd.arg("--no-default-features");
        }
        for (enabled, feature) in [
            (cfg!(feature = "glass"), "glass"),
            (cfg!(feature = "scryglass-video"), "scryglass-video"),
            (crate::app::control::realm::HAS_DELVE_HOST, "delve"),
        ] {
            if enabled {
                cmd.args(["--features", feature]);
            }
        }
        cmd
    }

    // Cargo's dep-info includes include_bytes!, the local path crates, etc.
    // Freeze this list for the process, excluding generated and live state.
    fn inputs(&self) -> Vec<PathBuf> {
        if !self.build {
            // ANGEL_NO_BUILD allows picking up a build the operator already
            // made during this turn, never starting one ourselves.
            return vec![self.output.clone()];
        }
        let mut paths = vec!["Cargo.toml", "Cargo.lock", "build.rs", "src/main.rs"]
            .into_iter()
            .map(|p| self.root.join(p))
            .collect::<Vec<_>>();
        let crates = self.root.parent().unwrap().join("crates");
        let target = self.root.join("target");
        let deps = fs::read_to_string(self.output.with_extension("d")).unwrap_or_default();
        if let Some((_, files)) = deps.split_once(": ") {
            for file in files.replace("\\ ", "\0").split_whitespace() {
                let path = PathBuf::from(file.replace('\0', " "));
                if path.starts_with(&target) || path.starts_with(self.output.parent().unwrap()) {
                    continue;
                }
                if path.starts_with(&self.root) || path.starts_with(&crates) {
                    paths.push(path);
                }
            }
        }
        paths
    }
}

#[derive(Clone)]
enum Target {
    Source(Source),
    // Only follow the installer-owned `current` link within this installation.
    Installed { releases: PathBuf },
}

impl Target {
    fn discover() -> Option<Self> {
        if std::env::var_os("ANGEL_LAUNCH_BINARY").is_some() {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        let root = crate::platform::runtime_paths::root().canonicalize().ok()?;
        if root.join("PREBUILT.json").is_file() {
            let releases = root.parent()?;
            if releases.file_name()? != "releases"
                || !exe.starts_with(root.join("cockpit/target/release"))
            {
                return None;
            }
            return Some(Self::Installed {
                releases: releases.to_owned(),
            });
        }
        let root = crate::agent::tools::self_model::source_root()?;
        let mut source = Source::locate(&root, &exe)?;
        source.build = !env_flag("ANGEL_NO_BUILD", false);
        Some(Self::Source(source))
    }

    fn image(&self) -> Option<PathBuf> {
        match self {
            Self::Source(source) => Some(source.output.clone()),
            Self::Installed { releases } => {
                let root = releases.parent()?.join("current").canonicalize().ok()?;
                let image = root.join("cockpit/target/release/angel");
                (root.parent()? == releases
                    && root.join("PREBUILT.json").is_file()
                    && image.canonicalize().ok()? == image)
                    .then_some(image)
            }
        }
    }

    fn prepare(&self, image: PathBuf) -> Result<PathBuf, String> {
        if let Self::Source(source) = self
            && source.build
        {
            super::self_loop::reborn_build(source.command(), image.clone())?;
        }
        // A successful cargo exit alone isn't sufficient (wrong output path,
        // stale run copy, missing shared library). Check before closing the UI.
        if image.canonicalize().as_ref().ok() != Some(&image) {
            return Err(format!("missing or redirected update: {}", image.display()));
        }
        let mut probe = Command::new(&image);
        probe.arg("--version");
        let result = output_timed_fixed_captured(probe, Duration::from_secs(10))?;
        if result.timed_out
            || result.cancelled
            || !result.output_complete()
            || !result.output.status.success()
            || !result.output.stdout.starts_with(b"angelX-cockpit ")
        {
            return Err(format!("{} failed its startup check", image.display()));
        }
        Ok(image)
    }
}

#[derive(Default)]
pub(crate) struct Reborn {
    target: Option<Target>,
    manual_only: bool,
    inputs: Vec<PathBuf>,
    before: Option<u64>,
    shell: Option<(String, u64)>,
    pending: Option<Pending>,
}

struct Pending {
    session: String,
    workspace: PathBuf,
    stamp: u64,
    phase: Phase,
}

enum Phase {
    Ask,
    Approval(mpsc::Receiver<Decision>),
    Start,
    Building,
}

impl Reborn {
    pub(crate) fn interactive() -> Self {
        if !env_flag("ANGEL_AUTO_RESTART", true)
            || std::env::var_os("ANGEL_SESSION_SERVE").is_some()
        {
            return Self {
                manual_only: true,
                ..Self::default()
            };
        }
        Self {
            target: Target::discover(),
            ..Self::default()
        }
    }

    fn stamp(&self) -> Option<u64> {
        let mut hash = DefaultHasher::new();
        let mut observe = |path: &Path| {
            fs::metadata(path)
                .ok()
                .map(|m| (m.ino(), m.len(), m.mtime(), m.mtime_nsec()))
                .hash(&mut hash);
        };
        match self.target.as_ref()? {
            Target::Source(_) => self.inputs.iter().for_each(|p| observe(p)),
            target => observe(&target.image()?),
        }
        Some(hash.finish())
    }
}

impl crate::App {
    fn reborn_baseline(&mut self) -> Option<u64> {
        if self.reborn.manual_only
            || self.loop_active()
            || self.handoff_rl.active
            || self.session.is_disabled()
        {
            return None;
        }
        if let Some(Target::Source(source)) = &self.reborn.target {
            let workspace = self.tools.current_workspace();
            if !workspace.starts_with(&source.root) && Some(workspace) != source.root.parent() {
                return None;
            }
            if self.reborn.inputs.is_empty() {
                self.reborn.inputs = source.inputs();
            }
        }
        self.reborn.stamp()
    }

    pub(crate) fn reborn_begin_turn(&mut self) {
        self.reborn.before = self.reborn_baseline();
    }

    pub(crate) fn reborn_after_turn(&mut self) {
        if let Some(before) = self.reborn.before.take() {
            self.reborn_if_changed(before);
        }
    }

    pub(crate) fn reborn_shell_opened(&mut self) {
        self.reborn.shell = self
            .reborn_baseline()
            .map(|stamp| (self.session.id.clone(), stamp));
    }

    pub(crate) fn reborn_shell_exited(&mut self) {
        if let Some((session, before)) = self.reborn.shell.take()
            && self.session.id == session
        {
            self.reborn_if_changed(before);
        }
    }

    fn reborn_if_changed(&mut self, before: u64) {
        if let Some(after) = self.reborn.stamp()
            && before != after
        {
            let ask = matches!(self.reborn.target, Some(Target::Source(_)))
                && !crate::platform::yolo::auto_integrate_self_edits();
            self.queue_reborn(after, ask);
        }
    }

    pub(super) fn reborn_after_merge(&mut self, root: &Path) {
        if let Some(Target::Source(source)) = &self.reborn.target
            && !self.reborn.manual_only
            && source.build
            && root.canonicalize().ok().as_ref() == Some(&source.root)
        {
            // The gate and merge approval already ran. Don't ask twice.
            self.reborn.inputs = source.inputs();
            if let Some(stamp) = self.reborn.stamp() {
                self.queue_reborn(stamp, false);
            }
        } else {
            self.system_msg(
                "reborn · automatic builds disabled or different source checkout; /self reborn picks up a fresh build",
            );
        }
    }

    fn queue_reborn(&mut self, stamp: u64, ask: bool) {
        if self.exit_request.is_some() || self.should_quit || self.session.is_disabled() {
            return;
        }
        self.reborn.pending = Some(Pending {
            session: self.session.id.clone(),
            workspace: self.tools.current_workspace().to_owned(),
            stamp,
            phase: if ask { Phase::Ask } else { Phase::Start },
        });
        self.system_msg("angelX changed · update queued for when idle; this session will resume. /exit closes instead.");
    }

    fn start_reborn(&mut self, target: Target) -> Result<String, String> {
        let image = target.image().ok_or("reborn · no valid installed update")?;
        let label = match &target {
            Target::Source(source) if source.build => format!("rebuilding ({})", source.profile),
            Target::Source(_) => "checking new build".into(),
            Target::Installed { .. } => "checking installed update".into(),
        };
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("angel-reborn".into())
            .spawn(move || {
                let _ = tx.send(target.prepare(image));
            })
            .map_err(|e| format!("reborn · could not start build: {e}"))?;
        self.reborn_rx = Some(rx);
        Ok(format!(
            "reborn · {label} — will resume this session on success"
        ))
    }

    pub(super) fn self_reborn(&mut self) -> String {
        if self.flight_owner().is_agent_busy() {
            return "busy — finish or interrupt the turn before a reborn".into();
        }
        if self.reborn_rx.is_some() || self.reborn.pending.is_some() {
            return "already rebuilding — the cockpit restarts when idle".into();
        }
        if self.loop_active() {
            return "a loop is live — /loop pause (or /loop stop) before a reborn".into();
        }
        let Some(target) = Target::discover() else {
            return "reborn · no matching source build or installation (check launch pins and ANGEL_NO_BUILD)".into();
        };
        if self.session.is_disabled() {
            return "reborn · this session cannot be saved".into();
        }
        // An explicit request skips the automatic approval prompt, not the
        // idle and freshness checks. It also works with automatic mode off.
        if let Target::Source(source) = &target {
            self.reborn.inputs = source.inputs();
        }
        self.reborn.target = Some(target);
        let Some(stamp) = self.reborn.stamp() else {
            return "reborn · could not locate the new image".into();
        };
        self.queue_reborn(stamp, false);
        "reborn · restart requested".into()
    }

    /// Hold automatic updates outside exit intent until all accepted work has
    /// actually run. In particular, don't fold a queued follow-up into history
    /// as an unanswered message, or discard a half-typed draft or attachment.
    fn reborn_idle(&self) -> bool {
        self.flight_owner() == FlightOwner::Idle
            && !self.loop_active()
            && !self.handoff_rl.active
            && self.steer_queue.is_empty()
            && !self.launch_is_pending()
            && self.top_overlay() == Overlay::None
            && !self.setup.wants_tick()
            && self.input.is_empty()
            && self.tutor_draft.is_none()
            && self.launch_typed_ahead.is_none()
            && !self.clipboard_paste.loading()
            && !self.clipboard_paste.has_staged()
            && self.shell.is_none()
            && !crate::agent::tools::proc::background_work_pending()
    }

    /// Manual and automatic builds share a single worker and checkpoint path.
    pub(crate) fn drain_reborn(&mut self) {
        if let Some(pending) = &self.reborn.pending {
            if self.exit_request.is_some()
                || self.should_quit
                || pending.session != self.session.id
                || pending.workspace != self.tools.current_workspace()
            {
                self.reborn.pending = None;
                self.reborn_rx = None;
                return;
            }
            if !self.reborn_idle() {
                return;
            }
        }
        if let Some(rx) = &self.reborn_rx {
            let result = match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("build worker died".into()),
                Ok(result) => result,
            };
            self.reborn_rx = None;
            // An edit during compilation replaces the pending request. Discard
            // the superseded result, then prepare only the latest revision.
            if self
                .reborn
                .pending
                .as_ref()
                .is_none_or(|p| matches!(p.phase, Phase::Building))
            {
                if let Some(p) = self.reborn.pending.take()
                    && self.reborn.stamp() != Some(p.stamp)
                {
                    self.system_msg("reborn · inputs changed during build; staying in this self");
                    return;
                }
                self.finish_reborn(result);
                return;
            }
        }
        let Some(mut pending) = self.reborn.pending.take() else {
            return;
        };
        if let Phase::Approval(rx) = &pending.phase {
            match rx.try_recv() {
                Ok(Decision::Approve | Decision::ApproveAll) => pending.phase = Phase::Start,
                _ => {
                    self.system_msg("reborn · update declined; staying in this self");
                    return;
                }
            }
        }
        if self.reborn.stamp() != Some(pending.stamp) {
            self.system_msg("reborn · inputs changed before build; /self reborn to retry");
            return;
        }
        if matches!(pending.phase, Phase::Ask) {
            let (tx, rx) = mpsc::channel();
            self.pending_approval = Some(crate::PendingApproval {
                prompt: "angelX changed — apply the update and restart in this session? This runs local checkout code.".into(),
                scope_label: None,
                reply: tx,
            });
            pending.phase = Phase::Approval(rx);
        } else if let Some(target) = self.reborn.target.clone() {
            match self.start_reborn(target) {
                Ok(note) => self.system_msg(note),
                Err(e) => {
                    self.system_msg(e);
                    return;
                }
            }
            pending.phase = Phase::Building;
        }
        self.reborn.pending = Some(pending);
    }
}

pub(crate) struct Restart {
    pub(crate) exe: PathBuf,
    pub(crate) workspace: PathBuf,
    pub(crate) session: String,
    pub(crate) selectors: Vec<String>,
}

impl Restart {
    pub(crate) fn command(&self) -> Command {
        // Keep the launcher's per-process path alive across repeated updates.
        // Otherwise the *next* Cargo build can unlink the running image.
        let mut cmd = Command::new(refresh_run_link(&self.exe).unwrap_or_else(|| self.exe.clone()));
        cmd.current_dir(&self.workspace)
            .env("ANGEL_WORKSPACE", &self.workspace)
            .arg("--workspace")
            .arg(&self.workspace)
            .arg("--resume")
            .arg(&self.session)
            .args(&self.selectors);
        if let Some(root) = self.exe.ancestors().nth(4)
            && root.join("PREBUILT.json").is_file()
        {
            cmd.env("ANGEL_RESOURCE_DIR", root).env(
                "ANGEL_SANDBOX_HELPER",
                self.exe.with_file_name("angel-sandbox"),
            );
        }
        cmd
    }
}

fn refresh_run_link(image: &Path) -> Option<PathBuf> {
    let run = std::env::current_exe().ok()?;
    if run.parent()? != image.parent()?.join("run")
        || !run.file_name()?.to_str()?.starts_with("angel-")
    {
        return None;
    }
    let tmp = run.with_extension("next");
    fs::hard_link(image, &tmp).ok()?;
    let result = fs::rename(&tmp, &run);
    // rename is a no-op for two hard links to the same inode.
    let _ = fs::remove_file(tmp);
    result.ok().map(|_| run)
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/reborn__tests.rs"]
mod tests;
