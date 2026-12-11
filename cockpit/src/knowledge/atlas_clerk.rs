//! One process-local, persisted, idempotent Living Atlas clerk worker.

use crate::agent::backplane::{BackplaneRegistry, LeaseMode, ModelRevision, RouteId, WorkloadRole};
use crate::agent::club::Club;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

const MAX_HARVEST_ATTEMPTS: u32 = 3;
const FAILURE_BACKOFF_BASE_SECS: u64 = 30;
const FAILURE_BACKOFF_MAX_SECS: u64 = 300;

fn clerk_enabled() -> bool {
    match std::env::var("ANGEL_ATLAS_CLERK") {
        Ok(value) => !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

fn failure_backoff(attempts: u32) -> Duration {
    let shift = attempts.saturating_sub(1).min(4);
    Duration::from_secs(
        FAILURE_BACKOFF_BASE_SECS
            .saturating_mul(1u64 << shift)
            .min(FAILURE_BACKOFF_MAX_SECS),
    )
}

#[derive(Clone)]
pub(crate) struct ClerkRoute {
    pub(crate) route_id: RouteId,
    pub(crate) model_revision: ModelRevision,
    pub(crate) resource_group: String,
    pub(crate) club: Arc<dyn Club>,
}

pub(crate) use crate::telemetry::ClerkHealth;

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ClerkStatus {
    pub(crate) health: ClerkHealth,
    pub(crate) queue_depth: usize,
    pub(crate) oldest_age_secs: Option<u64>,
    pub(crate) selected_model_revision: Option<ModelRevision>,
    pub(crate) last_result: Option<String>,
}

#[derive(Default)]
struct WorkerState {
    in_flight: bool,
    status: ClerkStatus,
    failed_harvest_id: Option<String>,
    consecutive_failures: u32,
    retry_after: Option<Instant>,
    abandoned_harvests: HashSet<String>,
}

pub(crate) struct AtlasClerkWorker {
    atlas: Arc<crate::knowledge::atlas::AtlasService>,
    state: Mutex<WorkerState>,
}

impl AtlasClerkWorker {
    pub(crate) fn shared(atlas: Arc<crate::knowledge::atlas::AtlasService>) -> Arc<Self> {
        static WORKERS: OnceLock<Mutex<HashMap<String, Weak<AtlasClerkWorker>>>> = OnceLock::new();
        let workers = WORKERS.get_or_init(|| Mutex::new(HashMap::new()));
        match workers.lock() {
            Ok(mut workers) => {
                if let Some(worker) = workers.get(atlas.project_key()).and_then(Weak::upgrade) {
                    return worker;
                }
                let worker = Arc::new(Self {
                    atlas: Arc::clone(&atlas),
                    state: Mutex::new(WorkerState::default()),
                });
                workers.insert(atlas.project_key().to_string(), Arc::downgrade(&worker));
                worker
            }
            _ => Arc::new(Self {
                atlas,
                state: Mutex::new(WorkerState::default()),
            }),
        }
    }

    pub(crate) fn status(&self) -> ClerkStatus {
        let (queue_depth, oldest_ms) = self.atlas.harvest_queue_status();
        let mut status = self
            .state
            .lock()
            .map(|state| state.status.clone())
            .unwrap_or_default();
        status.queue_depth = queue_depth;
        status.oldest_age_secs = oldest_ms.map(|created| now_ms().saturating_sub(created) / 1_000);
        status
    }

    pub(crate) fn tick(
        self: &Arc<Self>,
        foreground_idle: bool,
        route: impl FnOnce() -> Option<ClerkRoute>,
        registry: Arc<BackplaneRegistry>,
    ) {
        let (queue_depth, oldest_ms) = self.atlas.harvest_queue_status();
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.status.queue_depth = queue_depth;
        state.status.oldest_age_secs =
            oldest_ms.map(|created| now_ms().saturating_sub(created) / 1_000);
        if !foreground_idle || queue_depth == 0 || state.in_flight || !clerk_enabled() {
            return;
        }
        if state
            .retry_after
            .is_some_and(|until| Instant::now() < until)
        {
            return;
        }
        let Some(harvest) = self.atlas.next_harvest() else {
            return;
        };
        if state.abandoned_harvests.contains(&harvest.id) {
            return;
        }
        let Some(route) = route() else {
            state.status.health = ClerkHealth::WaitingForRoute;
            state.status.selected_model_revision = None;
            state.status.last_result = Some("queued: no available 30B-class teacher".to_string());
            return;
        };
        let lease = match registry.acquire_scoped(
            &route.resource_group,
            LeaseMode::Serve,
            WorkloadRole::Teacher,
            Some(route.route_id.clone()),
            false,
        ) {
            Ok(lease) => lease,
            Err(error) => {
                state.status.health = ClerkHealth::ResourceConflict;
                state.status.last_result = Some(error);
                return;
            }
        };
        let harvest_id = harvest.id.clone();
        state.in_flight = true;
        state.status.health = ClerkHealth::Running;
        state.status.selected_model_revision = Some(route.model_revision.clone());
        drop(state);

        let worker = Arc::clone(self);
        let inherited_catalog = crate::agent::harness::book::catalog::current();
        let spawn_result = std::thread::Builder::new()
            .name("atlas-clerk".to_string())
            .spawn(move || {
                let result = crate::ui::term::catch_background_unwind(|| {
                    let catalog = match inherited_catalog {
                        Some(catalog) => catalog,
                        None => Arc::new(
                            crate::agent::harness::book::catalog::Catalog::fresh()
                                .map_err(|error| format!("Atlas clerk book catalog: {error}"))?,
                        ),
                    };
                    let _catalog = crate::agent::harness::book::catalog::enter(catalog);
                    run_one(&worker.atlas, &route, &lease, &harvest)
                })
                .unwrap_or_else(|_| Err("atlas clerk worker panicked".to_string()));
                if let Ok(mut state) = worker.state.lock() {
                    state.in_flight = false;
                    match result {
                        Ok(result) => {
                            state.status.health = ClerkHealth::Idle;
                            state.status.last_result = Some(result);
                            state.failed_harvest_id = None;
                            state.consecutive_failures = 0;
                            state.retry_after = None;
                        }
                        Err(error) => {
                            let yielded = error.contains("yielded to foreground work");
                            state.status.health = ClerkHealth::Degraded;
                            state.status.last_result = Some(error);
                            if !yielded {
                                if state.failed_harvest_id.as_deref() == Some(harvest_id.as_str()) {
                                    state.consecutive_failures =
                                        state.consecutive_failures.saturating_add(1);
                                } else {
                                    state.failed_harvest_id = Some(harvest_id.clone());
                                    state.consecutive_failures = 1;
                                }
                                state.retry_after =
                                    Some(Instant::now() + failure_backoff(state.consecutive_failures));
                                if state.consecutive_failures >= MAX_HARVEST_ATTEMPTS {
                                    state.abandoned_harvests.insert(harvest_id);
                                }
                            }
                        }
                    }
                    let (depth, oldest) = worker.atlas.harvest_queue_status();
                    state.status.queue_depth = depth;
                    state.status.oldest_age_secs =
                        oldest.map(|created| now_ms().saturating_sub(created) / 1_000);
                }
            });
        if let Err(error) = spawn_result
            && let Ok(mut state) = self.state.lock()
        {
            state.in_flight = false;
            state.status.health = ClerkHealth::Degraded;
            state.status.last_result = Some(format!("could not start Atlas clerk: {error}"));
        }
    }
}

pub(crate) const CLERK_SHAPE: &str = "{\"schema\":\"angel-atlas-clerk/v1\",\"action\":\"propose|merge|abstain\",\"candidates\":[{\"kind\":\"fact|decision|procedure|note|preference|open_thread|entity|artifact\",\"content\":\"...\",\"confidence\":0.0,\"sources\":[{\"id\":\"...\",\"kind\":\"...\",\"digest\":\"...\",\"excerpt\":null,\"independent\":true,\"influenced_by\":null}],\"merge_into\":null}]}";

fn run_one(
    atlas: &crate::knowledge::atlas::AtlasService,
    route: &ClerkRoute,
    lease: &crate::agent::backplane::ResourceLease,
    harvest: &crate::knowledge::atlas::HarvestPack,
) -> Result<String, String> {
    let harvest_json = serde_json::to_string(harvest)
        .map_err(|error| format!("could not encode Atlas harvest: {error}"))?;
    use crate::agent::harness::book::{d3_roles::pages, d456_knowledge::ATLAS_CLERK};
    let prompt = format!(
        "{}\n{} {CLERK_SHAPE}\n\nHARVEST:\n{harvest_json}",
        ATLAS_CLERK.cells(),
        pages(ATLAS_CLERK, [3]),
    );
    let raw = crate::agent::harness::book::connect::chat(
        &*route.club,
        atlas.workspace(),
        &[crate::agent::club::ChatMsg::user(prompt)],
        None,
        lease.cancelled(),
    )
    .map_err(|error| format!("Atlas teacher route failed: {error}"))?;
    if lease.cancelled().load(std::sync::atomic::Ordering::Relaxed) {
        return Err("Atlas teacher yielded to foreground work; harvest remains queued".to_string());
    }
    let output = atlas.parse_clerk_output(raw.trim())?;
    let proposals = atlas.apply_clerk_output(&harvest.id, output)?;
    Ok(format!(
        "{} processed · {proposals} proposal(s) awaiting review",
        harvest.id
    ))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/atlas_clerk__tests.rs"]
mod tests;
