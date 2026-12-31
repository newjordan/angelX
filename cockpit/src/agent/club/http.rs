//! HttpClub: a real OpenAI-compatible club (chat + tool calls) over HTTP.

use super::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;

mod anthropic_messages;
mod deepseek_messages;
mod local_deepseek;

/// Supplies a Bearer token per request (OAuth seats with silent refresh).
pub(crate) type HttpTokenProvider =
    std::sync::Arc<dyn Fn() -> Result<String, String> + Send + Sync>;

enum PendingStreamDelta {
    Content(String),
    Reasoning(String),
}

const TOOL_REASONING_RECEIPT_MAX_BYTES: usize = 16 * 1024 * 1024;

/// Build one cache-routing identity per live club instance. Reusing only the
/// human label (`angel-deepseek`, for example) makes concurrent cockpit
/// processes with different conversations compete for the same provider cache
/// lane. Keep the key stable for this instance, but distinct across processes
/// and separately constructed sessions. The compact shape stays below the
/// 64-character limit used by strict OpenAI-compatible gateways.
fn synth_prompt_cache_key(name: &str) -> String {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    let label: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        .take(20)
        .collect();
    let label = if label.is_empty() { "club" } else { &label };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed) as u32;
    format!(
        "angel-{label}-{:08x}-{nanos:016x}-{sequence:08x}",
        std::process::id()
    )
}

fn emit_pending_stream_deltas(
    pending: &mut Vec<PendingStreamDelta>,
    on_delta: &mut dyn FnMut(StreamDelta),
) {
    for delta in pending.drain(..) {
        match delta {
            PendingStreamDelta::Content(text) => on_delta(StreamDelta::Content(&text)),
            PendingStreamDelta::Reasoning(text) => on_delta(StreamDelta::Reasoning(&text)),
        }
    }
}

/// The most a finished stream's leftover body is read for its connection's
/// sake (normally the few bytes of the chunked terminator).
const STREAM_TAIL_DRAIN_BYTES: u64 = 64 * 1024;

/// After a stream's terminal event, read the rest of its body on a detached
/// thread so the connection returns to the pool for the next call: the pool
/// takes a socket back only once its body has been read to the end. The turn
/// never waits on this; a body longer than [`STREAM_TAIL_DRAIN_BYTES`] is
/// dropped, which closes its socket as before.
pub(crate) fn release_stream_tail<R: std::io::Read + Send + 'static>(reader: R) {
    let _ = std::thread::Builder::new()
        .name("angel-stream-tail".into())
        .spawn(move || {
            let _ = std::io::copy(&mut reader.take(STREAM_TAIL_DRAIN_BYTES), &mut std::io::sink());
        });
}

/// A chunked keep-alive body is one the pool can take back once it is read
/// to its end.
pub(crate) fn stream_body_poolable(resp: &ureq::Response) -> bool {
    resp.header("transfer-encoding").is_some()
        && !resp
            .header("connection")
            .is_some_and(|value| value.eq_ignore_ascii_case("close"))
}

pub(crate) const INCOMPLETE_STREAM_ERR: &str = "provider stream ended before a terminal event";

fn retain_interrupted_stream(
    content: String,
    pending: &mut Vec<PendingStreamDelta>,
    on_delta: &mut dyn FnMut(StreamDelta),
) -> String {
    emit_pending_stream_deltas(pending, on_delta);
    on_delta(StreamDelta::Content(STREAM_INTERRUPTED_SUFFIX));
    format!(
        "{INCOMPLETE_STREAM_ERR}: {}",
        mark_stream_interrupted(&content)
    )
}

/// Process-wide stream hop knobs. `stream_body_with_rules` consults these on
/// every hop, so the env vars are read once. Tests resync under `env_lock`
/// the same way markdown syntax / stall pulse do. Nothing here is a clock: a
/// live model stream runs until it ends or the operator cancels it.
const DEFAULT_STREAM_MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_STREAM_RULE_RETRIES: usize = 2;
/// Coalescing interval for keep-alive liveness heartbeats (not a deadline).
const STREAM_HEARTBEAT_MIN_INTERVAL_SECS: u64 = 15;

static STREAM_MAX_LINE_BYTES: AtomicUsize = AtomicUsize::new(DEFAULT_STREAM_MAX_LINE_BYTES);
static STREAM_RULE_RETRIES: AtomicUsize = AtomicUsize::new(DEFAULT_STREAM_RULE_RETRIES);
static STREAM_KNOBS_SEEDED: AtomicBool = AtomicBool::new(false);

fn stream_knobs_from_env() -> (usize, usize) {
    (
        env_usize("ANGEL_STREAM_MAX_LINE_BYTES", DEFAULT_STREAM_MAX_LINE_BYTES),
        env_usize("ANGEL_STREAM_RULE_RETRIES", DEFAULT_STREAM_RULE_RETRIES),
    )
}

fn seed_stream_knobs_from_env() {
    if STREAM_KNOBS_SEEDED
        .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        let (max_line, retries) = stream_knobs_from_env();
        STREAM_MAX_LINE_BYTES.store(max_line, Ordering::Relaxed);
        STREAM_RULE_RETRIES.store(retries, Ordering::Relaxed);
    }
}

fn stream_hop_knobs() -> (usize, usize) {
    seed_stream_knobs_from_env();
    (
        STREAM_MAX_LINE_BYTES.load(Ordering::Relaxed),
        STREAM_RULE_RETRIES.load(Ordering::Relaxed),
    )
}

/// Re-read the stream hop knobs into the cache. Tests that hold
/// `crate::tests::env_lock()` and mutate the vars must call this so the cache
/// observes the override; call again after the env guard drops to restore.
#[cfg(test)]
pub(crate) fn resync_stream_knobs_from_env() {
    STREAM_KNOBS_SEEDED.store(false, Ordering::Relaxed);
    seed_stream_knobs_from_env();
}

/// A keep-alive tells the foreground that a quiet stream is still live (a model
/// thinking behind it). Keep-alive-heavy servers
/// may produce many ignored SSE lines per second, so coalesce them here rather
/// than allowing an unbounded zero-byte event backlog.
fn emit_stream_heartbeat(
    last_heartbeat: &mut Option<Instant>,
    on_delta: &mut dyn FnMut(StreamDelta),
) {
    let due = last_heartbeat.is_none_or(|last| {
        last.elapsed() >= Duration::from_secs(STREAM_HEARTBEAT_MIN_INTERVAL_SECS)
    });
    if due {
        *last_heartbeat = Some(Instant::now());
        on_delta(StreamDelta::Heartbeat);
    }
}

/// Process-wide rate-limit wait knobs. `send_with_retry` consults these on
/// every stream send, so the env vars are read once. Tests resync under
/// `env_lock` the same way stream hop knobs / markdown syntax do.
const DEFAULT_RATELIMIT_MAX_WAIT_SECS: u64 = 30;

static RATELIMIT_PROACTIVE: AtomicBool = AtomicBool::new(true);
static RATELIMIT_MAX_WAIT_SECS: AtomicU64 = AtomicU64::new(DEFAULT_RATELIMIT_MAX_WAIT_SECS);
static RATELIMIT_KNOBS_SEEDED: AtomicBool = AtomicBool::new(false);

fn ratelimit_proactive_from_env() -> bool {
    !std::env::var("ANGEL_RATELIMIT_PROACTIVE")
        .map(|v| v == "0")
        .unwrap_or(false)
}

fn ratelimit_knobs_from_env() -> (bool, Duration) {
    (
        ratelimit_proactive_from_env(),
        env_secs("ANGEL_RATELIMIT_MAX_WAIT", DEFAULT_RATELIMIT_MAX_WAIT_SECS),
    )
}

fn seed_ratelimit_knobs_from_env() {
    if RATELIMIT_KNOBS_SEEDED
        .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        let (proactive, max_wait) = ratelimit_knobs_from_env();
        RATELIMIT_PROACTIVE.store(proactive, Ordering::Relaxed);
        RATELIMIT_MAX_WAIT_SECS.store(max_wait.as_secs(), Ordering::Relaxed);
    }
}

fn ratelimit_send_knobs() -> (bool, Duration) {
    seed_ratelimit_knobs_from_env();
    (
        RATELIMIT_PROACTIVE.load(Ordering::Relaxed),
        Duration::from_secs(RATELIMIT_MAX_WAIT_SECS.load(Ordering::Relaxed)),
    )
}

/// Re-read the two rate-limit send knobs into the cache. Tests that hold
/// `crate::tests::env_lock()` and mutate the vars must call this so the cache
/// observes the override; call again after the env guard drops to restore.
#[cfg(test)]
pub(crate) fn resync_ratelimit_knobs_from_env() {
    RATELIMIT_KNOBS_SEEDED.store(false, Ordering::Relaxed);
    seed_ratelimit_knobs_from_env();
}

/// The provider contract a seat was *configured* for.
///
/// Carried on the club so provider-specific behavior — private-reasoning replay
/// and declared input modalities — survives an operator-set base URL (a local
/// forwarder or gateway that relays the real provider) without guessing from
/// the host or the model name. `HttpClub::new` (generic/ad-hoc construction:
/// phone targets, test doubles, one-off routes) carries `None`, so every such
/// club keeps provider-private state withheld.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProviderContract {
    /// A seat wired through the configured DeepSeek namespace
    /// (`ANGEL_DEEPSEEK_*`, including an `ANGEL_DEEPSEEK_URL` forwarder).
    DeepSeek,
    /// The first-party Anthropic Messages seat (`ANGEL_ANTHROPIC_*`, including
    /// an `ANGEL_ANTHROPIC_URL` forwarder): it replays its signed thinking.
    Anthropic,
    /// The Z.ai / BigModel GLM seat (`ANGEL_GLM_*`, including an
    /// `ANGEL_GLM_URL` forwarder).
    Glm,
}

pub struct HttpClub {
    name: String,
    base_url: String,
    /// Configured model id, or the id learned from the live `/models` response.
    /// `None` means dynamic: resolve it before the first request instead of
    /// hardcoding a checkpoint in source.
    model: Mutex<Option<String>>,
    /// Serializes cold `/models` fetches so `model` itself is never held
    /// across the network (see `model_id`).
    model_probe: Mutex<()>,
    /// Named modes share their endpoint's catalog. The existing swarm slot
    /// also publishes probes, but keeps its own ordinary pin/follow behavior.
    local_mode: Option<(Option<usize>, Arc<LocalCatalog>)>,
    cli_model: bool,
    api_key: Option<String>,
    /// First-class OAuth (or other rotating) credential. Wins over `api_key`
    /// when set so seats like Grok OAuth never bake a stale JWT into the club.
    token_provider: Option<HttpTokenProvider>,
    /// Derived once from the immutable name/base URL: the env namespace and the
    /// per-club knob names built from it. `reasoning_effort()` and
    /// `route_metadata()` run on the draw path every frame (header + agent
    /// rails); rebuilding these `format!` strings per call was allocator churn.
    env_prefix: String,
    effort_env_name: String,
    dialect_env_name: String,
    local_reasoning_profile: local_deepseek::ReasoningProfile,
    max_tokens_env_name: String,
    /// Lowercased base URL for hop-path dialect / openrouter checks (immutable).
    base_url_lc: String,
    /// Stable, instance-scoped default `prompt_cache_key` — built once.
    default_prompt_cache_key: String,
    /// Per-club pin env names precomputed so hops don't format! them.
    prompt_cache_pin_env: String,
    stream_usage_pin_env: String,
    /// Pooled connection with tuned timeouts — reused across hops so a slow LAN
    /// doesn't pay a fresh TCP + slow-start handshake on every single call.
    agent: ureq::Agent,
    policy: HttpPolicy,
    /// Last seen `(requests_remaining, window_reset_at)` from rate-limit headers.
    /// `run`-set on each response, read before the next to back off proactively.
    rate_limit: Mutex<Option<(u64, Instant)>>,
    /// Lazily-detected model metadata + when it was probed. `None` until the first
    /// `metadata()` call probes the backend; re-probed after a TTL so a server
    /// restarted with a new `--ctx-size` is picked up WITHOUT a cockpit restart. A
    /// transient probe failure during a server swap keeps the last good window.
    metadata: Mutex<Option<(Metadata, Instant)>>,
    /// Single-flight gate for metadata refreshes. An 80-way swarm shares one
    /// `HttpClub`; without this gate every cold caller can independently issue
    /// `/props` + `/models` probes before the first result reaches the cache.
    metadata_probe: Mutex<()>,
    /// The window probe started early by [`Club::prewarm`], not yet published.
    early_probe: Mutex<Option<std::thread::JoinHandle<Metadata>>>,

    /// In-memory, validated reasoning-effort override chosen from the agent
    /// panel's THINK deck. Wins over the per-club/global env fallback for
    /// HTTP-backed models; `None` keeps the env-only behavior byte-identical.
    effort_override: Mutex<Option<String>>,
    /// Test-injectable clock for the snapshot TTL. The real clock is the
    /// default; tests swap it so a >150ms scheduler stall can never expire a
    /// 'fresh' stamp mid-assert (the historical flake).
    now: Arc<dyn Fn() -> Instant + Send + Sync>,
    /// Revision+TTL snapshot of dialect/gate/override/env for the draw path
    /// (and body builds when the snapshot is armed). One lock replaces the
    /// ~5 mutex + env reads `reasoning_effort` used to pay every frame.
    /// Keyed on `route_state_revision` so THINK/capability mutations invalidate
    /// exactly, and on [`reasoning_env_generation`] so formation pin resyncs
    /// invalidate immediately. The TTL only rebuilds from the env cache.
    effort_snapshot: Mutex<Option<(u64, u64, Instant, EffortSnapshot)>>,
    /// OpenAI-compatible token usage from response `usage` fields.
    usage: UsageCell,
    accounting: super::AccountingCell,
    /// Explicit request breakpoints plus provider-reported cache read/write
    /// tokens. Kept cumulative so a turn can record an exact before/after delta.
    cache_usage: CacheUsageCell,
    /// Output-cap retry outcomes are tracked independently because truncated
    /// provider responses frequently omit token-usage fields.
    truncation: Mutex<TruncationUsage>,
    /// Sticky capability truth learned from the backend itself: the server's own
    /// words after it rejected the reasoning field we sent. Once set, the club
    /// stops sending reasoning controls and the THINK deck goes dark for it.
    /// Deliberately separate from `metadata` so a TTL re-probe can't launder the
    /// lesson away. Process-lifetime — a backend upgraded mid-session re-earns
    /// the field on the next cockpit start.
    reasoning_rejected: Mutex<Option<String>>,
    /// The backend's own words after it rejected an image part we sent.
    /// Once set, this club serializes no image parts for the rest of the
    /// process (audio is unaffected) — the same sticky lesson shape as
    /// [`Self::reasoning_rejected`], so a metadata TTL re-probe can't
    /// launder it away either.
    images_rejected: Mutex<Option<String>>,
    /// Learned sticky fallback for strict OpenAI Chat Completions endpoints
    /// that reject `image_url` parts inside `"role": "tool"` messages while
    /// accepting them in a companion `"role": "user"` message after the tool
    /// result batch.
    tool_images_in_user: AtomicBool,
    /// Highest output budget a truncation recovery actually succeeded at, in
    /// tokens (0 = nothing learned). Long tool-calling turns on GLM-5.x seats
    /// blew through a fixed 8k cap on every turn — each one paying a full
    /// doomed generation before the ladder rescued it. Remembering the level
    /// that worked starts the *next* turn there instead.
    learned_output_budget: AtomicU64,
    /// Ceiling a metering gateway's budget reservation imposed, in tokens
    /// (0 = none). The gateway holds back a worst case per request (input
    /// plus the whole output limit, no cache allowance), so near the end of
    /// a run's credit a large ask is refused before it is sent. The club
    /// steps its own output limit down — visibly, in its log — and the
    /// resend fits. Only ever shrinks within a run.
    reservation_output_cap: AtomicU64,
    /// Monotonic invalidation key for the Bag's immutable route snapshot.
    route_state_revision: AtomicU64,
    /// Cumulative effort-gate events (withheld requests, learned rejections).
    /// The turn loop deltas this around a chat and voices the reason — the gate
    /// that strips an operator's effort must never do it silently.
    effort_gate: Mutex<EffortGateUsage>,
    /// Tolerate `finish_reason=length`: when the provider cuts a reply at its
    /// output-token cap but we still have usable prose (no half-written tool
    /// call), keep the partial text as material instead of failing closed. Set
    /// only for SOTA/metered links (see [`Self::sota_tuned`]) so a long MoA
    /// proposer draft is degraded, not discarded. Off by default → the main
    /// tool-calling loop still fails closed on a cut-off reply.
    keep_truncated: bool,
    /// Output-token budget sent as `max_tokens` when the caller hasn't set an
    /// env override. `None` → nothing is sent (byte-identical default body for
    /// local fleet clubs). SOTA links carry a generous default so a long
    /// instruction doesn't trip a provider's (sometimes low) completion cap.
    /// Whether this club may run pxpipe on eligible image-capable models. Set
    /// only by `sota_tuned`, then gated again by label/model/env at send time.
    pxpipe_candidate: bool,
    /// Whether this club may prepend SOTA brevity instructions (enabled by
    /// `ANGEL_SOTA_CAVEMAN`). Set only by `sota_tuned`; a self-hosted link
    /// gets them by default unless `ANGEL_SOTA_CAVEMAN=0`.
    caveman_candidate: bool,
    /// Track the backend's live model id: when set, every `/models` probe that
    /// reports a *different* id than the cached one adopts it (and drops the
    /// cached metadata, which described the old checkpoint). Off (default), the
    /// first learned/configured id is kept for the life of the club — right for
    /// env-pinned models and cloud endpoints that list a whole catalog. Fleet
    /// boxes get this so swapping the checkpoint on a rig mid-session renames
    /// and re-scores the club without a cockpit restart.
    follow_backend: bool,
    /// Circuit breaker armed by a quota-exhausted 429 (weekly/monthly plan cap,
    /// spent balance): `(retry-at, provider message)`. While armed, every call
    /// fails immediately without touching the network — the window won't reset
    /// for hours, so re-sending just burns latency — and `is_available()` reports
    /// the link down so role pickers and the tab strip route around it. Expires
    /// on its own (see [`quota_cooldown_duration`]); the next call re-probes.
    quota_gate: Mutex<Option<(Instant, String)>>,
    /// Judge-issued provisioning for the *next* body build (see `provision.rs`).
    /// Staged by the chat entries right before `build_body_with_effort` consumes
    /// it, so a truncation retry rebuilds from deterministic heuristics instead
    /// of replaying a stale verdict.
    provision_directive: Mutex<Option<ProvisionDirective>>,
    /// Provider contract this seat was configured for (`None` = generic/ad-hoc).
    /// Explicit configuration, never inferred at request time from a URL or a
    /// model string, so a route that merely *looks* DeepSeek cannot inherit
    /// provider-private reasoning replay or the cloud model's capabilities.
    provider_contract: Option<ProviderContract>,
    /// Speak a Messages API instead of Chat Completions: DeepSeek's
    /// Anthropic-compatible one, as DeepSeek's own harness does
    /// (`ANGEL_DEEPSEEK_API=messages`), or the first-party Anthropic API.
    messages_flavor: Option<deepseek_messages::Flavor>,
    /// `anthropic-workspace-id` for a first-party Messages seat.
    anthropic_workspace: Option<String>,
    /// Gemini's tool-call `thought_signature`s, kept per call id and replayed
    /// on that call's assistant turn (`Some` only on a Gemini seat).
    gemini_signatures: Option<Mutex<GeminiSignatures>>,
    /// Gemini's OpenAI-compat SSE repeats each tool call's arguments as a
    /// cumulative snapshot. The carbon seat sets this; other seats concatenate
    /// argument deltas.
    cumulative_tool_args: bool,
}

/// Placeholder Google documents for a replayed function call whose real
/// signature this process never held (a resumed session, an evicted entry).
/// Without one Gemini 3+ answers 400 ("missing a thought_signature").
pub(crate) const GEMINI_SKIP_SIGNATURE: &str = "skip_thought_signature_validator";

/// Most recent call signatures kept per seat. An older call falls back to
/// [`GEMINI_SKIP_SIGNATURE`], which Gemini accepts.
const GEMINI_SIGNATURES_MAX: usize = 4096;

/// Bounded call-id → `extra_content` memory for Gemini's thought signatures.
#[derive(Default)]
pub(crate) struct GeminiSignatures {
    by_id: HashMap<String, serde_json::Value>,
    order: std::collections::VecDeque<String>,
}

impl GeminiSignatures {
    pub(crate) fn remember(&mut self, id: String, extra: serde_json::Value) {
        if self.by_id.insert(id.clone(), extra).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > GEMINI_SIGNATURES_MAX {
            if let Some(old) = self.order.pop_front() {
                self.by_id.remove(&old);
            }
        }
    }

    /// Give every assistant tool call on the wire its `extra_content`: the
    /// stored one for its id, else the documented skip placeholder.
    pub(crate) fn attach(&self, outbound: &mut [serde_json::Value]) {
        for message in outbound.iter_mut() {
            if message.get("role").and_then(|r| r.as_str()) != Some("assistant") {
                continue;
            }
            let Some(calls) = message.get_mut("tool_calls").and_then(|c| c.as_array_mut()) else {
                continue;
            };
            for call in calls {
                let stored = call
                    .get("id")
                    .and_then(|id| id.as_str())
                    .and_then(|id| self.by_id.get(id))
                    .cloned();
                call["extra_content"] = stored.unwrap_or_else(|| {
                    serde_json::json!({ "google": { "thought_signature": GEMINI_SKIP_SIGNATURE } })
                });
            }
        }
    }
}

/// Authority attached to this exact built request, never sent as provider JSON.
/// Operator limits are ceilings; inferred judge defaults may adapt within the
/// existing bounded truncation ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestOutputBudget {
    ProviderNative,
    OperatorLimit(u32),
    InferredDefault(u32),
}
impl RequestOutputBudget {
    fn retry_schedule(self, sent: Option<u64>) -> Vec<u64> {
        match self {
            Self::InferredDefault(default) => {
                debug_assert!(sent.is_some_and(|tokens| tokens >= u64::from(default)));
                truncation_retry_schedule_from_env(sent)
            }
            Self::ProviderNative | Self::OperatorLimit(_) => Vec::new(),
        }
    }
}

/// One provider attempt may repeat cumulative `usage` on several stream
/// frames. Keep the latest reported value per counter and publish once when the attempt
/// leaves scope (success, retry, cancellation, or failure), matching the wire
/// contract without double-counting a single request.
struct StreamUsageCommit<'a> {
    club: &'a HttpClub,
    latest: Option<super::usage::ReportedUsage>,
    raw_usage: serde_json::Map<String, serde_json::Value>,
    accounting: super::AccountingAttempt<'a>,
}

impl<'a> StreamUsageCommit<'a> {
    #[cfg(test)]
    fn new(club: &'a HttpClub) -> Self {
        Self::from_attempt(club, club.accounting.attempt())
    }
    fn from_attempt(club: &'a HttpClub, accounting: super::AccountingAttempt<'a>) -> Self {
        Self {
            club,
            latest: None,
            raw_usage: serde_json::Map::new(),
            accounting,
        }
    }

    fn observe(&mut self, frame: &serde_json::Value) {
        if let Some(obj) = frame.get("usage").and_then(serde_json::Value::as_object) {
            for (k, v) in obj {
                self.raw_usage.insert(k.clone(), v.clone());
            }
        }
        if let Some(newer) = frame.get("usage").and_then(super::usage::parse_http_usage) {
            self.latest
                .get_or_insert_with(Default::default)
                .update(newer);
            if let Some(usage) = self.latest {
                self.accounting
                    .observe(Some(self.club.accounting_observation(usage)));
            }
        }
    }

    fn raw_usage(&self) -> Option<serde_json::Value> {
        (!self.raw_usage.is_empty()).then(|| serde_json::Value::Object(self.raw_usage.clone()))
    }
}

impl Drop for StreamUsageCommit<'_> {
    fn drop(&mut self) {
        if let Some(usage) = self.latest.take() {
            self.club.record_usage_observation(usage);
            self.accounting
                .observe(Some(self.club.accounting_observation(usage)));
        }
    }
}

/// Fallback contract for ambiguous input/output aliases. Chat Completions
/// prompt/completion fields select their inclusive contract at observation time.
fn accounting_contract_for_url(base: &str) -> super::UsageContract {
    use super::{CacheConvention, ReasoningConvention, UsageContract};
    let Ok(url) = url::Url::parse(base) else {
        return UsageContract::default();
    };
    if url.scheme() != "https" {
        return UsageContract::default();
    }
    match url.host_str() {
        Some("api.openai.com" | "api.deepseek.com" | "openrouter.ai") => UsageContract {
            cache: CacheConvention::Included,
            reasoning: ReasoningConvention::Included,
        },
        Some("api.z.ai" | "open.bigmodel.cn") => UsageContract {
            cache: CacheConvention::Included,
            reasoning: ReasoningConvention::Unknown,
        },
        _ => UsageContract::default(),
    }
}

/// Provider-authored ids of DeepSeek's V4 Chat Completions family.
/// `deepseek-flash` is the live V4.1 Flash id; `deepseek-v4-flash` and the
/// experimental `deepseek-v4-flash-vision-exp` are the retired ids it
/// temporarily aliases. Matches are exact — a locally served V4 checkpoint
/// under its own id is a different, text-only checkpoint.
pub(crate) fn is_deepseek_v4_flash(model_l: &str) -> bool {
    matches!(
        model_l,
        "deepseek-flash" | "deepseek-v4-flash" | "deepseek-v4-flash-vision-exp"
    )
}

/// DeepSeek V4 Pro — the separate text-only Pro seat (service and billing
/// continue unchanged after the V4.1 Flash rename).
pub(crate) fn is_deepseek_v4_pro(model_l: &str) -> bool {
    model_l == "deepseek-v4-pro"
}

/// Either current DeepSeek V4 seat. The static window/cache map, the canonical
/// THINK ladder, and the provider-route gate all key off this one predicate so
/// the id set lives in exactly one place.
/// Where DeepSeek's own harness compacts (deepseek-harness
/// `compaction-basic`): min(0.8·W, W − O − 65,536) for its 1,000,000-token
/// window W and 256,000-token output reservation O. A cache hit is billed at
/// 1/50 of a miss, so a long cached context costs little; compacting early
/// loses working context and rebuilds the cache.
const DEEPSEEK_HARNESS_COMPACTION_BUDGET: usize = 678_464;

/// DeepSeek's output cap when no operator cap is set: its own harness's
/// default, within the V4.1 card's "at least 256K" and the API's 393,216.
const DEEPSEEK_MODEL_CARD_MAX_TOKENS: u32 = 256_000;

/// GLM-5.3's output cap when no operator cap is set: the API's own ceiling
/// (z.ai answers `[1,131072]` for glm-5.3 and glm-5.3-flash, and for glm-5.4
/// on 2026-11-23). Left unset, the provider default cut a 15-minute
/// high-effort think off mid-reasoning with no answer and no call
/// (`finish_reason=length`, a competition night 2026-10-01).
const GLM_MODEL_CARD_MAX_TOKENS: u32 = 131_072;

pub(crate) fn is_deepseek_v4_model(model_l: &str) -> bool {
    is_deepseek_v4_pro(model_l) || is_deepseek_v4_flash(model_l)
}

/// Input modalities the provider documents for a known cloud model id — the
/// same static model map as [`static_model_window`], so capability facts about
/// an id live in one place. `None` means *not declared*.
///
/// Current DeepSeek V4.1 Flash (`deepseek-flash`, plus the retired ids that
/// alias it) accepts native `image_url` base64 parts — PNG/JPEG/GIF/WebP in
/// user messages on Chat Completions — so it declares `text+image`; V4 Pro and
/// the retired `deepseek-chat`/`deepseek-reasoner` ids are `text`. Whether a
/// *route* may claim these is decided by the route itself, because the same id
/// string on a local or unknown endpoint is a different checkpoint.
pub(crate) fn static_model_input_modalities(model_l: &str) -> Option<&'static [&'static str]> {
    if is_deepseek_v4_flash(model_l)
        || model_l == "glm-5.3-flash"
        || is_kimi_k3_model(model_l)
        || is_muse_spark_model(model_l)
        || is_qwen4_model(model_l)
        || is_multimodal_claude_model(model_l)
        || model_l.starts_with("gemini-")
        || is_multimodal_grok_model(model_l)
        || is_multimodal_openai_model(model_l)
    {
        return Some(&["text", "image"]);
    }
    if is_deepseek_v4_pro(model_l)
        || matches!(model_l, "deepseek-chat" | "deepseek-reasoner" | "glm-5.3")
    {
        return Some(&["text"]);
    }
    None
}

fn is_multimodal_claude_model(model_l: &str) -> bool {
    let base = model_l.rsplit('/').next().unwrap_or(model_l);
    base.starts_with("claude-3")
        || base.starts_with("claude-4")
        || base.starts_with("claude-5")
        || base.starts_with("claude-opus")
        || base.starts_with("claude-sonnet")
        || base.starts_with("claude-haiku")
        || base.starts_with("claude-fable")
}

fn is_multimodal_grok_model(model_l: &str) -> bool {
    let base = model_l.rsplit('/').next().unwrap_or(model_l);
    base.starts_with("grok-4") || base.contains("grok-2-vision")
}

fn is_multimodal_openai_model(model_l: &str) -> bool {
    let base = model_l.rsplit('/').next().unwrap_or(model_l);
    base.starts_with("gpt-4o")
        || base.starts_with("gpt-4.1")
        || base.starts_with("gpt-5")
        || base.starts_with("gpt-6")
        || base == "o3"
        || base.starts_with("o3-")
        || base == "o4"
        || base.starts_with("o4-")
}

/// Static context-window + prompt-cache support for known cloud models that
/// don't expose a live `/props` (llama.cpp) or `max_model_len` (vLLM). Returns
/// `(context_window, supports_cache)`. Conservative and easy to extend.
pub(crate) fn static_model_window(model_l: &str) -> Option<(usize, bool)> {
    let m = model_l;
    if is_deepseek_v4_model(m) {
        // DeepSeek's current V4 API models both publish a 1M-token context and
        // retain the provider's always-on context cache.
        return Some((1_000_000, true));
    }
    if matches!(m, "glm-5.3" | "glm-5.4" | "glm-5.3-flash" | "glm-5.2") {
        // Z.ai GLM-5.3 / GLM-5.4 / GLM-5.3-Flash / GLM-5.2: 1M context, measured
        // prefix cache on the coding-plan endpoint (see
        // backend_prompt_cache_capable). GLM-5.4's cache engages later than its
        // siblings': a 2026-11-23 probe read 0 cached of 2,266 tokens where
        // glm-5.3 read 2,240, then 8,960 of 8,986 at a 9k prefix. Its 1M
        // window is the model card's figure, not measured.
        return Some((1_000_000, true));
    }
    if is_grok_xhigh_model(m) {
        // xAI publishes a 500k context for Grok 4.7 and Grok 4.6. Cache
        // affinity is an x-grok-conv-id header rather than angelX's
        // OpenAI-style body key, so keep that separate capability conservative.
        return Some((500_000, false));
    }
    if m.contains("gpt-6.2-sol") || m.contains("gpt-6.1-sol") || m.contains("gpt-6.1-terra") {
        return Some((500_000, true));
    }
    if m.contains("gpt-6") {
        return Some((272_000, true));
    }
    if m.contains("gpt-5") || m.contains("codex") {
        return Some((400_000, true));
    }
    if m.contains("o3") || m.contains("o1") {
        return Some((200_000, true));
    }
    if m == "claude-opus-5-5" {
        // Claude Opus 5.5: 1M context, prompt cache on the Messages API.
        return Some((1_000_000, true));
    }
    if matches!(
        m,
        "gemini-4-carbon" | "gemini-4-hydrogen" | "gemini-4-neon" | "gemini-4-argon"
    ) {
        // Google Gemini 4 API (`GET /v1beta/models` inputTokenLimit: 1,048,576).
        // The OpenAI-compatible endpoint rejects `prompt_cache_key` with 400, so
        // keep supports_cache false here.
        return Some((1_048_576, false));
    }
    if m.contains("claude") || m.contains("opus") || m.contains("sonnet") {
        return Some((200_000, true));
    }
    if m.contains("gpt-4o") || m.contains("gpt-4.1") || m.contains("gpt-4") {
        return Some((128_000, true));
    }
    if m.contains("tencent/hy3") || m.contains("hy3") {
        return Some((262_000, true));
    }
    if m.contains("nemotron-3-ultra")
        || m.contains("nemotron-3.5-lightning")
        || m.contains("ox-alpha")
        || m.contains("inkling")
    {
        // OpenRouter free / $0 breadth routes. Catalog context; no advertised
        // prompt cache on the free tier.
        return Some((1_000_000, false));
    }
    if m.contains("nemotron-3-super") || m.contains("laguna") || m.contains("union-alpha") {
        return Some((262_144, false));
    }
    if m.contains("north-mini-code") || m.contains("glm-5.2:free") {
        return Some((256_000, false));
    }
    if m == "openrouter/free" {
        return Some((200_000, false));
    }
    if m == "k3-256k" || m.contains("kimi-for-coding") {
        // Kimi Code plan routes: K2.7 Coding (both speeds) and the 256k K3.
        return Some((262_144, true));
    }
    if m.starts_with("k3.1-pro") {
        // Kimi Code plan K3.1 Pro (+ highspeed): `/models` reports
        // `context_length: 1048576`, same family/cache dialect as `k3`.
        return Some((1_048_576, true));
    }
    if m == "k3" || m.contains("kimi-k3") {
        // Reported by Moonshot's authenticated model catalog; the Kimi Code
        // plan calls the same model `k3`. Cache support measured, not folklore:
        // a 2026-08-10 paired probe against api.kimi.com/coding/v1 reported
        // `cached_tokens: 2030/2030` on the second identical request — a full
        // automatic prefix hit, OpenAI-dialect accounting, and a usage frame
        // under `stream_options.include_usage`.
        return Some((1_048_576, true));
    }
    if is_muse_spark_model(m) {
        // Meta Muse Spark / Wonder (including OpenRouter / Fireworks prefixed open-weight IDs):
        // 1M context, native prefix cache.
        return Some((1_000_000, true));
    }
    if m.contains("qwen") {
        // Alibaba DashScope Qwen / Qwen Coding Plan + Qwen4: 1M or 262k context, automatic prefix cache.
        if is_qwen4_model(m) {
            return Some((1_048_576, true));
        }
        if m.contains("qwen3.7")
            || m.contains("qwen3-coder")
            || m.contains("qwen-plus")
            || m.contains("qwen-max")
        {
            return Some((1_000_000, true));
        }
        return Some((262_144, true));
    }
    None
}

/// True when `base_url` points at a private/LAN/tailnet host (loopback, RFC-1918,
/// CGNAT 100.64/10 — which covers tailscale's 100.x addresses — or a bare
/// hostname with no dots). Used to pick a fail-fast connect timeout for fleet
/// boxes while WAN SOTA endpoints keep the conservative default.
pub(crate) fn is_private_host(base_url: &str) -> bool {
    let rest = base_url
        .trim()
        .strip_prefix("http://")
        .or_else(|| base_url.trim().strip_prefix("https://"))
        .unwrap_or(base_url.trim());
    let authority = rest
        .split(['/', '?'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    // Bracketed IPv6 must be peeled as a unit. Splitting `[::1]:8000` on `:`
    // first yields an empty host and incorrectly applies WAN timeouts/pooling.
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed
            .split_once(']')
            .map(|(host, _)| host)
            .unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        return false;
    }
    if host == "localhost" {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => {
                let [a, b, ..] = v4.octets();
                v4.is_loopback() || v4.is_private() || (a == 100 && (64..=127).contains(&b))
            }
            std::net::IpAddr::V6(v6) => {
                let first = v6.segments()[0];
                v6.is_loopback()
                    || (first & 0xfe00) == 0xfc00 // unique-local fc00::/7
                    || (first & 0xffc0) == 0xfe80 // link-local fe80::/10
            }
        };
    }
    if !host.contains('.') {
        return true; // bare LAN/tailnet hostname
    }
    let octets: Vec<u8> = host.split('.').filter_map(|o| o.parse().ok()).collect();
    match octets.as_slice() {
        [127, ..] | [10, ..] | [192, 168, ..] => true,
        [172, b, ..] => (16..=31).contains(b),
        [100, b, ..] => (64..=127).contains(b), // CGNAT incl. tailscale 100.64/10
        _ => false,
    }
}

/// Reusable sockets retained per backend. Local inference servers are routinely
/// driven by 80-way waves, so retaining only ureq's old 16 sockets forced most
/// agents to reconnect before every stage. WAN providers keep the conservative
/// pool; operators can override either with `ANGEL_HTTP_IDLE_CONNECTIONS`.
pub(crate) fn idle_connections_per_host(base_url: &str) -> usize {
    if let Some(n) = idle_connections_override() {
        return n;
    }
    if is_private_host(base_url) { 96 } else { 16 }
}

fn idle_connections_override() -> Option<usize> {
    #[cfg(not(test))]
    {
        static OVERRIDE: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        *OVERRIDE.get_or_init(idle_connections_override_from_env)
    }
    #[cfg(test)]
    idle_connections_override_from_env()
}

fn idle_connections_override_from_env() -> Option<usize> {
    std::env::var("ANGEL_HTTP_IDLE_CONNECTIONS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
        .map(|n| n.min(512))
}

/// Bounded THINK ladder offered by the agent panel for HTTP-backed models —
/// the canonical lowercase values sent as `reasoning_effort`.
const HTTP_EFFORT_LEVELS: [&str; 4] = ["none", "low", "medium", "high"];
/// Grok 4.7 and Grok 4.6. No `none` rung; `xhigh` is the top. Grok 4.5 stops
/// at `high` and stays on the generic ladder.
const GROK_46_HTTP_EFFORT_LEVELS: [&str; 4] = ["low", "medium", "high", "xhigh"];
const KIMI_K3_HTTP_EFFORT_LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

fn is_grok_xhigh_model(model_l: &str) -> bool {
    matches!(model_l, "grok-4.7" | "grok-4.6")
}

fn is_kimi_k3_model(model_l: &str) -> bool {
    model_l == "k3"
        || model_l.contains("kimi-k3")
        || model_l.starts_with("k3.")
        || model_l.starts_with("k3-")
}

/// Qwen4 native thinking levels (verified 2026-12-04 against live
/// `vllm/vllm-openai:qwen4` serving `Qwen4-35B-A3B`): template supports
/// `off` / `low` / `high` / `xhigh`; vLLM's OpenAI schema accepts top-level
/// `none` (mapped to `off`), `low`, `high`, `xhigh`, and rejects `medium`,
/// `minimal`, `max`, and top-level `off` with HTTP 400.
const QWEN4_HTTP_EFFORT_LEVELS: [&str; 4] = ["none", "low", "high", "xhigh"];

pub(crate) fn is_qwen4_model(model_l: &str) -> bool {
    model_l
        .split(|c: char| matches!(c, '/' | ':' | ',' | ' ' | '\t'))
        .any(|part| {
            part == "qwen4"
                || part.strip_prefix("qwen4").is_some_and(|rest| {
                    rest.starts_with('-') || rest.starts_with('.') || rest.starts_with('_')
                })
        })
}

fn is_muse_spark_model(model_l: &str) -> bool {
    model_l.contains("muse-spark") || model_l.contains("muse-wonder")
}
/// Current DeepSeek V4 thinking-mode controls (verified 2026-09-17 against the
/// provider's thinking-mode guide): thinking is on by default at `high`, the
/// depth rungs are `low` / `high` / `max` (`minimal`→low, `medium`/`xhigh`→high,
/// `ultra`→max), and `none` is the documented `thinking: {type: disabled}`
/// toggle — a switch, never a `reasoning_effort` rung. An unset operator control
/// sends neither field, leaving the provider's own default in force.
const DEEPSEEK_V4_HTTP_EFFORT_LEVELS: [&str; 4] = ["none", "low", "high", "max"];
/// GLM-5.3 / GLM-5.3-Flash accept `reasoning_effort` rungs low / high / max
/// with thinking locked on (verified 2026-08-28 against the coding endpoint:
/// `low` bounds reasoning_tokens; `thinking.type: "disabled"` is rejected).
/// GLM-5.4 shares the ladder: those are the three levels z.ai documents for
/// it. Its effort field also accepts other spellings without an error.
const GLM_LOCKED_HTTP_EFFORT_LEVELS: [&str; 3] = ["low", "high", "max"];

/// How a backend expects its reasoning/thinking control spelled on the wire.
/// One canonical operator ladder (`none/low/medium/high`) is translated into
/// each provider's native dialect at request-build time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReasoningDialect {
    /// OpenAI-style top-level `reasoning_effort` string — o-series,
    /// deepseek-reasoner, OpenRouter, and most compatible servers.
    OpenAiEffort,
    /// Zhipu/Z.ai GLM `thinking: {"type": "enabled"|"disabled"}` block.
    GlmThinking,
    /// Qwen3-family `chat_template_kwargs.enable_thinking` boolean
    /// (vLLM / llama.cpp OpenAI-compatible servers).
    QwenEnableThinking,
}

/// Name-list folklore, demoted to a *promotion-only* hint: a name that
/// guarantees a reasoning model (deepseek-r1, o-series, qwq…) declares
/// `Some(true)`; anything else is `None` — unknown, never a declared "no". The
/// old boolean form manufactured a "no" for every unrecognized model and
/// silently stripped operator-set effort, which reads as the control not
/// existing (the silent-gate law).
pub(crate) fn folklore_reasoning(model_l: &str) -> Option<bool> {
    (is_qwen4_model(model_l)
        || [
            "r1",
            "deepseek-r",
            "o1",
            "o3",
            "qwq",
            "reason",
            "think",
            "siq",
        ]
        .iter()
        .any(|k| model_l.contains(k)))
    .then_some(true)
}

/// Read capability truth out of an OpenAI-compatible `/models` catalog for one
/// model id. Single-model servers (vLLM, llama.cpp) report the loaded window at
/// `data[0]`; multi-model catalogs (OpenRouter) are searched by id, where an
/// entry's `context_length` gives the real window and its
/// `supported_parameters` list — when present — is a genuine capability
/// declaration for reasoning controls, not a guess.
pub(crate) fn catalog_capabilities(
    v: &serde_json::Value,
    model: &str,
) -> (Option<usize>, Option<bool>) {
    let by_id = v.get("data").and_then(|d| d.as_array()).and_then(|list| {
        list.iter()
            .find(|e| e.get("id").and_then(|i| i.as_str()) == Some(model))
    });
    entry_capabilities(v.pointer("/data/0"), by_id)
}

/// Legacy routes may report the loaded window separately from the model ID.
/// Explicit gateway modes take both from the same row.
fn entry_capabilities(
    loaded: Option<&serde_json::Value>,
    by_id: Option<&serde_json::Value>,
) -> (Option<usize>, Option<bool>) {
    let window = loaded
        .and_then(|row| row["max_model_len"].as_u64())
        .or_else(|| loaded?.pointer("/meta/n_ctx")?.as_u64())
        .or_else(|| {
            by_id
                .and_then(|e| {
                    e.get("context_length")
                        .or_else(|| e.get("context_window"))
                        .or_else(|| e.get("max_model_len"))
                })
                .and_then(|x| x.as_u64())
        })
        .filter(|&n| n > 0)
        .map(|n| n as usize);
    let declared = by_id
        .and_then(|e| e.get("supported_parameters"))
        .and_then(|p| p.as_array())
        .map(|params| {
            params
                .iter()
                .filter_map(|p| p.as_str())
                .any(|p| matches!(p, "reasoning" | "include_reasoning" | "reasoning_effort"))
        });
    (window, declared)
}

/// One snapshot per endpoint. Only configured modes need retained metadata;
/// each mode keeps its slot index so frame reads do not hash a model ID.
pub(super) struct LocalCatalog {
    slots: HashMap<String, usize>,
    entries: std::sync::OnceLock<Vec<Option<LocalCatalogEntry>>>,
}

struct LocalCatalogEntry {
    capabilities: (Option<usize>, Option<bool>),
    levels: Option<Vec<String>>,
}

impl LocalCatalogEntry {
    fn from_row(row: &serde_json::Value) -> Self {
        let mut capabilities = entry_capabilities(Some(row), Some(row));
        let levels = row["supported_reasoning_levels"].as_array().map(|levels| {
            levels
                .iter()
                .filter_map(|level| level.as_str().or_else(|| level["effort"].as_str()))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        });
        if levels.as_ref().is_some_and(|levels| !levels.is_empty()) {
            capabilities.1 = Some(true);
        }
        Self {
            capabilities,
            levels,
        }
    }
}

impl LocalCatalog {
    pub(super) fn for_models<'a>(models: impl Iterator<Item = &'a str>) -> Option<Arc<Self>> {
        let slots: HashMap<_, _> = models
            .enumerate()
            .map(|(i, id)| (id.to_owned(), i))
            .collect();
        (!slots.is_empty()).then(|| {
            Arc::new(Self {
                slots,
                entries: Default::default(),
            })
        })
    }

    fn observe(&self, value: &serde_json::Value) {
        if let Some(rows) = value.get("data").and_then(|v| v.as_array())
            && !rows.is_empty()
        {
            self.entries.get_or_init(|| {
                let mut entries: Vec<_> = (0..self.slots.len()).map(|_| None).collect();
                for row in rows {
                    if let Some(&slot) = row["id"].as_str().and_then(|id| self.slots.get(id)) {
                        entries[slot] = Some(LocalCatalogEntry::from_row(row));
                    }
                }
                entries
            });
        }
    }

    fn entry(&self, slot: usize) -> Option<&LocalCatalogEntry> {
        self.entries.get()?.get(slot)?.as_ref()
    }
}

/// Does this error read as the backend rejecting the reasoning field itself,
/// rather than a transport, auth, or model failure? Conservative on purpose:
/// only client-rejection classes (HTTP 400/422 or a 200 `{"error":…}`
/// envelope), and only when the message names the field this dialect puts on
/// the wire.
/// Does this error read as the backend rejecting the *image parts* of the
/// request, rather than a transport, auth, or model failure? Conservative on
/// purpose: client-rejection classes only. Either the message names the
/// multimodal part, or it says content parts may only be `text` (Z.ai coding
/// HTTP 400 code 1210: `messages.content.type is invalid, allowed values:
/// ['text']`, which never says "image"). A bare 400 about something else must
/// not poison images. The caller still requires the body to have carried an
/// `image_url` part.
pub(crate) fn is_tool_image_rejection(error: &str) -> bool {
    let rejection_class = error.starts_with("HTTP 400")
        || error.starts_with("HTTP 422")
        || error.starts_with("api error:");
    if !rejection_class {
        return false;
    }
    if is_image_part_rejection(error) {
        return true;
    }
    let e = error.to_ascii_lowercase();
    (e.contains("role") || e.contains("tool"))
        && (e.contains("content") || e.contains("string") || e.contains("array"))
        && (e.contains("invalid")
            || e.contains("expected")
            || e.contains("unsupported")
            || e.contains("not allowed")
            || e.contains("must be"))
}

pub(crate) fn is_image_part_rejection(error: &str) -> bool {
    let rejection_class = error.starts_with("HTTP 400")
        || error.starts_with("HTTP 422")
        || error.starts_with("api error:");
    if !rejection_class {
        return false;
    }
    let e = error.to_ascii_lowercase();
    e.contains("image_url")
        || e.contains("image url")
        || e.contains("multimodal")
        || (e.contains("image")
            && (e.contains("part") || e.contains("not support") || e.contains("unsupported")))
        || text_only_content_type_rejection(&e)
}

/// Z.ai's coding endpoint rejects every non-text content part without naming
/// the image. Match only when the allowed set is text and nothing else — a
/// list that also names image, audio, or video is a different bug.
fn text_only_content_type_rejection(error_lower: &str) -> bool {
    let names_content_type =
        error_lower.contains("content.type") || error_lower.contains("content_type");
    if !names_content_type {
        return false;
    }
    let says_invalid = error_lower.contains("invalid")
        || error_lower.contains("unsupported")
        || error_lower.contains("not support")
        || error_lower.contains("not allowed");
    if !says_invalid {
        return false;
    }
    let allows_text = error_lower.contains("'text'")
        || error_lower.contains("\"text\"")
        || error_lower.contains("[text]");
    if !allows_text {
        return false;
    }
    let allows_other_part = ["image", "audio", "video", "'file'", "\"file\""]
        .iter()
        .any(|needle| error_lower.contains(needle));
    !allows_other_part
}

pub(crate) fn is_reasoning_field_rejection(error: &str, dialect: ReasoningDialect) -> bool {
    let rejection_class = error.starts_with("HTTP 400")
        || error.starts_with("HTTP 422")
        || error.starts_with("api error:");
    if !rejection_class {
        return false;
    }
    let e = error.to_ascii_lowercase();
    match dialect {
        ReasoningDialect::OpenAiEffort => {
            e.contains("reasoning_effort") || e.contains("reasoning.effort")
        }
        ReasoningDialect::GlmThinking => e.contains("thinking"),
        ReasoningDialect::QwenEnableThinking => {
            e.contains("enable_thinking") || e.contains("chat_template_kwargs")
        }
    }
}

/// Stable env namespace for provider-specific request knobs. Aggregators use
/// model ids as their UI label (`tencent/hy3:free`), which is not a usable
/// shell-variable suffix; recognize the provider URL before falling back to
/// a sanitized club label.
pub(crate) fn is_openrouter_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("openrouter.ai")
        || lower.contains("/openrouter/")
        || lower.ends_with("/openrouter")
}

pub(crate) fn openrouter_provider_routing(url: &str) -> Option<serde_json::Value> {
    if !is_openrouter_url(url) {
        return None;
    }
    let parse_list = |key: &str| -> Option<Vec<String>> {
        let raw = std::env::var(key).ok()?;
        let items: Vec<String> = raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        (!items.is_empty()).then_some(items)
    };
    let mut map = serde_json::Map::new();
    if let Some(order) = parse_list("ANGEL_OPENROUTER_PROVIDER_ORDER") {
        map.insert("order".into(), serde_json::json!(order));
    }
    if let Some(only) = parse_list("ANGEL_OPENROUTER_PROVIDER_ONLY") {
        map.insert("only".into(), serde_json::json!(only));
    }
    if let Some(ignore) = parse_list("ANGEL_OPENROUTER_PROVIDER_IGNORE") {
        map.insert("ignore".into(), serde_json::json!(ignore));
    }
    if let Ok(raw) = std::env::var("ANGEL_OPENROUTER_ALLOW_FALLBACKS") {
        match raw.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => {
                map.insert("allow_fallbacks".into(), serde_json::json!(true));
            }
            "0" | "false" | "no" | "off" => {
                map.insert("allow_fallbacks".into(), serde_json::json!(false));
            }
            _ => {}
        }
    }
    if let Ok(raw) = std::env::var("ANGEL_OPENROUTER_PROVIDER_SORT") {
        let sort = raw.trim();
        if !sort.is_empty() {
            map.insert("sort".into(), serde_json::json!(sort));
        }
    }
    (!map.is_empty()).then_some(serde_json::Value::Object(map))
}

fn env_prefix_for(name: &str, base_url: &str) -> String {
    if is_openrouter_url(base_url) {
        return "OPENROUTER".to_string();
    }
    name.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

/// How long a draw-path effort snapshot may serve after `route_state_revision`
/// and [`reasoning_env_generation`] last matched. Env strings are seed-once
/// ([`reasoning_env_var`]) until formation/test resync; this TTL only rebuilds
/// from that cache. THINK override and capability mutations bump the revision
/// and invalidate immediately.
const EFFORT_ENV_TTL: Duration = Duration::from_millis(150);

/// Wire-format tool array shared across hops while the schema fingerprint is
/// stable. Process-wide Arc: every HttpClub speaks the same OpenAI function
/// shape, and the fingerprint already keys the set. Callers still take a
/// Value clone for the body (serde owns it), but the rebuild of ~50 function
/// objects is skipped on cache hits.
fn tools_wire_json(tools: &[ToolDef]) -> serde_json::Value {
    use serde_json::json;
    let fp = crate::agent::turn::defs_fingerprint(tools);
    static CACHE: Mutex<Option<(u64, Arc<serde_json::Value>)>> = Mutex::new(None);
    if let Ok(guard) = CACHE.lock()
        && let Some((cached_fp, value)) = guard.as_ref()
        && *cached_fp == fp
    {
        return value.as_ref().clone();
    }
    let defs: Vec<serde_json::Value> = tools
        .iter()
        .map(|t| {
            // Clone params by reference into the JSON tree once; params are
            // already owned Values on the ToolDef.
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": object_tool_parameters(&t.params),
                },
            })
        })
        .collect();
    let value = Arc::new(serde_json::Value::Array(defs));
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((fp, Arc::clone(&value)));
    }
    value.as_ref().clone()
}

/// Function calls always carry an object argument. xAI rejects root argument
/// unions even when `type: object` is also present. Advertise the union's object
/// fields as a flat record, requiring only fields common to every branch. The
/// original ToolDef is untouched: prompt-or-recipe/exclusive validation still
/// belongs to the tool, not the provider's smaller JSON-schema dialect.
fn object_tool_parameters(params: &serde_json::Value) -> serde_json::Value {
    fn accepts_object(schema: &serde_json::Value) -> bool {
        match schema.get("type") {
            Some(serde_json::Value::String(t)) => t == "object",
            Some(serde_json::Value::Array(ts)) => ts.iter().any(|t| t == "object"),
            _ => schema.is_object(),
        }
    }
    let mut params = params.clone();
    let Some(map) = params.as_object_mut() else { return params; };
    map.insert("type".into(), "object".into());
    for key in ["anyOf", "oneOf"] {
        let Some(serde_json::Value::Array(branches)) = map.remove(key) else { continue; };
        let branches: Vec<_> = branches.iter().filter(|b| accepts_object(b))
            .map(object_tool_parameters).collect();
        let mut common: Option<std::collections::BTreeSet<String>> = None;
        for branch in branches {
            if let Some(fields) = branch.get("properties").and_then(|v| v.as_object()) {
                let properties = map.entry("properties").or_insert_with(|| serde_json::json!({}));
                if let Some(properties) = properties.as_object_mut() {
                    for (name, schema) in fields {
                        match properties.get_mut(name) {
                            Some(existing) if existing != schema => {
                                *existing = serde_json::json!({"anyOf": [existing.clone(), schema]});
                            }
                            Some(_) => {},
                            None => { properties.insert(name.clone(), schema.clone()); }
                        }
                    }
                }
            }
            let required: std::collections::BTreeSet<String> = branch.get("required")
                .and_then(|v| v.as_array()).into_iter().flatten()
                .filter_map(|v| v.as_str().map(str::to_owned)).collect();
            common = Some(match common { None => required, Some(previous) => previous.intersection(&required).cloned().collect() });
        }
        if let Some(common) = common && !common.is_empty() {
            let required = map.entry("required").or_insert_with(|| serde_json::json!([]));
            if let Some(required) = required.as_array_mut() {
                for name in common { let name = serde_json::Value::String(name); if !required.contains(&name) { required.push(name); } }
            }
        }
    }
    params
}

#[cfg(test)]
mod object_tool_parameters_tests {
    use super::object_tool_parameters;
    use serde_json::json;

    #[test]
    fn object_tool_parameters_rejects_nullable_root_not_nullable_properties() {
        // The actual failed-provider shape: optional vfx argument record.
        let original = json!({"anyOf": [
            {"type": "object", "properties": {
                "prompt": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                "recipe": {"type": "object"}
            }, "oneOf": [{"required": ["prompt"]}, {"required": ["recipe"]}]},
            {"type": "null"}
        ]});
        let fixed = object_tool_parameters(&original);
        assert_eq!(fixed["type"], "object");
        assert!(fixed.get("anyOf").is_none());
        assert!(fixed.get("oneOf").is_none());
        assert_eq!(fixed["properties"]["prompt"], original["anyOf"][0]["properties"]["prompt"]);
        assert_eq!(fixed["properties"]["recipe"]["type"], "object");
        assert!(fixed.get("required").is_none());
        assert_eq!(original["anyOf"].as_array().unwrap().len(), 2);
        assert_eq!(object_tool_parameters(&fixed), fixed);
    }

    #[test]
    fn object_tool_parameters_preserves_normal_object_schemas() {
        let schema = json!({"type":"object","properties":{"x":{"type":"integer"}},"required":["x"],"additionalProperties":false});
        assert_eq!(object_tool_parameters(&schema), schema);
    }

    #[test]
    fn object_tool_parameters_only_requires_common_union_fields() {
        let schema = json!({"oneOf": [
            {"type":"object", "properties":{"action":{"type":"string"},"x":{"type":"number"}},"required":["action","x"]},
            {"type":"object", "properties":{"action":{"type":"string"},"y":{"type":"number"}},"required":["action","y"]}
        ]});
        let fixed = object_tool_parameters(&schema);
        assert_eq!(fixed["required"], json!(["action"]));
        assert!(fixed["properties"].get("x").is_some());
        assert!(fixed["properties"].get("y").is_some());
    }
}

/// Serialize a JSON body into a thread-local scratch buffer, then take ownership
/// of the bytes. Avoids the allocator churn of `serde_json::to_vec` growing a
/// fresh Vec on every hop of a multi-turn coding session.
fn encode_json_bytes(body: &serde_json::Value) -> Result<Vec<u8>, serde_json::Error> {
    thread_local! {
        static BUF: std::cell::RefCell<Vec<u8>> =
            std::cell::RefCell::new(Vec::with_capacity(64 * 1024));
    }
    BUF.with(|cell| {
        let mut buf = cell.borrow_mut();
        buf.clear();
        serde_json::to_writer(&mut *buf, body)?;
        Ok(std::mem::take(&mut *buf))
    })
}

/// Process-wide OpenRouter Claude cache knobs
/// (`ANGEL_OPENROUTER_ANTHROPIC_CACHE`, `ANGEL_ANTHROPIC_CACHE_PREFIX_FLOOR`,
/// `ANGEL_ANTHROPIC_CACHE_TTL`). Hop-start body-build consults these on every
/// request, so the env is read once. Tests resync under `env_lock` the same
/// way stream-usage / max-tokens / prompt-cache caches do. Breakpoint and TTL
/// send policy is unchanged.
static OPENROUTER_ANTHROPIC_CACHE_CFG: std::sync::OnceLock<Mutex<Option<(bool, usize, bool)>>> =
    std::sync::OnceLock::new();

fn openrouter_anthropic_cache_cfg_slot() -> &'static Mutex<Option<(bool, usize, bool)>> {
    OPENROUTER_ANTHROPIC_CACHE_CFG.get_or_init(|| Mutex::new(None))
}

fn openrouter_anthropic_cache_cfg() -> (bool, usize, bool) {
    let mut slot = openrouter_anthropic_cache_cfg_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(cfg) = *slot {
        return cfg;
    }
    let cfg = openrouter_anthropic_cache_cfg_from_env();
    *slot = Some(cfg);
    cfg
}

fn openrouter_anthropic_cache_cfg_from_env() -> (bool, usize, bool) {
    let enabled = std::env::var("ANGEL_OPENROUTER_ANTHROPIC_CACHE")
        .ok()
        .map(|value| {
            !matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            )
        })
        .unwrap_or(true);
    let floor = std::env::var("ANGEL_ANTHROPIC_CACHE_PREFIX_FLOOR")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(1024)
        .clamp(256, 65_536);
    let ttl_1h = std::env::var("ANGEL_ANTHROPIC_CACHE_TTL")
        .ok()
        .is_some_and(|ttl| ttl.trim() == "1h");
    (enabled, floor, ttl_1h)
}

/// Re-read OpenRouter Claude cache knobs into the cache. Tests that hold
/// `crate::tests::env_lock()` and mutate those vars must call this so the
/// cache observes the override; call again after the env guard drops to restore.
#[cfg(test)]
pub(crate) fn resync_openrouter_anthropic_cache_from_env() {
    *openrouter_anthropic_cache_cfg_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptCacheMode {
    /// Unset: capability-gated (detected cache backends only).
    Capability,
    /// Explicit truthy: send unless known non-caching.
    ForceOn,
    /// Explicit off.
    Off,
}

fn prompt_cache_global_mode() -> PromptCacheMode {
    #[cfg(not(test))]
    {
        static MODE: std::sync::OnceLock<PromptCacheMode> = std::sync::OnceLock::new();
        *MODE.get_or_init(prompt_cache_global_mode_from_env)
    }
    #[cfg(test)]
    match prompt_cache_club_pin("ANGEL_PROMPT_CACHE") {
        Some(false) => PromptCacheMode::Off,
        Some(true) => PromptCacheMode::ForceOn,
        None => PromptCacheMode::Capability,
    }
}

fn prompt_cache_global_mode_from_env() -> PromptCacheMode {
    match std::env::var("ANGEL_PROMPT_CACHE")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .as_deref()
    {
        Some("0" | "off" | "false" | "no") => PromptCacheMode::Off,
        Some(_) => PromptCacheMode::ForceOn,
        None => PromptCacheMode::Capability,
    }
}

fn prompt_cache_explicit_key_from_env() -> Option<String> {
    std::env::var("ANGEL_PROMPT_CACHE_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
}

/// Process-wide `ANGEL_PROMPT_CACHE_KEY`. Hop start consults this on every
/// request, so the env is read once. Tests resync under `env_lock` the same
/// way stream-usage / max-tokens caches do.
static PROMPT_CACHE_EXPLICIT_KEY: std::sync::OnceLock<Mutex<Option<Option<String>>>> =
    std::sync::OnceLock::new();

fn prompt_cache_explicit_key_slot() -> &'static Mutex<Option<Option<String>>> {
    PROMPT_CACHE_EXPLICIT_KEY.get_or_init(|| Mutex::new(None))
}

fn prompt_cache_explicit_key() -> Option<String> {
    let mut slot = prompt_cache_explicit_key_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(key) = slot.as_ref() {
        return key.clone();
    }
    let key = prompt_cache_explicit_key_from_env();
    *slot = Some(key.clone());
    key
}

/// Process-wide `ANGEL_<CLUB>_PROMPT_CACHE` pins. Hop-start body-build consults
/// the per-club pin on every hop, so each env name is read once. Tests resync
/// under `env_lock` the same way stream-usage / max-tokens caches do.
static PROMPT_CACHE_CLUB_PINS: std::sync::OnceLock<Mutex<HashMap<String, Option<bool>>>> =
    std::sync::OnceLock::new();

fn prompt_cache_club_pins() -> &'static Mutex<HashMap<String, Option<bool>>> {
    PROMPT_CACHE_CLUB_PINS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn prompt_cache_club_pin(name: &str) -> Option<bool> {
    let mut pins = prompt_cache_club_pins()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&pin) = pins.get(name) {
        return pin;
    }
    let pin = env_truthy_pin(name);
    pins.insert(name.to_string(), pin);
    pin
}

/// Re-read global and per-club `PROMPT_CACHE` pins and `ANGEL_PROMPT_CACHE_KEY`
/// into the cache. Tests that hold `crate::tests::env_lock()` and mutate those
/// vars must call this so the cache observes the override; call again after
/// the env guard drops to restore.
#[cfg(test)]
pub(crate) fn resync_prompt_cache_from_env() {
    prompt_cache_club_pins()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    *prompt_cache_explicit_key_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// Global `ANGEL_STREAM_USAGE` pin: `Some(true/false)` when set, `None` when
/// unset (fall through to capability detection).
fn stream_usage_global() -> Option<bool> {
    #[cfg(not(test))]
    {
        static PIN: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
        *PIN.get_or_init(|| env_truthy_pin("ANGEL_STREAM_USAGE"))
    }
    #[cfg(test)]
    stream_usage_club_pin("ANGEL_STREAM_USAGE")
}

/// Parse a truthy/falsey env pin. `None` when unset or empty.
fn env_truthy_pin(name: &str) -> Option<bool> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .map(|v| !matches!(v.as_str(), "0" | "off" | "false" | "no"))
}

/// Process-wide `ANGEL_<CLUB>_STREAM_USAGE` pins. Streaming body-build consults
/// the per-club pin on every hop, so each env name is read once. Tests resync
/// under `env_lock` the same way stream hop knobs do.
static STREAM_USAGE_CLUB_PINS: std::sync::OnceLock<Mutex<HashMap<String, Option<bool>>>> =
    std::sync::OnceLock::new();

fn stream_usage_club_pins() -> &'static Mutex<HashMap<String, Option<bool>>> {
    STREAM_USAGE_CLUB_PINS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn stream_usage_club_pin(name: &str) -> Option<bool> {
    let mut pins = stream_usage_club_pins()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&pin) = pins.get(name) {
        return pin;
    }
    let pin = env_truthy_pin(name);
    pins.insert(name.to_string(), pin);
    pin
}

/// Re-read global and per-club `STREAM_USAGE` pins into the cache. Tests that
/// hold `crate::tests::env_lock()` and mutate either var must call this so the
/// cache observes the override; call again after the env guard drops to restore.
#[cfg(test)]
pub(crate) fn resync_stream_usage_pins_from_env() {
    stream_usage_club_pins()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

/// Process-wide `ANGEL_{CLUB}_MAX_TOKENS` / `ANGEL_CLUB_MAX_TOKENS`. Hop start
/// (`output_budget_policy`) consults these on every request, so each env name
/// is read once. Tests resync under `env_lock` the same way stream hop knobs do.
static MAX_TOKENS_ENV_CACHE: std::sync::OnceLock<Mutex<HashMap<String, Option<u32>>>> =
    std::sync::OnceLock::new();

fn max_tokens_env_cache() -> &'static Mutex<HashMap<String, Option<u32>>> {
    MAX_TOKENS_ENV_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn parse_max_tokens_env(name: &str) -> Option<u32> {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|tokens| *tokens > 0)
}

pub(crate) fn max_tokens_env(name: &str) -> Option<u32> {
    let mut cache = max_tokens_env_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&tokens) = cache.get(name) {
        return tokens;
    }
    let tokens = parse_max_tokens_env(name);
    cache.insert(name.to_string(), tokens);
    tokens
}

/// Re-read club max-tokens env names into the cache. Tests that hold
/// `crate::tests::env_lock()` and mutate the vars must call this so the cache
/// observes the override; call again after the env guard drops to restore.
#[cfg(test)]
pub(crate) fn resync_max_tokens_env_from_env() {
    max_tokens_env_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

/// Process-wide `ANGEL_<CLUB>_REASONING_EFFORT` / `ANGEL_REASONING_EFFORT` /
/// `ANGEL_<CLUB>_REASONING_DIALECT` strings. FrameChrome → `Bag::reasoning_effort`
/// consults these on the draw path, so each name is read once until
/// [`resync_reasoning_effort_env_from_env`] (formation apply / tests). THINK
/// override and `route_state_revision` still invalidate the snapshot.
static REASONING_ENV_CACHE: std::sync::OnceLock<Mutex<HashMap<String, Option<String>>>> =
    std::sync::OnceLock::new();
static REASONING_ENV_GENERATION: AtomicU64 = AtomicU64::new(0);

fn reasoning_env_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    REASONING_ENV_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Seed-once getenv for a reasoning-effort or dialect knob.
pub(crate) fn reasoning_env_var(name: &str) -> Option<String> {
    let mut cache = reasoning_env_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(value) = cache.get(name) {
        return value.clone();
    }
    let value = std::env::var(name).ok();
    cache.insert(name.to_string(), value.clone());
    value
}

pub(crate) fn reasoning_env_generation() -> u64 {
    REASONING_ENV_GENERATION.load(Ordering::Relaxed)
}

/// Re-read reasoning-effort and dialect env strings into the cache. Formation
/// apply/leave call this after writing those knobs so Grok War pins
/// land on the next draw. Tests that hold `crate::tests::env_lock()` and mutate
/// the vars must call this so the cache observes the override; call again after
/// the env guard drops to restore.
pub(crate) fn resync_reasoning_effort_env_from_env() {
    reasoning_env_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    REASONING_ENV_GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Launch-config metadata re-probe TTL. `0` = probe once and never again.
fn metadata_ttl() -> Duration {
    #[cfg(not(test))]
    {
        static TTL: std::sync::OnceLock<Duration> = std::sync::OnceLock::new();
        *TTL.get_or_init(metadata_ttl_from_env)
    }
    #[cfg(test)]
    metadata_ttl_from_env()
}

fn metadata_ttl_from_env() -> Duration {
    Duration::from_secs(
        std::env::var("ANGEL_METADATA_TTL_SECS")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(120),
    )
}

/// The local Qwen3.6 helper is served under this exact alias.
fn is_treebeard_model(model: &str) -> bool {
    model.trim().eq_ignore_ascii_case("treebeard")
}

/// Launch-config: whether GLM default thinking is forced on (rare escape hatch).
fn glm_thinking_default_on() -> bool {
    #[cfg(not(test))]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(glm_thinking_default_on_from_env)
    }
    #[cfg(test)]
    glm_thinking_default_on_from_env()
}

fn glm_thinking_default_on_from_env() -> bool {
    std::env::var("ANGEL_GLM_THINKING_DEFAULT")
        .ok()
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on" | "enabled" | "high"
            )
        })
        .unwrap_or(false)
}

/// Preserved Thinking for Z.ai GLM-5.x coding agents: when enabled, sends
/// `thinking.clear_thinking = false` and `clear_thinking = false` and replays
/// captured `reasoning_content` across assistant tool-call turns so Z.ai keeps
/// multi-hop reasoning continuity and KV prefix cache hot.
fn glm_preserved_thinking_enabled() -> bool {
    #[cfg(not(test))]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(glm_preserved_thinking_from_env)
    }
    #[cfg(test)]
    glm_preserved_thinking_from_env()
}

fn glm_preserved_thinking_from_env() -> bool {
    std::env::var("ANGEL_GLM_PRESERVED_THINKING")
        .ok()
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on" | "enabled"
            )
        })
        .unwrap_or(false)
}

fn glm_temperature_from_env() -> Option<f64> {
    std::env::var("ANGEL_GLM_TEMPERATURE")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && (0.0..=2.0).contains(v))
}

fn glm_temperature_override() -> Option<f64> {
    #[cfg(not(test))]
    {
        static VAL: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
        *VAL.get_or_init(glm_temperature_from_env)
    }
    #[cfg(test)]
    glm_temperature_from_env()
}

fn glm_top_p_from_env() -> Option<f64> {
    std::env::var("ANGEL_GLM_TOP_P")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0 && *v <= 1.0)
}

fn glm_top_p_override() -> Option<f64> {
    #[cfg(not(test))]
    {
        static VAL: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
        *VAL.get_or_init(glm_top_p_from_env)
    }
    #[cfg(test)]
    glm_top_p_from_env()
}

const GLM_RUNAWAY_REASONING_ERR: &str = "glm runaway reasoning aborted";
const GLM_RUNAWAY_CUE_MARKER: &str = "[glm-runaway-recovery]";

fn glm_hop1_think_abort_secs_from_env() -> u64 {
    std::env::var("ANGEL_GLM_HOP1_THINK_ABORT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

fn glm_hop1_think_abort_secs() -> u64 {
    #[cfg(not(test))]
    {
        static VAL: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        *VAL.get_or_init(glm_hop1_think_abort_secs_from_env)
    }
    #[cfg(test)]
    glm_hop1_think_abort_secs_from_env()
}

fn glm_hop_think_abort_secs_from_env() -> u64 {
    std::env::var("ANGEL_GLM_HOP_THINK_ABORT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

fn glm_hop_think_abort_secs() -> u64 {
    #[cfg(not(test))]
    {
        static VAL: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        *VAL.get_or_init(glm_hop_think_abort_secs_from_env)
    }
    #[cfg(test)]
    glm_hop_think_abort_secs_from_env()
}

fn glm_reasoning_loop_guard_from_env() -> bool {
    std::env::var("ANGEL_GLM_REASONING_LOOP_GUARD")
        .ok()
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on" | "enabled"
            )
        })
        .unwrap_or(false)
}

fn glm_reasoning_loop_guard_enabled() -> bool {
    #[cfg(not(test))]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(glm_reasoning_loop_guard_from_env)
    }
    #[cfg(test)]
    glm_reasoning_loop_guard_from_env()
}

/// Universal streaming verbatim repetition-loop guard for non-GLM reasoning
/// models (default ON; `ANGEL_REASONING_LOOP_GUARD=0` disables). Only trips
/// after 16 KiB of pure reasoning when an 80-byte non-whitespace slice repeats
/// >= 6 times in the trailing 8 KiB, so genuine derivations never false-positive.
fn universal_reasoning_loop_guard_enabled() -> bool {
    std::env::var("ANGEL_REASONING_LOOP_GUARD")
        .ok()
        .map(|v| {
            !matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off" | "disabled"
            )
        })
        .unwrap_or(true)
}

/// Streaming pure-reasoning abort ceiling (seconds) for Qwen4 at `low` or
/// `none` effort when zero content and zero tool calls have been emitted.
/// Prevents 5–10 minute `<think>` spirals on local vLLM serves while never
/// throttling explicit `high` / `xhigh` thinking runs.
/// Override via `ANGEL_QWEN4_THINK_ABORT_SECS` (`0` disables).
fn qwen4_low_effort_think_abort_secs(is_hop1: bool, body: &serde_json::Value) -> u64 {
    let effort = body
        .get("reasoning_effort")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase());
    let is_low_or_none = matches!(effort.as_deref(), Some("low") | Some("none") | Some("off"));
    if !is_low_or_none {
        return 0;
    }
    if let Ok(raw) = std::env::var("ANGEL_QWEN4_THINK_ABORT_SECS")
        && let Ok(secs) = raw.trim().parse::<u64>()
    {
        return secs;
    }
    if is_hop1 { 75 } else { 90 }
}

/// Maximum `reasoning_content` bytes replayed into subsequent turns for Qwen4.
/// Defaults to `4096` bytes (bounded replay): keeps focused multi-turn debugging
/// memory across hops (preventing amnesia/hop-thrashing on hard tasks) while
/// still omitting bloated `> 4 KiB` `<think>` spirals so follow-up hops do not
/// imitate runaway reasoning length. Set `ANGEL_QWEN4_REPLAY_REASONING_MAX_BYTES=0`
/// to disable replay completely.
fn qwen4_replay_reasoning_max_bytes() -> usize {
    std::env::var("ANGEL_QWEN4_REPLAY_REASONING_MAX_BYTES")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(4_096)
}

/// Detect verbatim repetition spirals inside streaming `reasoning_content`.
/// Only inspects the trailing 8 KiB once reasoning reaches 16 KiB; triggers
/// only when a non-trivial 80-byte slice repeats >= 6 times in that window so
/// genuine mathematical derivations never false-positive.
pub(crate) fn detect_reasoning_repetition_loop(reasoning: &str) -> bool {
    if reasoning.len() < 16_384 {
        return false;
    }
    let mut start = reasoning.len().saturating_sub(8_192);
    while start < reasoning.len() && !reasoning.is_char_boundary(start) {
        start += 1;
    }
    let tail = &reasoning[start..];
    if tail.len() < 1_024 {
        return false;
    }
    let mut probe_start = tail.len().saturating_sub(1_536);
    while probe_start < tail.len() && !tail.is_char_boundary(probe_start) {
        probe_start += 1;
    }
    let mut offset = probe_start;
    while offset + 96 <= tail.len() {
        let mut end = offset + 80;
        while end < tail.len() && !tail.is_char_boundary(end) {
            end += 1;
        }
        let needle = &tail[offset..end];
        let non_ws = needle.bytes().filter(|b| !b.is_ascii_whitespace()).count();
        if non_ws >= 48 && tail.matches(needle).count() >= 6 {
            return true;
        }
        offset += 96;
        while offset < tail.len() && !tail.is_char_boundary(offset) {
            offset += 1;
        }
    }
    false
}

fn glm_runaway_retry_count(body: &serde_json::Value) -> usize {
    body.get("messages")
        .and_then(|m| m.as_array())
        .map(|ms| {
            ms.iter()
                .filter(|m| {
                    m.get("content")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| s.contains(GLM_RUNAWAY_CUE_MARKER))
                })
                .count()
        })
        .unwrap_or(0)
}

fn runaway_retry_effort<'a>(
    model_l: &str,
    effort: Option<&'a str>,
    attempt: usize,
) -> Option<&'a str> {
    if is_qwen4_model(model_l) {
        if attempt >= 2 {
            // Qwen4 supports `none` (mapped to template `off`) — stepping down
            // on retry 2/2 guarantees a wedged `<think>` spiral breaks out and
            // emits a concrete tool call immediately.
            Some("none")
        } else {
            effort
        }
    } else if model_l.contains("glm") {
        glm_runaway_retry_effort(effort, attempt)
    } else {
        effort
    }
}

fn glm_runaway_retry_effort(effort: Option<&str>, attempt: usize) -> Option<&str> {
    if attempt >= 2 {
        if effort.is_some_and(|e| e.trim().eq_ignore_ascii_case("none")) {
            effort
        } else {
            Some("low")
        }
    } else {
        effort
    }
}

fn glm_think_abort_budget_secs(base: u64, runaway_retries: usize) -> u64 {
    if base == 0 {
        0
    } else if runaway_retries == 0 {
        base
    } else if runaway_retries == 1 {
        base.min(90)
    } else {
        // Retry 2/2 runs at `reasoning_effort = "low"` with `require_tool = true`;
        // keep a firm ceiling so a wedged stream can never burn 10-19 minutes.
        base.max(180)
    }
}

fn append_glm_runaway_cue(body: &mut serde_json::Value, attempt: usize, require_tool: bool) {
    if require_tool {
        body["tool_choice"] = serde_json::json!("required");
    }
    let cue = if attempt >= 2 {
        format!(
            "{GLM_RUNAWAY_CUE_MARKER} STOP planning in internal reasoning immediately. Issue one concrete tool call right now (read a file, run a short command, or write code) with minimal reasoning."
        )
    } else {
        format!(
            "{GLM_RUNAWAY_CUE_MARKER} Your previous attempt spent too long in internal reasoning without issuing a tool call or response. Do not plan further in your head—immediately issue your next concrete tool call (inspect workspace files, run a quick check, or write/patch code), or provide your concise final response if all work and verification are complete."
        )
    };
    if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
        // Avoid emitting consecutive `role: "user"` messages which strict
        // alternating-role chat templates reject with HTTP 400.
        if let Some(last) = messages.last_mut()
            && last.get("role").and_then(|r| r.as_str()) == Some("user")
            && let Some(prev) = last.get("content").and_then(|c| c.as_str())
        {
            let merged = format!("{prev}\n\n{cue}");
            last["content"] = serde_json::json!(merged);
        } else {
            messages.push(serde_json::json!({
                "role": "user",
                "content": cue
            }));
        }
    }
}

/// An exact GLM family id (`glm-5.4`) or one of its variants (`glm-5.4-*`).
fn is_glm_family(model: &[u8], family: &[u8]) -> bool {
    model.eq_ignore_ascii_case(family)
        || (model.len() > family.len()
            && model[..family.len()].eq_ignore_ascii_case(family)
            && model[family.len()] == b'-')
}

/// GLM-5.3 and GLM-5.3-Flash reject `thinking.type: "disabled"`. Depth is
/// `reasoning_effort` (`low` / `high` / `max`) with thinking left enabled.
/// GLM-5.4 takes `disabled` but does not honor it as off: z.ai converts it to
/// lightweight thinking, and a request that asked for none still came back
/// with reasoning tokens (coding endpoint, 2026-11-23). It is locked the same
/// way for that reason. Its effort field rejected nothing we sent, and z.ai
/// says a value it does not know falls back to the default `max`, so only the
/// ladder's rungs go out. Locked is not "always thinks": at any rung 5.4
/// decides per request whether to reason at all. A one-call probe at `high`
/// drew no reasoning in 2 of 3 tries (2026-11-23); glm-5.3 reasoned each time.
fn glm_thinking_locked_on(model: &str) -> bool {
    let m = model.trim().as_bytes();
    is_glm_family(m, b"glm-5.3") || is_glm_family(m, b"glm-5.4")
}

/// Public policy hook: true when the seat's provider bills reasoning tokens on
/// every request regardless of the operator's wishes (GLM-5.3 / GLM-5.3-Flash
/// reject `thinking.type: "disabled"`; GLM-5.4 accepts it and thinks anyway).
/// The turn loop uses this to default adaptive reasoning ON for those seats —
/// flat full effort is a thinking tax.
pub fn glm_thinking_locked_for_club(model: &str) -> bool {
    glm_thinking_locked_on(model)
}

fn glm_thinking_is_flash(model: &str) -> bool {
    model
        .as_bytes()
        .windows(13)
        .any(|window| window.eq_ignore_ascii_case(b"glm-5.3-flash"))
}

/// Idle `reasoning_effort` for models that cannot disable thinking. GLM-5.3
/// and GLM-5.4 idle on the closest-to-off rung (`low`; on 5.4 it measured
/// zero reasoning tokens on both probe prompts, where `medium` and an unset
/// field both thought). GLM-5.3-Flash idles on `auto`:
/// the field is omitted and z.ai's own adaptive default applies — exactly what
/// opencode sends, and the reason it solved the 2026-09-05 arena tasks 2×
/// faster with the same model (angelX's former Flash idle of `high` made every
/// hop, even a 95-byte `read_file` call, think at full depth: 2–7× the
/// reasoning tokens, ~20 s per hop). `ANGEL_GLM_FLASH_IDLE_EFFORT`
/// (`auto` | `low` | `high` | `max`) pins it.
fn glm_locked_idle_effort(model: &str) -> Option<&'static str> {
    if glm_thinking_is_flash(model) {
        glm_flash_idle_effort_from_env()
    } else {
        Some("low")
    }
}

/// GLM-5.3-Flash idle rung. Default `low`, measured 2026-09-06 in the harness
/// arena (6 tasks × 2 interleaved rounds vs opencode on the same endpoint):
/// `auto` (field omitted) solved 12/12 at a 64 s median with 15.4 k reasoning
/// tokens; `low` held for the whole turn solved 11/11 at a 28 s median with
/// 0.7 k reasoning tokens, faster than opencode in 9 of 11 head-to-heads.
/// `ANGEL_GLM_FLASH_IDLE_EFFORT=auto` restores the omitted field; `high` /
/// `max` pin deeper rungs. One rung per turn: z.ai keys its prefix cache on
/// the effort value, so the rung must not move between hops.
fn glm_flash_idle_effort_from_env() -> Option<&'static str> {
    match std::env::var("ANGEL_GLM_FLASH_IDLE_EFFORT")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("auto") | Some("omit") | Some("none") => None,
        Some("high") => Some("high"),
        Some("max") => Some("max"),
        _ => Some("low"),
    }
}

/// Peer clubs (Grok) share the same TTL contract as the HTTP effort snapshot.
pub(crate) const EFFORT_ENV_TTL_FOR_PEERS: Duration = EFFORT_ENV_TTL;

/// Combined draw/request snapshot of every fact `reasoning_effort` /
/// `reasoning_levels` / body-build consult. Gate-reason strings are preserved
/// verbatim so effort gates keep speaking the same words.
#[derive(Clone, Debug)]
struct EffortSnapshot {
    dialect: ReasoningDialect,
    gate_reason: Option<String>,
    override_effort: Option<String>,
    env_effort: Option<String>,
}

/// Master switch for the revision-keyed effort snapshot. Default on; `0` /
/// `false` / `off` / `no` restore the historical per-call lock+env path.
fn effort_snapshot_enabled() -> bool {
    effort_snapshot_enabled_for_peers()
}

/// Shared with peer clubs (Grok) so one env knob arms every effort snapshot.
pub(crate) fn effort_snapshot_enabled_for_peers() -> bool {
    #[cfg(not(test))]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(effort_snapshot_enabled_from_env)
    }
    #[cfg(test)]
    effort_snapshot_enabled_from_env()
}

fn effort_snapshot_enabled_from_env() -> bool {
    !matches!(
        std::env::var("ANGEL_EFFORT_SNAPSHOT")
            .ok()
            .as_deref()
            .map(str::trim)
            .map(|v| v.to_ascii_lowercase())
            .as_deref(),
        Some("0" | "false" | "off" | "no")
    )
}

impl HttpClub {
    /// Precomputed at construction (see [`env_prefix_for`]) — name and base URL
    /// are immutable for the life of the club.
    fn env_prefix(&self) -> &str {
        &self.env_prefix
    }

    /// The env-configured effort: the per-club name wins over the global,
    /// trimmed, empty filtered out. Seed-once process cache — the draw path
    /// and (when the snapshot is armed) body-build no longer getenv these
    /// knobs until [`resync_reasoning_effort_env_from_env`]. Precedence is
    /// unchanged, so the wire still carries the same effort once a name is
    /// seeded.
    fn effort_env_read(&self) -> Option<String> {
        reasoning_env_var(&self.effort_env_name)
            // A DeepSeek seat's env prefix is its model id (DEEPSEEK_FLASH,
            // DEEPSEEK_V4_PRO); the documented provider-wide knob sits between
            // that and the global one.
            .or_else(|| {
                (self.provider_contract == Some(ProviderContract::DeepSeek))
                    .then(|| reasoning_env_var("ANGEL_DEEPSEEK_REASONING_EFFORT"))
                    .flatten()
            })
            // The Anthropic seat's documented knob is `ANGEL_ANTHROPIC_EFFORT`.
            .or_else(|| {
                (self.provider_contract == Some(ProviderContract::Anthropic))
                    .then(|| reasoning_env_var("ANGEL_ANTHROPIC_EFFORT"))
                    .flatten()
            })
            .or_else(|| reasoning_env_var("ANGEL_REASONING_EFFORT"))
            .map(|effort| effort.trim().to_string())
            .filter(|effort| !effort.is_empty())
            .or_else(|| {
                model_defaults::entry(&self.model_identity().unwrap_or_default())
                    .and_then(|e| e.default_effort)
            })
            .or_else(|| {
                (self.provider_contract == Some(ProviderContract::Anthropic))
                    .then(|| anthropic_messages::DEFAULT_EFFORT.to_string())
            })
    }

    fn glm_flash_idle_effort(&self) -> Option<String> {
        let model = self
            .model
            .lock()
            .ok()
            .and_then(|g| g.as_ref().filter(|id| !id.trim().is_empty()).cloned())
            .unwrap_or_default();
        if glm_thinking_is_flash(&model) {
            glm_locked_idle_effort(&model).map(str::to_string)
        } else {
            None
        }
    }

    /// Resolve this club's effort dialect without consulting the snapshot
    /// cache. Used by [`Self::effort_snapshot_build`] and when the snapshot is
    /// disarmed.
    fn resolve_reasoning_dialect(&self) -> ReasoningDialect {
        if let Some(value) = reasoning_env_var(&self.dialect_env_name) {
            match value.trim().to_ascii_lowercase().as_str() {
                "glm" | "thinking" => return ReasoningDialect::GlmThinking,
                "qwen" | "enable-thinking" | "enable_thinking" => {
                    return ReasoningDialect::QwenEnableThinking;
                }
                "openai" | "effort" => return ReasoningDialect::OpenAiEffort,
                "" => {}
                other => eprintln!(
                    "[club:{}] unknown reasoning dialect '{other}' — using the openai spelling \
                     (valid: openai, glm, qwen)",
                    self.name
                ),
            }
        }
        let base = self.base_url_lc.as_str();
        // OpenRouter fronts many models but takes the OpenAI spelling for all.
        if base.contains("openrouter.ai") {
            return ReasoningDialect::OpenAiEffort;
        }
        let model = self.model_id_cached().unwrap_or_default().to_ascii_lowercase();
        if base.contains("z.ai") || base.contains("bigmodel.cn") || model.starts_with("glm") {
            return ReasoningDialect::GlmThinking;
        }
        if model.contains("qwen3") || is_treebeard_model(&model) {
            return ReasoningDialect::QwenEnableThinking;
        }
        ReasoningDialect::OpenAiEffort
    }

    /// Resolve this club's effort dialect: an explicit
    /// `ANGEL_<CLUB>_REASONING_DIALECT` (`openai`|`glm`|`qwen`) wins; otherwise
    /// the base URL / model name select the known dialects, defaulting to the
    /// OpenAI spelling. A resolved GLM/Qwen dialect is itself capability truth:
    /// those backends think, whatever the name-substring heuristic guessed — so
    /// dialect-known clubs bypass the `supports_reasoning` suppression gate.
    /// When the effort snapshot is armed, returns the revision-keyed cache.
    pub(crate) fn reasoning_dialect(&self) -> ReasoningDialect {
        if effort_snapshot_enabled() {
            self.effort_snapshot_load().dialect
        } else {
            self.resolve_reasoning_dialect()
        }
    }

    /// Build a fresh effort snapshot from live locks/env (no cache consult).
    fn effort_snapshot_build(&self) -> EffortSnapshot {
        let dialect = self.resolve_reasoning_dialect();
        EffortSnapshot {
            dialect,
            gate_reason: self.reasoning_gate_reason(dialect),
            override_effort: self.effort_override.lock().ok().and_then(|g| g.clone()),
            env_effort: self.effort_env_read(),
        }
    }

    /// Revision+TTL effort snapshot. Invalidates immediately when
    /// `route_state_revision` bumps (THINK override, rejection learn, model
    /// swap) or [`reasoning_env_generation`] bumps (formation pin resync).
    /// After [`EFFORT_ENV_TTL`] the snapshot rebuilds from the env cache.
    fn effort_snapshot_load(&self) -> EffortSnapshot {
        // A request's calibration generation can differ from the draw cache.
        if model_defaults::request_is_pinned() {
            return self.effort_snapshot_build();
        }
        let rev = self.route_state_revision();
        let env_gen = reasoning_env_generation();
        let Ok(mut g) = self.effort_snapshot.lock() else {
            return self.effort_snapshot_build();
        };
        if let Some((cached_rev, cached_gen, at, snap)) = g.as_ref()
            && *cached_rev == rev
            && *cached_gen == env_gen
            && (self.now)().saturating_duration_since(*at) < EFFORT_ENV_TTL
        {
            return snap.clone();
        }
        let snap = self.effort_snapshot_build();
        *g = Some((rev, env_gen, (self.now)(), snap.clone()));
        snap
    }

    fn output_budget_policy(&self) -> (OutputBudgetPolicy, Option<String>) {
        // Seed-once process cache — hop start no longer getenv's these knobs.
        if let Some(tokens) = max_tokens_env(&self.max_tokens_env_name) {
            return (
                OutputBudgetPolicy::Explicit {
                    tokens,
                    source: OutputBudgetSource::PerClubEnv,
                },
                Some(self.max_tokens_env_name.clone()),
            );
        }
        if let Some(tokens) = max_tokens_env("ANGEL_CLUB_MAX_TOKENS") {
            return (
                OutputBudgetPolicy::Explicit {
                    tokens,
                    source: OutputBudgetSource::GlobalEnv,
                },
                Some("ANGEL_CLUB_MAX_TOKENS".to_string()),
            );
        }
        // DeepSeek's API defaults to 64K output in thinking mode (128K at
        // `max`), below what its model cards recommend for agent work (V4.1:
        // at least 256K). Its own harness always sends 256,000.
        let model_l = self
            .model
            .lock()
            .ok()
            .and_then(|model| model.as_ref().map(|id| id.to_ascii_lowercase()))
            .unwrap_or_default();
        if self.is_deepseek_v4_provider_route(&model_l) {
            return (
                OutputBudgetPolicy::Explicit {
                    tokens: DEEPSEEK_MODEL_CARD_MAX_TOKENS,
                    source: OutputBudgetSource::ModelCard,
                },
                Some("DeepSeek model card".to_string()),
            );
        }
        // The Messages API requires `max_tokens`; the seat sends a fixed cap
        // unless `ANGEL_ANTHROPIC_MAX_TOKENS` names one.
        if self.provider_contract == Some(ProviderContract::Anthropic) {
            return (
                OutputBudgetPolicy::Explicit {
                    tokens: anthropic_messages::DEFAULT_MAX_TOKENS,
                    source: OutputBudgetSource::ModelCard,
                },
                Some("Anthropic Messages default".to_string()),
            );
        }
        if glm_thinking_locked_on(&model_l) && self.official_glm_host() {
            return (
                OutputBudgetPolicy::Explicit {
                    tokens: GLM_MODEL_CARD_MAX_TOKENS,
                    source: OutputBudgetSource::ModelCard,
                },
                Some("GLM model card".to_string()),
            );
        }
        (OutputBudgetPolicy::ProviderNative, None)
    }

    fn truncation_policy(&self, sent: Option<u64>) -> OutputBudgetPolicy {
        let Some(tokens) = sent.and_then(|tokens| u32::try_from(tokens).ok()) else {
            return OutputBudgetPolicy::ProviderNative;
        };
        let source = match self.output_budget_policy().0 {
            OutputBudgetPolicy::Explicit { source, .. } => source,
            _ => OutputBudgetSource::PerClubEnv,
        };
        OutputBudgetPolicy::Explicit { tokens, source }
    }

    pub fn new(
        name: impl Into<String>,
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: Option<String>,
    ) -> Self {
        let base_url = base_url.into();
        let mut policy = HttpPolicy::from_env();
        // A LAN/tailnet host that SYN-blackholes (crashed box) would hold each
        // attempt the full WAN-sized connect window, and that unit multiplies
        // through retries and the failover chain. Private hosts answer in
        // milliseconds when up — fail fast unless the operator pinned a timeout.
        if std::env::var_os("ANGEL_HTTP_CONNECT_TIMEOUT").is_none() && is_private_host(&base_url) {
            policy.connect_timeout = Duration::from_secs(3);
        }
        let agent = ureq::AgentBuilder::new()
            // Provider requests carry bearer credentials. Never replay them to
            // a redirect target; endpoint changes must be explicit config.
            .redirects(0)
            .timeout_connect(policy.connect_timeout)
            .timeout_write(policy.write_timeout)
            // Preserve a full local swarm wave across stages instead of making
            // 64+ agents reconnect; WAN links retain a smaller pool.
            .max_idle_connections_per_host(idle_connections_per_host(&base_url))
            .user_agent(concat!("angelX-cockpit/", env!("CARGO_PKG_VERSION")))
            .build();
        let model = model.into();
        let model = (!model.trim().is_empty()).then(|| model.trim().to_string());
        let name = name.into();
        let env_prefix = env_prefix_for(&name, &base_url);
        let local_reasoning_profile =
            local_deepseek::ReasoningProfile::from_env(&env_prefix, &base_url, model.as_deref());
        let base_url_lc = base_url.to_ascii_lowercase();
        Self {
            effort_env_name: format!("ANGEL_{env_prefix}_REASONING_EFFORT"),
            dialect_env_name: format!("ANGEL_{env_prefix}_REASONING_DIALECT"),
            local_reasoning_profile,
            max_tokens_env_name: format!("ANGEL_{env_prefix}_MAX_TOKENS"),
            prompt_cache_pin_env: format!("ANGEL_{env_prefix}_PROMPT_CACHE"),
            stream_usage_pin_env: format!("ANGEL_{env_prefix}_STREAM_USAGE"),
            default_prompt_cache_key: synth_prompt_cache_key(&name),
            base_url_lc,
            env_prefix,
            name,
            base_url,
            model: Mutex::new(model),
            model_probe: Mutex::new(()),
            local_mode: None,
            cli_model: false,
            api_key,
            token_provider: None,
            agent,
            policy,
            rate_limit: Mutex::new(None),
            metadata: Mutex::new(None),
            metadata_probe: Mutex::new(()),
            early_probe: Mutex::new(None),
            effort_override: Mutex::new(None),
            now: Arc::new(Instant::now),
            effort_snapshot: Mutex::new(None),
            usage: UsageCell::default(),
            accounting: super::AccountingCell::default(),
            cache_usage: CacheUsageCell::default(),
            truncation: Mutex::new(TruncationUsage::default()),
            reasoning_rejected: Mutex::new(None),
            images_rejected: Mutex::new(None),
            tool_images_in_user: AtomicBool::new(false),
            learned_output_budget: AtomicU64::new(0),
            reservation_output_cap: AtomicU64::new(0),
            route_state_revision: AtomicU64::new(0),
            effort_gate: Mutex::new(EffortGateUsage::default()),
            keep_truncated: false,
            pxpipe_candidate: false,
            caveman_candidate: false,
            follow_backend: false,
            quota_gate: Mutex::new(None),
            provision_directive: Mutex::new(None),
            provider_contract: None,
            messages_flavor: None,
            anthropic_workspace: None,
            gemini_signatures: None,
            cumulative_tool_args: false,
        }
    }

    /// Bind provider controls independently from the displayed catalog model.
    pub(crate) fn with_cli_model(mut self) -> Self {
        self.cli_model = true;
        self
    }

    /// Called during construction, before any effort or usage cache is read.
    pub(crate) fn with_env_namespace(mut self, namespace: &str) -> Self {
        let prefix = env_prefix_for(namespace, "");
        self.effort_env_name = format!("ANGEL_{prefix}_REASONING_EFFORT");
        self.dialect_env_name = format!("ANGEL_{prefix}_REASONING_DIALECT");
        self.max_tokens_env_name = format!("ANGEL_{prefix}_MAX_TOKENS");
        self.prompt_cache_pin_env = format!("ANGEL_{prefix}_PROMPT_CACHE");
        self.stream_usage_pin_env = format!("ANGEL_{prefix}_STREAM_USAGE");
        self.local_reasoning_profile = local_deepseek::ReasoningProfile::from_env(
            &prefix,
            &self.base_url,
            self.model
                .lock()
                .ok()
                .and_then(|model| model.clone())
                .as_deref(),
        );
        self.env_prefix = prefix;
        self
    }

    /// Declare the provider contract this seat was *configured* for. Only the
    /// seat constructors that read the provider's own namespace call this, so a
    /// forwarder/gateway URL set by the operator keeps the provider's contract
    /// while a club that merely reuses a provider id or name does not.
    pub(crate) fn with_provider_contract(mut self, contract: ProviderContract) -> Self {
        self.provider_contract = Some(contract);
        self
    }

    /// Keep each tool call's Gemini `thought_signature` and send it back with
    /// that call (Gemini 3+ rejects a replayed call without one). The same
    /// OpenAI-compat stream resends `function.arguments` as a growing
    /// snapshot, so tool-call assembly folds those instead of concatenating
    /// them (`{"path":` + `{"path":"MORNING.md"}` is not valid JSON).
    pub(crate) fn with_gemini_thought_signatures(mut self) -> Self {
        self.gemini_signatures = Some(Mutex::new(GeminiSignatures::default()));
        self.cumulative_tool_args = true;
        self
    }

    pub(crate) fn remember_gemini_signatures(&self, extras: Vec<(String, serde_json::Value)>) {
        if extras.is_empty() {
            return;
        }
        if let Some(store) = &self.gemini_signatures {
            let mut store = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            for (id, extra) in extras {
                store.remember(id, extra);
            }
        }
    }

    /// Speak DeepSeek's Messages API: the Chat body this seat builds is
    /// translated on the way out, and each reply back (`deepseek_messages`).
    pub(crate) fn with_deepseek_messages(mut self) -> Self {
        self.messages_flavor = Some(deepseek_messages::Flavor::DeepSeek);
        self
    }

    /// Speak the first-party Anthropic Messages API the same way, under its
    /// own rules (`anthropic_messages`), optionally inside one workspace.
    pub(crate) fn with_anthropic_messages(mut self, workspace: Option<String>) -> Self {
        self.messages_flavor = Some(deepseek_messages::Flavor::Anthropic);
        self.anthropic_workspace = workspace;
        self
    }

    /// Attach a first-class rotating Bearer provider (OAuth access tokens).
    /// The provider is called on every request so silent refresh stays live.
    pub fn with_token_provider(mut self, provider: HttpTokenProvider) -> Self {
        self.token_provider = Some(provider);
        self
    }

    /// Resolve the Authorization Bearer value for this request.
    fn bearer_token(&self) -> Result<Option<String>, String> {
        if let Some(provider) = &self.token_provider {
            return Ok(Some(provider()?));
        }
        Ok(self.api_key.clone())
    }

    /// Follow the backend's live model id (see the `follow_backend` field). For
    /// fleet endpoints where the operator swaps checkpoints freely; never for
    /// env-pinned models or multi-model cloud catalogs.
    pub fn follow_backend(mut self) -> Self {
        self.follow_backend = true;
        self
    }

    /// Tune a metered SOTA link for the mixture-of-agents path: tolerate output
    /// truncation (keep the partial prose draft rather than fail closed). Output
    /// length remains provider-native unless an operator explicitly sets
    /// `ANGEL_{CLUB}_MAX_TOKENS` / `ANGEL_CLUB_MAX_TOKENS`.
    pub fn sota_tuned(mut self) -> Self {
        self.keep_truncated = true;
        self.pxpipe_candidate = true;
        self.caveman_candidate = true;
        self
    }

    fn accounting_observation(
        &self,
        usage: super::usage::ReportedUsage,
    ) -> super::UsageObservation {
        super::UsageObservation {
            raw: [
                usage.input,
                usage.output,
                usage.reasoning,
                usage.cache_read,
                usage.cache_write,
            ],
            paths: usage.paths,
            // Direct xAI Chat Completions is an explicit exception to the
            // inclusive completion convention: total = prompt + completion +
            // reasoning. Confirmed by real RIPEMD Grok receipts and xAI's REST
            // reference. Do not extend this to proxies based on model names.
            contract: if usage.paths[0] == Some("prompt_tokens")
                && usage.paths[1] == Some("completion_tokens")
            {
                super::UsageContract {
                    cache: super::CacheConvention::Included,
                    reasoning: if url::Url::parse(&self.base_url).is_ok_and(|url| {
                        url.scheme() == "https" && url.host_str() == Some("api.x.ai")
                    }) {
                        super::ReasoningConvention::Separate
                    } else {
                        super::ReasoningConvention::Included
                    },
                }
            } else {
                accounting_contract_for_url(&self.base_url)
            },
        }
    }

    pub(crate) fn record_usage_json(&self, v: &serde_json::Value) {
        let Some(usage) = v.get("usage") else {
            return;
        };
        self.record_usage_value(usage);
    }

    fn record_usage_value(&self, value: &serde_json::Value) {
        if let Some(usage) = super::usage::parse_http_usage(value) {
            self.record_usage_observation(usage);
        }
    }

    fn record_usage_observation(&self, usage: super::usage::ReportedUsage) {
        if let Some(tokens) = usage.cache_read {
            self.cache_usage.add_read(tokens);
        }
        if let Some(tokens) = usage.cache_write {
            self.cache_usage.add_write(tokens);
        }
        // A valid zero is an observation. Partial-field availability remains
        // explicit in the parser; the legacy meter stores observed totals.
        if usage.has_tokens() {
            let generation = self
                .accounting_observation(usage)
                .generation_output()
                .unwrap_or_else(|| usage.output.unwrap_or(0));
            self.usage.record_turn(
                usage.input.unwrap_or(0),
                generation,
                usage.reasoning.unwrap_or(0),
            );
        }
    }

    fn record_retained_truncation(&self) {
        if let Ok(mut stats) = self.truncation.lock() {
            stats.episodes = stats.episodes.saturating_add(1);
            stats.retained_partials = stats.retained_partials.saturating_add(1);
        }
    }

    fn record_truncation(&self, retries: usize, recovered: bool) {
        if let Ok(mut stats) = self.truncation.lock() {
            stats.episodes = stats.episodes.saturating_add(1);
            stats.retries = stats.retries.saturating_add(retries as u64);
            if recovered {
                stats.recoveries = stats.recoveries.saturating_add(1);
            } else {
                stats.failures = stats.failures.saturating_add(1);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn stage_inferred_output_budget_for_test(&self, tokens: u32) {
        *self.provision_directive.lock().unwrap() = Some(ProvisionDirective {
            max_tokens: Some(tokens),
            ..ProvisionDirective::default()
        });
    }

    /// Remember the output budget a truncation recovery succeeded at, so the
    /// next turn starts there instead of re-running a doomed capped ask. Keeps
    /// the maximum: a bigger successful ask supersedes a smaller one.
    pub(crate) fn learn_output_budget(&self, tokens: u64) {
        let mut current = self.learned_output_budget.load(Ordering::Relaxed);
        while tokens > current {
            match self.learned_output_budget.compare_exchange(
                current,
                tokens,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    eprintln!(
                        "[club:{}] learned output budget: {} tokens",
                        self.name, tokens
                    );
                    return;
                }
                Err(observed) => current = observed,
            }
        }
    }

    /// Learned defaults can grow; an operator ceiling always takes precedence.
    /// Provider-native requests remain uncapped.
    fn apply_learned_output_budget(
        &self,
        body: &mut serde_json::Value,
        budget: RequestOutputBudget,
    ) {
        match budget {
            RequestOutputBudget::OperatorLimit(tokens) => {
                body["max_tokens"] = serde_json::json!(tokens);
                return;
            }
            RequestOutputBudget::ProviderNative => return,
            RequestOutputBudget::InferredDefault(_) => {}
        }
        let learned = self.learned_output_budget.load(Ordering::Relaxed);
        if learned == 0 {
            return;
        }
        if let Some(current) = body.get("max_tokens").and_then(|v| v.as_u64())
            && learned > current
        {
            body["max_tokens"] = serde_json::json!(learned);
        }
    }

    /// Record a gateway reservation refusal against the output limit just
    /// sent. With the gateway's amounts in hand the next ask is scaled so
    /// the request's hold fits the credit left; without them it is halved.
    /// Never below the floor: the output limit is the small term of a
    /// reservation, and a limit that cuts replies mid tool call costs more
    /// than it frees. The conversation is the turn's to shrink, not the
    /// seat's. Keeps the minimum: credit only falls. Returns the new limit
    /// when this refusal lowered it, so the caller can tell a request that
    /// will go out changed from one that would go out the same.
    fn note_reservation_refusal(
        &self,
        sent_max_tokens: Option<u64>,
        refusal: Option<&ReservationRefusal>,
    ) -> Option<u64> {
        let floor = reservation_output_floor();
        let sent = sent_max_tokens.filter(|sent| *sent > floor)?;
        let stepped = match refusal {
            Some(refusal) => refusal.output_limit(sent, floor),
            None => (sent / 2).max(floor),
        };
        if stepped >= sent {
            return None;
        }
        let mut current = self.reservation_output_cap.load(Ordering::Relaxed);
        loop {
            let next = if current == 0 {
                stepped
            } else {
                current.min(stepped)
            };
            if next == current {
                // Already at or under this: the request just refused went
                // out with a limit above the ceiling only if it never took
                // it, and then the next one does.
                return (sent > next).then_some(next);
            }
            match self.reservation_output_cap.compare_exchange(
                current,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    let amounts = refusal.map_or_else(String::new, |refusal| {
                        format!(
                            " (the request needed {:.4} held, {:.4} available)",
                            refusal.required, refusal.available
                        )
                    });
                    eprintln!(
                        "[club:{}] gateway reservation refused a {sent}-token output limit{amounts}; \
                         lowering the limit to {next} for the resend",
                        self.name
                    );
                    return Some(next);
                }
                Err(observed) => current = observed,
            }
        }
    }

    /// Clamp the body's output limit to the reservation ceiling. A limit the
    /// request states is lowered under the name it was stated with (a second
    /// limit field is a rejected body). A request that states none gets
    /// `max_tokens`: the ceiling was learned from a limit that went out on
    /// the wire, so the wire's own default is what has to come down.
    fn apply_reservation_cap(&self, body: &mut serde_json::Value) {
        let cap = self.reservation_output_cap.load(Ordering::Relaxed);
        if cap == 0 {
            return;
        }
        let mut stated = false;
        for key in ["max_tokens", "max_completion_tokens", "max_output_tokens"] {
            if let Some(current) = body.get(key).and_then(|v| v.as_u64()) {
                stated = true;
                if current > cap {
                    body[key] = serde_json::json!(cap);
                }
            }
        }
        if !stated {
            body["max_tokens"] = serde_json::json!(cap);
        }
    }

    pub(super) fn with_local_catalog(
        mut self,
        model: Option<&str>,
        catalog: Arc<LocalCatalog>,
    ) -> Self {
        let slot = model.and_then(|id| catalog.slots.get(id).copied());
        self.local_mode = Some((slot, catalog));
        self
    }

    fn local_catalog_entry(&self) -> Option<&LocalCatalogEntry> {
        let (slot, catalog) = self.local_mode.as_ref()?;
        catalog.entry((*slot)?)
    }

    /// Quick readiness probe: `GET {base_url}/models` returns 200 once the model
    /// is loaded. (llama.cpp answers 503 "Loading model" while warming up.) Sends the
    /// key in case the server protects /models too. Uses a short fixed timeout so
    /// a probe never hangs the UI, regardless of the (longer) chat read timeout.
    pub fn is_ready(&self) -> bool {
        let url = format!("{}/models", self.base_url.trim_end_matches('/'));
        let mut req = self.agent.get(&url).timeout(Duration::from_secs(2));
        let Ok(Some(key)) = self.bearer_token() else {
            // Unauthenticated probe is still valid for open local endpoints;
            // OAuth provider failure means the seat is not ready.
            if self.token_provider.is_some() {
                return false;
            }
            let Ok(resp) = req.call() else {
                return false;
            };
            if let Ok(v) = resp.into_json::<serde_json::Value>() {
                self.remember_reported_model(&v);
            }
            return true;
        };
        req = req.set("Authorization", &format!("Bearer {key}"));
        let Ok(resp) = req.call() else {
            return false;
        };
        if let Ok(v) = resp.into_json::<serde_json::Value>() {
            self.remember_reported_model(&v);
        }
        true
    }

    /// GET a JSON document from this club's backend with the short readiness
    /// timeout (never the long chat read timeout), carrying the API key. `None`
    /// on any transport/parse failure — callers treat that as "unknown".
    fn get_json(&self, url: &str) -> Option<serde_json::Value> {
        let mut req = self.agent.get(url).timeout(Duration::from_secs(2));
        if let Ok(Some(key)) = self.bearer_token() {
            req = req.set("Authorization", &format!("Bearer {key}"));
        }
        req.call().ok()?.into_json().ok()
    }

    pub(crate) fn reported_model_id(v: &serde_json::Value) -> Option<String> {
        v.pointer("/data/0/id")
            .and_then(|x| x.as_str())
            .or_else(|| v.pointer("/models/0/name").and_then(|x| x.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    pub(crate) fn remember_reported_model(&self, v: &serde_json::Value) -> Option<String> {
        if let Some((slot, catalog)) = &self.local_mode {
            catalog.observe(v);
            if slot.is_some() {
                return self.model_id_cached();
            }
        }
        let id = Self::reported_model_id(v)?;
        let mut changed = false;
        if let Ok(mut model) = self.model.lock() {
            let current = model.as_deref().unwrap_or("").trim();
            if current.is_empty() {
                *model = Some(id.clone());
                changed = true;
            } else if self.follow_backend && current != id {
                // The rig swapped checkpoints under us — adopt the new identity
                // and drop the cached metadata (window/caps described the old
                // model; the next metadata() call re-probes).
                *model = Some(id.clone());
                changed = true;
                if let Ok(mut m) = self.metadata.lock() {
                    *m = None;
                }
            }
        }
        if changed {
            self.route_state_revision.fetch_add(1, Ordering::Relaxed);
        }
        Some(id)
    }

    /// Cached model id only; never fetches. UI, picker, and draw paths use
    /// this: the cold `/models` fetch belongs to request and probe threads,
    /// which publish through here for later readers.
    fn model_id_cached(&self) -> Option<String> {
        self.model
            .lock()
            .ok()
            .and_then(|model| model.as_ref().filter(|s| !s.trim().is_empty()).cloned())
    }

    /// Model id for a request. Env/config wins; otherwise ask the backend's
    /// `/models` endpoint and cache the first reported id.
    fn model_id(&self) -> Result<String, String> {
        if let Some(current) = self.model_id_cached() {
            return Ok(current);
        }
        // Serialize the one cold fetch on a side gate, never on `model`
        // itself: an N-way first wave still issues a single `/models`
        // request, but cache peeks (the picker, the draw path) can no
        // longer queue behind a dead backend's timeout.
        let _probe = self
            .model_probe
            .lock()
            .map_err(|_| "model id cache lock poisoned".to_string())?;
        if let Some(current) = self.model_id_cached() {
            return Ok(current);
        }
        let url = format!("{}/models", self.base_url.trim_end_matches('/'));
        let v = self.get_json(&url).ok_or_else(|| {
            format!(
                "{} did not report a model id at /models; set ANGEL_{}_MODEL",
                self.base_url,
                self.name.to_ascii_uppercase().replace('-', "_")
            )
        })?;
        let learned = Self::reported_model_id(&v).ok_or_else(|| {
            format!(
                "{} /models did not include data[0].id or models[0].name",
                self.base_url
            )
        })?;
        if let Ok(mut model) = self.model.lock()
            && model.as_ref().is_none_or(|s| s.trim().is_empty())
        {
            *model = Some(learned.clone());
        }
        Ok(learned)
    }

    /// Detect the model's real context window from the live backend. Shapes seen
    /// in the wild (validated against the live fleet):
    ///  - llama.cpp: `GET /props` → `default_generation_settings.n_ctx` (served at
    ///    the server root, not under `/v1`, so we strip a trailing `/v1` first).
    ///  - vLLM: `GET /v1/models` → `data[0].max_model_len`.
    ///  - llama.cpp `/v1/models`: `data[0].meta.n_ctx` (the *loaded* window, which
    ///    can be far below `n_ctx_train` — use the loaded one or requests overflow).
    ///
    /// `(None, …)` if none report (cloud endpoints, or a server that doesn't
    /// expose it); the second slot is the catalog's reasoning declaration when
    /// one exists (see [`catalog_capabilities`]).
    fn probe_backend_capabilities(&self, model: &str) -> (Option<usize>, Option<bool>) {
        let base = self.base_url.trim_end_matches('/');
        let root = base.strip_suffix("/v1").unwrap_or(base);
        // `/props` is llama.cpp's, so only a self-hosted server has one. A cloud
        // provider answers each probe with a 404 a round trip later, before the
        // first request (0.8 s of a DeepSeek task's 1.2 s start, measured
        // 2026-09-29); its window comes from `/models` or the static map. A
        // provider contract marks a cloud seat even behind a local forwarder.
        let mut urls = Vec::new();
        if is_private_host(base) && self.provider_contract.is_none() {
            urls.push(format!("{root}/props"));
            // When base has no /v1 suffix, root == base and the two candidate
            // URLs are identical — probing the same dead endpoint twice doubles
            // the stall.
            if root != base {
                urls.push(format!("{base}/props"));
            }
        }
        for url in urls {
            if let Some(v) = self.get_json(&url) {
                let n = v.get("n_ctx").and_then(|x| x.as_u64()).or_else(|| {
                    v.pointer("/default_generation_settings/n_ctx")
                        .and_then(|x| x.as_u64())
                });
                if let Some(n) = n
                    && n > 0
                {
                    // llama.cpp `/props` — a single-model server with no
                    // capability catalog; reasoning support stays unknown.
                    return (Some(n as usize), None);
                }
            }
        }
        if let Some(v) = self.get_json(&format!("{base}/models")) {
            return catalog_capabilities(&v, model);
        }
        (None, None)
    }

    /// Closed-weight cloud-only model families that cannot be hosted on a local
    /// llama.cpp / Ollama server even when reached through a loopback metering proxy.
    /// Open-weight families (DeepSeek-V4, GLM-5, Qwen4) are intentionally excluded
    /// so local self-hosted serves always probe live `--ctx-size`.
    fn is_cloud_only_model(model_l: &str) -> bool {
        is_grok_xhigh_model(model_l)
            || model_l.contains("claude")
            || model_l.contains("gpt-5")
            || model_l.contains("gpt-6")
            || model_l.contains("gpt-4")
            || model_l.starts_with("o1")
            || model_l.starts_with("o3")
            || model_l.starts_with("o4")
            || model_l.contains("gemini-")
    }

    /// True when `probe_metadata` can satisfy a known cloud model straight from
    /// the static capability table without blocking Hop 1 on 400–1200ms of
    /// `/props` or `/v1/models` startup round-trips. Local self-hosted servers
    /// (llama.cpp/vLLM) always probe live so custom `--ctx-size` flags are
    /// honored accurately.
    fn can_skip_blocking_cloud_metadata_probe(
        base_url: &str,
        provider_contract: Option<ProviderContract>,
        follow_backend: bool,
        model_l: &str,
    ) -> Option<(usize, bool)> {
        if follow_backend || crate::agent::harness::env_flag("ANGEL_CLOUD_METADATA_PROBE", false) {
            return None;
        }
        let (static_ctx, static_cache) = static_model_window(model_l)?;
        if static_ctx == 0 {
            return None;
        }
        if !is_private_host(base_url)
            || provider_contract.is_some()
            || Self::is_cloud_only_model(model_l)
        {
            Some((static_ctx, static_cache))
        } else {
            None
        }
    }

    /// Build the full [`Metadata`] for this club: probe the live window and
    /// capability declarations, fall back to a small static map for known cloud
    /// models. A `context_window` of `0` means genuinely unknown.
    fn probe_metadata(&self) -> Metadata {
        let model = self.model_id().unwrap_or_default();
        let model_l = model.to_ascii_lowercase();
        let (live, declared_reasoning) = if let Some((Some(_), catalog)) = &self.local_mode {
            if catalog.entries.get().is_none()
                && let Some(value) =
                    self.get_json(&format!("{}/models", self.base_url.trim_end_matches('/')))
            {
                catalog.observe(&value);
            }
            self.local_catalog_entry().map(|entry| entry.capabilities).unwrap_or_default()
        } else if let Some((static_ctx, static_cache)) = Self::can_skip_blocking_cloud_metadata_probe(
            &self.base_url,
            self.provider_contract,
            self.follow_backend,
            &model_l,
        ) {
            return Metadata {
                context_window: static_ctx,
                supports_cache: static_cache,
                supports_reasoning: folklore_reasoning(&model_l),
                supports_tools: true,
            };
        } else {
            self.probe_backend_capabilities(&model)
        };
        let (static_ctx, static_cache) = static_model_window(&model_l).unwrap_or((0, false));
        let context_window = live.unwrap_or(static_ctx);
        // A backend that answered a live window probe (llama.cpp/vLLM) does
        // automatic prefix caching; cloud models in the static map declare it.
        let supports_cache = live.is_some() || static_cache;
        Metadata {
            context_window,
            supports_cache,
            // A catalog declaration is capability truth; the name folklore can
            // only *promote* to Some(true), never manufacture a "no".
            supports_reasoning: declared_reasoning.or_else(|| folklore_reasoning(&model_l)),
            supports_tools: true,
        }
    }

    /// Local truth for "this backend has a byte-exact automatic prefix cache":
    /// cached probe metadata first, then the static cloud-model map, then the
    /// DeepSeek family whose context cache is documented always-on (hits bill
    /// at a small fraction of a miss). Pure and network-free — callable from a
    /// request builder or a per-turn mode resolution without side effects.
    pub(crate) fn backend_prompt_cache_capable(&self) -> bool {
        if let Some((meta, _)) = self.metadata.lock().ok().and_then(|g| *g)
            && meta.supports_cache
        {
            return true;
        }
        let model_l = self.model_id().unwrap_or_default().to_ascii_lowercase();
        if let Some((_, cache)) = static_model_window(&model_l)
            && cache
        {
            return true;
        }
        // Documented/measured automatic prefix caches without a static-map
        // window entry (a wrong window guess would distort context budgets;
        // capability alone is safe). DeepSeek: documented always-on context
        // cache. GLM via z.ai/bigmodel: a 2026-08-10 paired probe against the
        // coding-plan endpoint reported `cached_tokens: 1920/1946` on the
        // second identical request, OpenAI-dialect accounting, and a usage
        // frame under `stream_options.include_usage`. Grok 4.7 via xAI (probed
        // 2026-09-22) reports `prompt_tokens_details.cached_tokens` and
        // `completion_tokens_details.reasoning_tokens`, but only when
        // `stream_options.include_usage` is set — a silent stream leaves the
        // cache meter and the eval trace at zero. Match the model id, not only
        // the URL: the polyglot proxy rewrites base_url to loopback while the
        // model stays `grok-4.7`.
        let base_l = self.base_url.to_ascii_lowercase();
        model_l.contains("deepseek")
            || base_l.contains("deepseek.com")
            || model_l.contains("glm")
            || base_l.contains("z.ai")
            || base_l.contains("bigmodel")
            || model_l.contains("qwen")
            || base_l.contains("dashscope")
            || model_l.contains("kimi")
            || base_l.contains("moonshot")
            || base_l.contains("kimi.com")
            || model_l.contains("grok")
            || base_l.contains("x.ai")
    }

    /// Lazily detect and cache [`Metadata`]. Probes the backend at most once per
    /// process; a result (even an all-default one) is stored so a backend that
    /// can't report a window is never re-probed.
    fn ensure_metadata(&self) {
        // Re-probe after this TTL so a server relaunched with a different
        // `--ctx-size` is detected without restarting the cockpit. `0` = probe
        // once and never re-probe (the old behavior).
        let ttl = metadata_ttl();
        let is_fresh = || match self.metadata.lock() {
            Ok(g) => g
                .as_ref()
                .is_some_and(|(_, ts)| ttl.is_zero() || ts.elapsed() <= ttl),
            // Preserve the old poison behavior: don't perform network work when
            // the cache lock itself can no longer publish a result.
            Err(_) => true,
        };
        // Warm readers take only the short cache lock and never queue behind a
        // refresh already in progress.
        if is_fresh() {
            return;
        }
        // Serialize refreshers. The second cache check after acquiring the gate
        // lets followers consume the leader's newly published value.
        let Ok(_probe) = self.metadata_probe.lock() else {
            return;
        };
        let now = Instant::now();
        if is_fresh() {
            return;
        }
        // A probe started early (task start) is this probe: take its result,
        // waiting for it if it is still in flight, and publish it here as before.
        let early = self
            .early_probe
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        let m = early
            .and_then(|probe| probe.join().ok())
            .unwrap_or_else(|| self.probe_metadata());
        if let Ok(mut g) = self.metadata.lock() {
            let old = g.as_ref().map(|(metadata, _)| *metadata);
            match *g {
                // A re-probe that came back "unknown" during a server swap must not
                // clobber a previously-good window — keep it, and retry next call.
                Some((old, _)) if m.context_window == 0 && old.context_window > 0 => {}
                _ => {
                    *g = Some((m, now));
                    if old != Some(m) {
                        self.route_state_revision.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    /// Whether this route is a DeepSeek V4 *provider* route: an exact current
    /// family id on a seat the operator wired through the configured DeepSeek
    /// namespace (`ANGEL_DEEPSEEK_*`, including an `ANGEL_DEEPSEEK_URL`
    /// forwarder that relays the real API) or on the provider's own host.
    ///
    /// Everything else — a local/fleet serve reusing a DeepSeek id, a club
    /// wearing the name on an unrelated endpoint — is *not* the provider, so it
    /// declares no cloud capability.
    fn is_deepseek_v4_provider_route(&self, model_l: &str) -> bool {
        is_deepseek_v4_model(model_l)
            && (self.provider_contract == Some(ProviderContract::DeepSeek)
                || self.official_deepseek_host())
    }

    fn is_glm_provider_route(&self, model_l: &str) -> bool {
        matches!(model_l, "glm-5.3-flash" | "glm-5.3" | "glm-5.4" | "glm-5.2")
            && (self.provider_contract == Some(ProviderContract::Glm) || self.official_glm_host())
    }

    fn is_kimi_provider_route(&self, model_l: &str) -> bool {
        is_kimi_k3_model(model_l)
            && (self.official_kimi_host()
                || self.env_prefix() == "KIMI"
                || self.base_url_lc.contains("openrouter.ai")
                || self.base_url_lc.contains("fireworks.ai")
                || self.base_url_lc.contains("baseten.co"))
    }

    fn is_meta_provider_route(&self, model_l: &str) -> bool {
        is_muse_spark_model(model_l)
            && (self.official_meta_host()
                || self.env_prefix() == "META"
                || self.base_url_lc.contains("openrouter.ai")
                || self.base_url_lc.contains("fireworks.ai")
                || self.base_url_lc.contains("baseten.co"))
    }

    fn is_anthropic_provider_route(&self, model_l: &str) -> bool {
        is_multimodal_claude_model(model_l)
            && (self.provider_contract == Some(ProviderContract::Anthropic)
                || self.official_anthropic_host()
                || self.base_url_lc.contains("openrouter.ai"))
    }

    fn is_gemini_provider_route(&self, model_l: &str) -> bool {
        let base = model_l.rsplit('/').next().unwrap_or(model_l);
        base.starts_with("gemini-")
            && (self.gemini_signatures.is_some()
                || self.official_gemini_host()
                || self.base_url_lc.contains("openrouter.ai"))
    }

    fn is_grok_provider_route(&self, model_l: &str) -> bool {
        is_multimodal_grok_model(model_l)
            && (self.official_grok_host()
                || matches!(self.env_prefix(), "GROK" | "GROK_API")
                || self.base_url_lc.contains("openrouter.ai"))
    }

    fn is_openai_provider_route(&self, model_l: &str) -> bool {
        is_multimodal_openai_model(model_l)
            && (self.official_openai_host()
                || self.env_prefix() == "OPENAI_API"
                || self.base_url_lc.contains("openrouter.ai"))
    }

    fn glm_preserved_thinking(&self, model_l: &str) -> bool {
        self.is_glm_provider_route(model_l) && glm_preserved_thinking_enabled()
    }

    /// Whether a tool-call turn carries the model's own reasoning back: the
    /// DeepSeek V4 and Kimi K3 providers require it, Muse Spark Open preserves
    /// KV prefix cache and multi-hop continuity when reasoning is replayed,
    /// GLM-5.x Preserved Thinking (`ANGEL_GLM_PRESERVED_THINKING=1`) pairs
    /// `clear_thinking: false` with verbatim `reasoning_content` replay, and a
    /// self-hosted serve keeps its live KV prefix only when history re-renders
    /// the tokens it generated.
    fn replays_private_reasoning(&self, model: &str) -> bool {
        let model_l = model.to_ascii_lowercase();
        if is_qwen4_model(&model_l) && qwen4_replay_reasoning_max_bytes() == 0 {
            return false;
        }
        self.is_deepseek_v4_provider_route(&model_l)
            || self.is_kimi_provider_route(&model_l)
            || self.is_meta_provider_route(&model_l)
            || self.glm_preserved_thinking(&model_l)
            || self.provider_contract == Some(ProviderContract::Anthropic)
            || is_private_host(&self.base_url)
    }

    /// The provider's own API host, parsed rather than substring-matched, so a
    /// URL carrying the host as userinfo or in its path cannot claim it.
    fn official_deepseek_host(&self) -> bool {
        url::Url::parse(&self.base_url).ok().is_some_and(|url| {
            url.host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case("api.deepseek.com"))
        })
    }

    /// z.ai's or BigModel's own API host, parsed like the DeepSeek check.
    fn official_glm_host(&self) -> bool {
        url::Url::parse(&self.base_url).ok().is_some_and(|url| {
            url.host_str().is_some_and(|host| {
                host.eq_ignore_ascii_case("api.z.ai")
                    || host.eq_ignore_ascii_case("open.bigmodel.cn")
            })
        })
    }

    fn official_kimi_host(&self) -> bool {
        url::Url::parse(&self.base_url).ok().is_some_and(|url| {
            url.host_str().is_some_and(|host| {
                host.eq_ignore_ascii_case("api.moonshot.ai")
                    || host.eq_ignore_ascii_case("api.moonshot.cn")
                    || host.eq_ignore_ascii_case("api.kimi.com")
                    || host.eq_ignore_ascii_case("api.kimi.ai")
            })
        })
    }

    fn official_meta_host(&self) -> bool {
        url::Url::parse(&self.base_url).ok().is_some_and(|url| {
            url.host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case("api.meta.ai"))
        })
    }

    fn official_anthropic_host(&self) -> bool {
        url::Url::parse(&self.base_url).ok().is_some_and(|url| {
            url.host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case("api.anthropic.com"))
        })
    }

    fn official_gemini_host(&self) -> bool {
        url::Url::parse(&self.base_url).ok().is_some_and(|url| {
            url.host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case("generativelanguage.googleapis.com"))
        })
    }

    fn official_grok_host(&self) -> bool {
        url::Url::parse(&self.base_url).ok().is_some_and(|url| {
            url.host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case("api.x.ai"))
        })
    }

    fn official_openai_host(&self) -> bool {
        url::Url::parse(&self.base_url).ok().is_some_and(|url| {
            url.host_str()
                .is_some_and(|host| host.eq_ignore_ascii_case("api.openai.com"))
        })
    }

    /// Build the chat-completions request body (model + messages + optional
    /// tools). `stream` toggles SSE token streaming.
    #[cfg(test)]
    pub(crate) fn build_body(
        &self,
        messages: &[ChatMsg],
        tools: &[ToolDef],
        stream: bool,
    ) -> Result<serde_json::Value, String> {
        self.build_body_with_effort(messages, tools, stream, None)
    }

    /// [`Self::build_body`] carrying a per-call effort request (a MoA seat's
    /// roster effort). Precedence: per-call > THINK-deck override > env.
    pub(crate) fn build_body_with_effort(
        &self,
        messages: &[ChatMsg],
        tools: &[ToolDef],
        stream: bool,
        call_effort: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        self.build_body_and_budget(messages, tools, stream, call_effort)
            .map(|(body, _)| body)
    }

    fn build_body_and_budget(
        &self,
        messages: &[ChatMsg],
        tools: &[ToolDef],
        stream: bool,
        call_effort: Option<&str>,
    ) -> Result<(serde_json::Value, RequestOutputBudget), String> {
        use serde_json::json;
        let model = self.model_id()?;
        if let Some(error) = self
            .local_reasoning_profile
            .error(&model, self.reasoning_dialect())
        {
            return Err(error.to_string());
        }
        // A locked loop's repeated copies are left out of the request
        // (`ANGEL_LOOP_COLLAPSE`, on in a small workspace's headless task); the history keeps them.
        let collapsed = crate::agent::harness::book::l_loops::collapse_repeats(messages);
        let messages: &[ChatMsg] = &collapsed;
        let mut outbound = messages_to_json(messages, self.images_ok());
        if let Some(store) = &self.gemini_signatures {
            store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .attach(&mut outbound);
        }
        // Combined 1:1 amendment of the outbound copy before the caveman
        // splice, while live messages still zip onto wire objects. Private
        // reasoning stays on the exact in-memory assistant tool-call
        // message for a replaying route only; generic
        // JSON/session/rollout serialization never sees it. Harness filler
        // whitespace is squeezed in the outbound copy only (operator text is
        // never touched).
        let replay_private_reasoning = self.replays_private_reasoning(&model);
        // DeepSeek's thinking mode: while `tools` ride the request, every
        // earlier assistant turn passes its reasoning back, tool call or answer,
        // or the API may answer 400. A turn whose reasoning this process never
        // held (a resumed session, a foreign seat's history) goes back empty,
        // which the provider renders as no reasoning; nothing is invented.
        let model_l_early = model.to_ascii_lowercase();
        let pass_back_every_turn = !tools.is_empty()
            && (self.is_deepseek_v4_provider_route(&model_l_early)
                || self.is_kimi_provider_route(&model_l_early)
                || self.glm_preserved_thinking(&model_l_early));
        let squeeze_harness_ws = self.caveman_candidate && econ_enabled();
        if replay_private_reasoning || squeeze_harness_ws {
            let qwen4_replay_cap = is_qwen4_model(&model_l_early)
                .then(qwen4_replay_reasoning_max_bytes);
            for (message, wire) in messages.iter().zip(outbound.iter_mut()) {
                if replay_private_reasoning && message.role == ChatRole::Assistant {
                    if let Some(reasoning) = &message.private_reasoning {
                        let within_cap = qwen4_replay_cap
                            .is_none_or(|cap| cap > 0 && reasoning.len() <= cap);
                        if within_cap {
                            wire["reasoning_content"] = json!(reasoning.as_ref());
                        }
                    } else if pass_back_every_turn {
                        wire["reasoning_content"] = json!("");
                    }
                }
                if squeeze_harness_ws
                    && message.role == ChatRole::Harness
                    && message.attachments.is_empty()
                    && let Some(squeezed) = econ_squeeze_ws(&message.content)
                {
                    wire["content"] = json!(squeezed);
                }
            }
        }
        // The Claude / clean GLM seat profiles (`book::claude_seat`): left-out
        // pages never appear in ledger reads here or in introductions below.
        let claude_seat = self.provider_contract == Some(ProviderContract::Anthropic)
            && crate::agent::harness::book::claude_seat::enabled();
        let glm_clean_seat = self.is_glm_provider_route(&model_l_early)
            && crate::agent::harness::book::claude_seat::glm_clean_enabled();
        if claude_seat {
            crate::agent::harness::book::claude_seat::strip_ledger_reads(messages, &mut outbound);
        } else if glm_clean_seat {
            crate::agent::harness::book::claude_seat::strip_ledger_reads_glm(
                messages,
                &mut outbound,
            );
        }
        // Brevity instruction for token-metered SOTA links and self-hosted
        // serves: spliced into the outbound JSON, so the history is never
        // cloned to carry one message.
        let self_hosted = is_private_host(&self.base_url);
        let caveman = if self.caveman_candidate || self_hosted {
            sota_caveman_insert(messages, self_hosted)
        } else {
            None
        };
        if let Some((at, text)) = &caveman {
            outbound.insert(*at, json!({ "role": "system", "content": text }));
        }
        // The book's introduction: each stamp is introduced once in English
        // where the model first sees it (the brevity warpath at its own
        // index), appended to the outbound copy only. Only where the model
        // holds the ledger reader, so the stamps after it stay decodable.
        if tools.iter().any(|tool| tool.name == "read_file")
            && crate::agent::harness::book::introduction::enabled()
        {
            let standing = caveman.as_ref().map(|(at, text)| (*at, text.as_str()));
            let introductions =
                || crate::agent::harness::book::introduction::introductions(messages, standing);
            let introductions = if claude_seat {
                crate::agent::harness::book::claude_seat::omitting(introductions)
            } else if glm_clean_seat {
                crate::agent::harness::book::claude_seat::omitting_glm(introductions)
            } else {
                introductions()
            };
            crate::agent::harness::book::introduction::apply(&mut outbound, introductions);
        }
        if self.messages_flavor.is_none() && self.tool_images_in_user.load(Ordering::Relaxed) {
            lift_tool_images_to_user(&mut outbound);
        }
        // Pre-provisioning (economizer + optimizer — `provision.rs`). A judge
        // directive staged by the chat entry wins per-field; deterministic
        // heuristics fill the gaps on metered links. Every splice is
        // tail-side so the pinned, cacheable prefix stays byte-identical.
        let mut prov = self
            .provision_directive
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .unwrap_or_default();
        let extraction_limit =
            if self.caveman_candidate && econ_enabled() && extraction_ask(messages) {
                econ_extract_budget()
            } else {
                None
            };
        if self.caveman_candidate && econ_enabled() && prov.contract.is_none() {
            prov.contract = econ_contract(messages, !tools.is_empty());
        }
        // An explicit extraction limit outranks inferred judge provisioning.
        // It remains active when the output contract was already spliced.
        if let Some(tokens) = extraction_limit {
            prov.max_tokens = Some(tokens);
        }
        if let Some(text) = optimizer_dup(
            messages,
            // A resolved GLM/Qwen thinking dialect is stronger capability
            // truth than a catalog "no" (the effort gate's rule): never
            // duplicate at a backend the dialect says can reason.
            match self.reasoning_dialect() {
                ReasoningDialect::OpenAiEffort => self
                    .metadata
                    .lock()
                    .ok()
                    .and_then(|g| *g)
                    .and_then(|(m, _)| m.supports_reasoning),
                _ => Some(true),
            },
            self.caveman_candidate,
            !tools.is_empty(),
        ) {
            outbound.push(json!({ "role": "user", "content": text }));
        }
        if let Some(contract) = prov.contract.take() {
            outbound.push(json!({ "role": "system", "content": contract }));
        }
        // OpenRouter's Anthropic-compatible Chat Completions path supports
        // explicit per-content-block cache breakpoints across first-party,
        // Bedrock, and Vertex routes. Mark only a sufficiently large stable
        // system prefix for Claude-family models; local and non-Claude bodies
        // stay byte-identical. The first write can cost more, so operators may
        // disable it or raise the minimum for one-shot workloads.
        // A gateway in front of OpenRouter (a benchmark's interception proxy,
        // a LiteLLM relay) keeps OpenRouter's `anthropic/` vendor slug and
        // forwards the blocks as they are, so the slug alone qualifies too.
        let model_l = model.to_ascii_lowercase();
        let openrouter_claude = model_l.starts_with("anthropic/")
            || (self.base_url_lc.contains("openrouter.ai") && model_l.contains("claude"));
        let (cache_enabled, cache_min_tokens, cache_ttl_1h) = openrouter_anthropic_cache_cfg();
        if openrouter_claude && cache_enabled {
            let cache_control = {
                let mut control = json!({"type":"ephemeral"});
                if cache_ttl_1h {
                    control["ttl"] = json!("1h");
                }
                control
            };
            let mut marked = false;
            // Total body size for the tail-marker floor, measured before any
            // marking rewrites string content into block arrays (an array
            // block would otherwise stop counting toward the total).
            let body_tokens: usize = outbound
                .iter()
                .map(|message| {
                    message
                        .get("content")
                        .and_then(|content| content.as_str())
                        .map_or(0, |content| content.chars().count() / 4)
                })
                .sum();
            if let Some(message) = outbound.iter_mut().find(|message| {
                message.get("role").and_then(|role| role.as_str()) == Some("system")
                    && message
                        .get("content")
                        .and_then(|content| content.as_str())
                        .is_some_and(|content| content.chars().count() / 4 >= cache_min_tokens)
            }) {
                let content = message["content"].as_str().unwrap_or_default().to_string();
                message["content"] = json!([{
                    "type": "text",
                    "text": content,
                    "cache_control": cache_control.clone(),
                }]);
                marked = true;
            }
            // Moving tail breakpoint: also mark the last plain-text message so
            // the growing conversation body caches, not just the fixed system
            // prefix. Anthropic checks earlier breakpoint positions on the next
            // request, so advancing this marker each hop turns the re-sent
            // conversation into a cache read plus a small incremental write —
            // with only the system marker, everything after the preamble was
            // re-billed at full price on every call. Tool-role messages are
            // skipped (their translation to tool_result blocks is the
            // gateway's business), and tiny one-shot bodies stay unmarked via
            // the same total-size floor the system marker uses.
            if body_tokens >= cache_min_tokens {
                // The find requires plain string content, so an
                // already-marked message (content rewritten to a block array)
                // can never be selected twice.
                if let Some(message) = outbound.iter_mut().rev().find(|message| {
                    matches!(
                        message.get("role").and_then(|role| role.as_str()),
                        Some("user") | Some("assistant") | Some("system")
                    ) && message
                        .get("content")
                        .and_then(|content| content.as_str())
                        .is_some_and(|content| !content.trim().is_empty())
                }) {
                    let content = message["content"].as_str().unwrap_or_default().to_string();
                    message["content"] = json!([{
                        "type": "text",
                        "text": content,
                        "cache_control": cache_control,
                    }]);
                    marked = true;
                }
            }
            if marked {
                self.cache_usage.add_control_request();
            }
        }
        let mut body = json!({
            "model": model,
            "messages": outbound,
            "stream": stream,
        });
        if !tools.is_empty() {
            // Tool schemas are byte-stable across most hops of a turn (activation
            // changes the fingerprint). Rebuilding the wire array every hop was
            // pure allocator churn on a multi-hop coding turn; cache by the same
            // fingerprint the hop ledger uses for prefix-breaker attribution.
            body["tools"] = tools_wire_json(tools);
        }
        // Opt-in passthroughs — no-ops unless enabled, so default bodies stay
        // byte-identical and lenient servers (vLLM) see nothing new. Capability
        // flags from the detected metadata gate what we send, so a known
        // non-reasoning / non-caching backend never gets a field it might reject.
        let up = self.env_prefix();
        // Read *cached* metadata only — never probe here. Probing is a network call
        // and must not be a side effect of building a request body (it would add a
        // hop to every first chat and consume a single-connection test server). In
        // the live loop `compaction_budget` warms this cache before the first chat.
        let meta = self.metadata.lock().ok().and_then(|g| *g).map(|(m, _)| m);
        // Reasoning control, spelled in the club's resolved dialect. Precedence:
        // the per-call seat request wins, then the in-memory operator override
        // (THINK deck), then the env fallback — keeping the no-override body
        // byte-identical. Suppression requires *declared* truth — the backend's
        // own rejection of the field, or a catalog that declares no reasoning
        // controls (OpenAI spelling only; a resolved GLM/Qwen dialect IS
        // capability knowledge). Unknown always sends: a wrong guess here reads
        // as the control not existing, and a strict server teaches us instead
        // (see `learn_reasoning_rejection`). A withheld request moves the gate
        // counter so the turn can voice it — never a silent strip.
        // When the snapshot is armed, one load supplies dialect + gate +
        // override + env (the draw path already paid for it this frame).
        // Per-call seat effort still wins over the snapshot.
        let snap = effort_snapshot_enabled().then(|| self.effort_snapshot_load());
        let dialect = snap
            .as_ref()
            .map(|s| s.dialect)
            .unwrap_or_else(|| self.resolve_reasoning_dialect());
        let requested = call_effort
            .map(|s| s.to_string())
            .or_else(|| {
                if let Some(s) = snap.as_ref() {
                    s.override_effort.clone().or_else(|| s.env_effort.clone())
                } else {
                    self.effort_override
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .or_else(|| self.effort_env_read())
                }
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let gate_reason = || {
            snap.as_ref()
                .and_then(|s| s.gate_reason.clone())
                .or_else(|| self.reasoning_gate_reason(dialect))
        };
        if let Some(effort) = requested {
            if let Some(reason) = gate_reason() {
                self.record_effort_withheld(&effort, &reason);
            } else {
                let off = effort.eq_ignore_ascii_case("none");
                match dialect {
                    ReasoningDialect::OpenAiEffort
                        if self.is_deepseek_v4_provider_route(&model_l) =>
                    {
                        // DeepSeek's current Chat Completions thinking contract:
                        // the toggle is `thinking: {type}` and depth is
                        // `reasoning_effort` (low/high/max). `none` is the
                        // documented disable toggle, not a rung — sending
                        // `reasoning_effort: "none"` is not a value the provider
                        // accepts.
                        if off {
                            body["thinking"] = json!({ "type": "disabled" });
                        } else {
                            body["thinking"] = json!({ "type": "enabled" });
                            body["reasoning_effort"] = json!(effort);
                        }
                    }
                    ReasoningDialect::OpenAiEffort if is_qwen4_model(&model_l) => {
                        // Qwen4 vLLM schema accepts only none/low/high/xhigh and
                        // rejects medium/minimal/max/off with HTTP 400. Clamp so
                        // env/call overrides never trip permanent rejection.
                        let wire = match effort.trim().to_ascii_lowercase().as_str() {
                            "off" | "none" => "none",
                            "minimal" | "low" => "low",
                            "medium" | "high" => "high",
                            "xhigh" | "max" | "ultra" => "xhigh",
                            _ => "low",
                        };
                        body["reasoning_effort"] = json!(wire);
                    }
                    ReasoningDialect::OpenAiEffort => {
                        body["reasoning_effort"] = json!(effort);
                    }
                    ReasoningDialect::GlmThinking => {
                        let model_id = self.model_id().unwrap_or_default();
                        let locked = glm_thinking_locked_on(&model_id);
                        let mode = if off && !locked {
                            "disabled"
                        } else {
                            "enabled"
                        };
                        let preserved = mode == "enabled"
                            && self.glm_preserved_thinking(&model_id.to_ascii_lowercase());
                        if preserved {
                            body["thinking"] = json!({ "type": mode, "clear_thinking": false });
                            body["clear_thinking"] = json!(false);
                        } else {
                            body["thinking"] = json!({ "type": mode });
                            // Spelled out on every request: z.ai's default flips to
                            // `false` (kept thinking) with GLM-5.4, and kept thinking
                            // only pays when the client resends prior `reasoning_content`.
                            body["clear_thinking"] = json!(true);
                        }
                        if locked {
                            body["reasoning_effort"] =
                                json!(if off { "low" } else { effort.as_str() });
                        }
                    }
                    ReasoningDialect::QwenEnableThinking => {
                        body["chat_template_kwargs"]["enable_thinking"] = json!(!off);
                    }
                }
            }
        } else if dialect == ReasoningDialect::GlmThinking {
            // Default OFF. Omitting the field lets Z.ai leave thinking open; that
            // has burned multi-hour hops with zero tools / zero submissions.
            // Operators who want deep think set ANGEL_GLM_REASONING_EFFORT=high
            // or the THINK chip. Escape: ANGEL_GLM_THINKING_DEFAULT=enabled.
            // GLM-5.3 / GLM-5.3-Flash reject `thinking.type: "disabled"`, and
            // GLM-5.4 takes it and thinks anyway; keep thinking on. glm-5.3 and
            // glm-5.4 idle at `low`; Flash idles at `auto` (field omitted)
            // unless ANGEL_GLM_FLASH_IDLE_EFFORT pins a rung.
            let model = self.model_id().unwrap_or_default();
            let locked = glm_thinking_locked_on(&model);
            let default_on = glm_thinking_default_on();
            if locked {
                if self.glm_preserved_thinking(&model.to_ascii_lowercase()) {
                    body["thinking"] = json!({ "type": "enabled", "clear_thinking": false });
                    body["clear_thinking"] = json!(false);
                } else {
                    body["thinking"] = json!({ "type": "enabled" });
                    body["clear_thinking"] = json!(true);
                }
                // `None` (Flash `auto`) omits the field: the provider's adaptive
                // default decides depth per hop instead of a flat pin.
                if let Some(idle) = glm_locked_idle_effort(&model) {
                    body["reasoning_effort"] = json!(idle);
                }
            } else if !default_on {
                if let Some(reason) = gate_reason() {
                    self.record_effort_withheld("none", &reason);
                } else {
                    body["thinking"] = json!({ "type": "disabled" });
                    body["clear_thinking"] = json!(true);
                }
            }
        } else if dialect == ReasoningDialect::QwenEnableThinking && is_treebeard_model(&model_l) {
            // Treebeard's llama-server otherwise spends short helper calls
            // entirely on reasoning and returns empty content.
            if let Some(reason) = gate_reason() {
                self.record_effort_withheld("none", &reason);
            } else {
                body["chat_template_kwargs"]["enable_thinking"] = json!(false);
            }
        }
        if self.is_glm_provider_route(&model_l) {
            if let Some(temp) = glm_temperature_override() {
                body["temperature"] = json!(temp);
            }
            if let Some(top_p) = glm_top_p_override() {
                body["top_p"] = json!(top_p);
            }
        }
        // `prompt_cache_key` — an explicit key always wins; otherwise a stable
        // per-club-instance key is sent so prefix-caching servers (vLLM APC,
        // llama.cpp, OpenAI-compatible clouds) reuse the KV cache across this
        // club's turns without colliding with a concurrent Angel conversation.
        // The agent loop re-sends the whole history every hop and the swarm
        // re-sends the conversation to every role call, so cache reuse is the
        // single biggest per-call compute/cost saver. Default ON, but only for
        // backends *detected* cache-capable (a live window probe or the static
        // model map) — an unknown/strict backend keeps a byte-identical body.
        // `ANGEL_PROMPT_CACHE=0` disables; an explicit truthy value restores the
        // old opt-in semantics (send unless the backend is known non-caching).
        let explicit_key = prompt_cache_explicit_key();
        // Per-club pin, checked before the global gate: aggregators (OpenRouter)
        // never appear in the static model map, so detection alone leaves their
        // cache cold — `ANGEL_<CLUB>_PROMPT_CACHE=1` sends the key even without
        // detected metadata, `0` never sends it for this club, and unset keeps
        // the global capability-gated behavior byte-identical.
        // Seed-once process cache — hops no longer getenv the per-club pin.
        let club_pin = prompt_cache_club_pin(&self.prompt_cache_pin_env);
        let auto_cache = match club_pin {
            Some(pin) => pin,
            None => match prompt_cache_global_mode() {
                PromptCacheMode::Off => false,
                PromptCacheMode::ForceOn => meta.map(|m| m.supports_cache).unwrap_or(true),
                PromptCacheMode::Capability => meta.map(|m| m.supports_cache).unwrap_or(false),
            },
        };
        if let Some(key) =
            explicit_key.or_else(|| auto_cache.then(|| self.default_prompt_cache_key.clone()))
        {
            body["prompt_cache_key"] = json!(key);
        }
        // `stream_options.include_usage` — asks an OpenAI-compatible backend to
        // attach a usage frame (incl. cached-token counts) to the final stream
        // chunk. Some providers (DeepSeek, OpenRouter) volunteer usage; OpenAI
        // and most gateways stay silent unless asked, which leaves the cache
        // meter reading n/a and a cache-spend problem invisible. Default:
        // capability-gated — a backend with a detected/documented prefix cache
        // is asked (it demonstrably speaks this dialect), while an unknown or
        // strict server keeps a byte-identical body. The per-club
        // `ANGEL_<CLUB>_STREAM_USAGE` pin is checked first, then the global
        // `ANGEL_STREAM_USAGE`, either way explicitly overriding detection.
        if stream {
            // Seed-once process cache — hops no longer getenv the per-club pin.
            let usage_pin = stream_usage_club_pin(&self.stream_usage_pin_env);
            let armed = usage_pin.unwrap_or_else(|| {
                stream_usage_global().unwrap_or_else(|| self.backend_prompt_cache_capable())
            });
            if armed {
                body["stream_options"] = json!({ "include_usage": true });
            }
        }
        // `max_tokens` is opt-in. An operator env override wins; else a
        // judge/extraction budget (only ever paired with a spliced output
        // contract — see `provision.rs`); else provider-native.
        let budget =
            if let OutputBudgetPolicy::Explicit { tokens, .. } = self.output_budget_policy().0 {
                body["max_tokens"] = json!(tokens);
                RequestOutputBudget::OperatorLimit(tokens)
            } else if let Some(tokens) = prov.max_tokens {
                body["max_tokens"] = json!(tokens);
                if extraction_limit.is_some() {
                    RequestOutputBudget::OperatorLimit(tokens)
                } else {
                    RequestOutputBudget::InferredDefault(tokens)
                }
            } else {
                RequestOutputBudget::ProviderNative
            };
        // Stop sequences: judge verdict first, else operator env. Never
        // auto-derived — a guessed stop can amputate code or tool JSON.
        if prov.stop.is_empty() {
            prov.stop = econ_stop_seqs(up);
        }
        if !prov.stop.is_empty() {
            body["stop"] = json!(prov.stop);
        }
        self.apply_learned_output_budget(&mut body, budget);
        self.apply_reservation_cap(&mut body);
        if let Some(provider) = openrouter_provider_routing(&self.base_url) {
            body["provider"] = provider;
        }
        Ok((body, budget))
    }

    /// Record the rate-limit window from a successful response's headers, so the
    /// next call can back off proactively.
    fn record_rate_limit(&self, r: &ureq::Response) {
        if let Some((remaining, reset)) =
            parse_rate_limit_headers(|h| r.header(h).map(String::from))
            && let Ok(mut g) = self.rate_limit.lock()
        {
            *g = Some((remaining, Instant::now() + reset));
        }
    }

    /// If the last response left 0 requests in the window and it hasn't reset,
    /// sleep until it does (capped by `ANGEL_RATELIMIT_MAX_WAIT`, default 30s).
    /// Disabled with `ANGEL_RATELIMIT_PROACTIVE=0`.
    fn await_rate_limit(&self, cancel: Option<&AtomicBool>) {
        // Seed-once process cache — stream send no longer getenv's these knobs.
        let (proactive, cap) = ratelimit_send_knobs();
        if !proactive {
            return;
        }
        let wait = {
            match self.rate_limit.lock() {
                Ok(g) => match *g {
                    Some((0, reset_at)) => reset_at.checked_duration_since(Instant::now()),
                    _ => None,
                },
                Err(_) => None,
            }
        };
        if let Some(w) = wait {
            cancellable_sleep(w.min(cap), cancel);
        }
    }

    /// Remaining cooldown + provider message while the quota gate is armed.
    /// `None` once the cooldown lapses (the gate clears itself so the next call
    /// re-probes the provider — the reset may have happened early).
    fn quota_gate_remaining(&self) -> Option<(Duration, String)> {
        let mut g = self.quota_gate.lock().ok()?;
        match &*g {
            Some((until, msg)) => match until.checked_duration_since(Instant::now()) {
                Some(left) => Some((left, msg.clone())),
                None => {
                    *g = None;
                    None
                }
            },
            None => None,
        }
    }

    /// Arm the quota circuit breaker with the provider's own message (it usually
    /// names the reset time, e.g. "Your limit will reset at 2026-07-03 11:33:39").
    fn arm_quota_gate(&self, provider_msg: &str) {
        eprintln!(
            "[club:{}] quota exhausted — benched for {}s: {provider_msg}",
            self.name,
            quota_cooldown_duration().as_secs()
        );
        if let Ok(mut g) = self.quota_gate.lock() {
            *g = Some((
                Instant::now() + quota_cooldown_duration(),
                provider_msg.to_string(),
            ));
        }
    }

    /// The declared reason reasoning controls must stay off this club's wire,
    /// when one exists. `None` means send: the capability is affirmed or
    /// genuinely unknown — an unknown never gates. A backend rejection outranks
    /// dialect knowledge; a catalog "no" is honored only for the default OpenAI
    /// spelling, since a resolved GLM/Qwen dialect is itself capability truth.
    fn reasoning_gate_reason(&self, dialect: ReasoningDialect) -> Option<String> {
        if let Some(error) = self
            .local_reasoning_profile
            .error(&self.model_identity().unwrap_or_default(), dialect)
        {
            return Some(error.to_string());
        }
        if let Some(words) = self.reasoning_rejected.lock().ok().and_then(|g| g.clone()) {
            return Some(words);
        }
        if dialect != ReasoningDialect::OpenAiEffort {
            return None;
        }
        let meta = self.metadata.lock().ok().and_then(|g| *g).map(|(m, _)| m);
        if self
            .local_catalog_entry()
            .and_then(|entry| entry.capabilities.1)
            .or_else(|| meta.and_then(|m| m.supports_reasoning))
            == Some(false)
        {
            return Some("the model catalog declares no reasoning controls".to_string());
        }
        None
    }

    /// Count one withheld effort and keep the operator-facing reason. One
    /// count per *new* fact: the same standing effort withheld on every later
    /// hop would re-notice every turn without adding information.
    fn record_effort_withheld(&self, effort: &str, reason: &str) {
        if let Ok(mut g) = self.effort_gate.lock() {
            let event = format!("{}: effort '{effort}' withheld — {reason}", self.name);
            if g.last.as_deref() != Some(event.as_str()) {
                g.withheld = g.withheld.saturating_add(1);
                g.last = Some(event);
            }
        }
    }

    /// Whether this request body carries a reasoning control in any dialect.
    fn body_carries_reasoning(body: &serde_json::Value) -> bool {
        body.get("reasoning_effort").is_some()
            || body.get("thinking").is_some()
            || body
                .pointer("/chat_template_kwargs/enable_thinking")
                .is_some()
            || body
                .pointer("/chat_template_kwargs/reasoning_effort")
                .is_some()
    }

    /// Whether this request body carries any `image_url` part inside a `role: "tool"` message.
    fn body_carries_tool_images(body: &serde_json::Value) -> bool {
        body.get("messages")
            .and_then(|m| m.as_array())
            .is_some_and(|messages| {
                messages.iter().any(|message| {
                    message.get("role").and_then(|r| r.as_str()) == Some("tool")
                        && message
                            .get("content")
                            .and_then(|content| content.as_array())
                            .is_some_and(|parts| {
                                parts.iter().any(|part| {
                                    part.get("type").and_then(|t| t.as_str()) == Some("image_url")
                                })
                            })
                })
            })
    }

    /// Learn that a strict OpenAI Chat Completions endpoint rejects `image_url`
    /// parts inside `"role": "tool"` messages. Switch sticky to companion
    /// `"role": "user"` image attachments and retry once before assuming the
    /// endpoint is text-only.
    fn learn_tool_image_rejection(&self, error: &str, body_carried_tool_images: bool) -> bool {
        if self.messages_flavor.is_some()
            || !body_carried_tool_images
            || !is_tool_image_rejection(error)
        {
            return false;
        }
        if self.tool_images_in_user.swap(true, Ordering::Relaxed) {
            return false;
        }
        eprintln!(
            "[club:{}] backend rejected image parts inside role=tool — learned, retrying with user-turn image attachment: {}",
            self.name,
            error.trim()
        );
        true
    }

    /// Whether this request body carries any `image_url` part.
    fn body_carries_images(body: &serde_json::Value) -> bool {
        body.get("messages")
            .and_then(|m| m.as_array())
            .is_some_and(|messages| {
                messages.iter().any(|message| {
                    message
                        .get("content")
                        .and_then(|content| content.as_array())
                        .is_some_and(|parts| {
                            parts.iter().any(|part| {
                                part.get("type").and_then(|t| t.as_str()) == Some("image_url")
                            })
                        })
                })
            })
    }

    /// Learn from a backend that rejected the reasoning control we sent: keep
    /// the server's own words, stop sending the field (sticky for this process
    /// — a metadata TTL re-probe can't launder the lesson away), and count it
    /// so the turn can voice what happened. Returns true when this call taught
    /// something new and the request deserves one immediate field-free retry.
    /// May this club still serialize image parts? Sticky-false once a backend
    /// rejected one; a poisoned lock falls back to sending (the pre-fix behavior).
    fn images_ok(&self) -> bool {
        self.images_rejected
            .lock()
            .map(|g| g.is_none())
            .unwrap_or(true)
    }

    /// Learn from a backend that rejected the image parts we sent — a
    /// text-only endpoint answering HTTP 400 to an `image_url` data part
    /// (clipboard image on a GLM seat). Sticky for this process; audio is
    /// untouched. Returns true when this call taught something new and the
    /// request deserves one immediate text-only retry.
    fn learn_image_rejection(&self, error: &str, body_carried: bool) -> bool {
        if !body_carried || !is_image_part_rejection(error) {
            return false;
        }
        {
            let Ok(mut g) = self.images_rejected.lock() else {
                return false;
            };
            if g.is_some() {
                return false;
            }
            *g = Some(format!("the backend rejected it: {}", error.trim()));
        }
        eprintln!(
            "[club:{}] backend rejected image parts — learned, retrying text-only: {}",
            self.name,
            error.trim()
        );
        if let Ok(mut g) = self.effort_gate.lock() {
            g.last = Some(format!(
                "{}: image attachments rejected — retried text-only and stopped                  sending image parts ({})",
                self.name,
                error.trim()
            ));
        }
        true
    }

    fn learn_reasoning_rejection(&self, error: &str, body_carried: bool) -> bool {
        if !body_carried || !is_reasoning_field_rejection(error, self.reasoning_dialect()) {
            return false;
        }
        {
            let Ok(mut g) = self.reasoning_rejected.lock() else {
                return false;
            };
            if g.is_some() {
                return false;
            }
            *g = Some(format!("the backend rejected it: {}", error.trim()));
        }
        // The control no longer exists on this club; keeping a THINK override
        // around would pretend otherwise on every later build.
        if let Ok(mut g) = self.effort_override.lock() {
            *g = None;
        }
        eprintln!(
            "[club:{}] backend rejected the reasoning field — learned, retrying without it: {}",
            self.name,
            error.trim()
        );
        if let Ok(mut g) = self.effort_gate.lock() {
            g.rejections = g.rejections.saturating_add(1);
            g.last = Some(format!(
                "{}: backend rejected reasoning controls — retried without them and stopped \
                 sending the field ({})",
                self.name,
                error.trim()
            ));
        }
        self.route_state_revision.fetch_add(1, Ordering::Relaxed);
        true
    }

    pub(crate) fn chat_completions_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }

    /// Cache structured provider truth after an oversized request. This lets
    /// later turns pre-compact against the window that actually enforced the
    /// request instead of paying another 400 to relearn it.
    fn learn_context_window_from_error(&self, detail: &str) {
        let Some(context_window) = context_window_from_error_detail(detail) else {
            return;
        };
        if let Ok(mut cached) = self.metadata.lock() {
            let mut learned = cached
                .as_ref()
                .map(|(metadata, _)| *metadata)
                .unwrap_or(Metadata {
                    supports_tools: true,
                    ..Metadata::default()
                });
            let changed = learned.context_window != context_window;
            learned.context_window = context_window;
            *cached = Some((learned, (self.now)()));
            if changed {
                self.route_state_revision.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// POST the serialized body with retry/backoff and return the raw response on
    /// the first success — the caller decides whether to buffer it as JSON
    /// ([`Self::post_chat`]) or stream the body ([`Self::chat_streaming`]).
    ///
    /// Resilient to a flaky LAN: transient failures — a transport error (reset /
    /// refused / connect timeout) or a retryable HTTP status (429/503/5xx) — are
    /// retried with exponential backoff (honoring `Retry-After`), up to
    /// `policy.retries` times. A transient 429 uses the independent, longer
    /// rate-limit budget so bursty swarm seats can drain without multiplying the
    /// read-timeout budget for unrelated failures. Fatal statuses surface
    /// immediately rather than burning either retry budget. Retry covers
    /// *establishing* the response; a stream can't be replayed once its bytes
    /// have started flowing.
    fn send_with_retry(
        &self,
        bytes: &[u8],
        cancel: Option<&AtomicBool>,
        abort: Option<&ureq::AbortHandle>,
    ) -> Result<(ureq::Response, super::AccountingAttempt<'_>), String> {
        self.send_with_retry_origin(bytes, cancel, abort, None)
    }

    fn send_with_retry_origin(
        &self,
        bytes: &[u8],
        cancel: Option<&AtomicBool>,
        abort: Option<&ureq::AbortHandle>,
        origin: Option<(&str, &'static str)>,
    ) -> Result<(ureq::Response, super::AccountingAttempt<'_>), String> {
        let url = match self.messages_flavor {
            Some(flavor) => deepseek_messages::messages_url_for(flavor, &self.base_url),
            None => self.chat_completions_url(),
        };
        let p = &self.policy;
        // Quota circuit breaker: while a weekly/monthly exhaustion is cooling
        // down, fail the call instantly (no network) with the provider's own
        // message — the swarm's failover keys off this error, and the user sees
        // when the window resets instead of a bare 429.
        if let Some((remaining, msg)) = self.quota_gate_remaining() {
            return Err(format!(
                "quota exhausted (cooling down, next probe in {}m): {msg}",
                remaining.as_secs().div_ceil(60).max(1)
            ));
        }
        // Proactive rate-limit backoff: if the last response said 0 requests
        // remained and the window hasn't reset yet, wait it out rather than fire a
        // request we already know will 429. Inert when the server sends no rate
        // headers (most local vLLM), or when ANGEL_RATELIMIT_PROACTIVE=0.
        self.await_rate_limit(cancel);
        let mut ordinary_attempt: u32 = 0;
        let mut rate_limit_attempt: u32 = 0;
        let mut queue_attempt: u32 = 0;
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err("cancelled".to_string());
            }
            let mut req = self
                .agent
                .post(&url)
                .set("Content-Type", "application/json");
            if let Some(key) = self.bearer_token()? {
                req = match self.messages_flavor {
                    Some(deepseek_messages::Flavor::DeepSeek) => req
                        .set("x-api-key", &key)
                        .set("anthropic-version", anthropic_messages::API_VERSION),
                    Some(deepseek_messages::Flavor::Anthropic) => {
                        let workspace = self.anthropic_workspace.as_deref();
                        // Bearer route tokens belong to remote relays and
                        // metering gateways. First-party and loopback seats
                        // keep `x-api-key` alone. `ANGEL_ANTHROPIC_BEARER`
                        // overrides either way (a local gateway stand-in
                        // still demands its token).
                        let bearer = match std::env::var("ANGEL_ANTHROPIC_BEARER")
                            .map(|v| v.trim().to_ascii_lowercase())
                            .as_deref()
                        {
                            Ok("1" | "true" | "yes" | "on") => true,
                            Ok("0" | "false" | "no" | "off") => false,
                            _ => {
                                !self.base_url.contains("api.anthropic.com")
                                    && !self.base_url.contains("127.0.0.1")
                                    && !self.base_url.contains("localhost")
                                    && !self.base_url.contains("[::1]")
                            }
                        };
                        anthropic_messages::request_headers(&key, workspace, bearer)
                            .into_iter()
                            .fold(req, |req, (name, value)| req.set(name, &value))
                    }
                    None => req.set("Authorization", &format!("Bearer {key}")),
                };
            }
            if let Some(session) = opencode_session(&self.base_url_lc) {
                req = req.set("x-opencode-session", session);
            }
            if let Some(abort) = abort {
                req = req.with_abort_handle(abort.clone());
            }
            // Fit output to the remaining shared allocation. Reservation below
            // remains atomic: concurrent callers cannot multiply this allowance.
            let mut requested_output = None;
            let fitted_bytes = if let Some(available) =
                crate::agent::harness::formation_budget::current()
                    .and_then(|budget| budget.available_tokens())
            {
                let mut wire: serde_json::Value = serde_json::from_slice(bytes)
                    .map_err(|e| format!("formation request is not JSON: {e}"))?;
                let key = if wire.get("max_completion_tokens").is_some() {
                    "max_completion_tokens"
                } else {
                    "max_tokens"
                };
                // Reserve extra framing room for inserting a previously absent cap.
                let room = available.saturating_sub((bytes.len() as u64).saturating_add(320));
                let requested = wire
                    .get(key)
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(1024);
                requested_output = Some(requested);
                let share = crate::agent::harness::formation_budget::current()
                    .and_then(|budget| budget.share_output(requested))
                    .unwrap_or(requested);
                wire[key] = serde_json::json!(
                    requested
                        .min(room.max(crate::agent::harness::formation_budget::SHARE_FLOOR))
                        .min(share.max(1))
                        .max(1)
                );
                Some(serde_json::to_vec(&wire).map_err(|e| e.to_string())?)
            } else {
                None
            };
            let bytes = fitted_bytes.as_deref().unwrap_or(bytes);
            // A streamed call has no read deadline: operator cancel aborts its
            // socket. A buffered call has no cancel channel, so `ANGEL_HTTP_TIMEOUT`
            // stays its only exit from a dead server.
            // A caller may raise it for its own long call (a wish's grant:
            // `with_read_timeout_at_least`).
            let mut overall = abort.is_none().then(|| read_timeout_on_this_thread(p.read_timeout));
            if let Some(remaining) =
                crate::agent::harness::formation_budget::request_wall_remaining()
            {
                if remaining.is_zero() {
                    return Err("graph request deadline reached".into());
                }
                overall = Some(overall.map_or(remaining, |bound| bound.min(remaining)));
            }
            if let Some(bound) = overall.filter(|bound| !bound.is_zero()) {
                req = req.timeout(bound);
            }
            let reservation =
                if let Some(budget) = crate::agent::harness::formation_budget::current() {
                    let wire: serde_json::Value = serde_json::from_slice(bytes)
                        .map_err(|e| format!("formation request is not JSON: {e}"))?;
                    let max_output = wire
                        .get("max_tokens")
                        .or_else(|| wire.get("max_completion_tokens"))
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0);
                    // Deliberately conservative byte estimate, including JSON/tool
                    // framing. This is not a reported usage observation.
                    let prompt = (bytes.len() as u64).saturating_add(256);
                    let requested_output = requested_output.unwrap_or(max_output);
                    let reservation = if requested_output == max_output {
                        budget.reserve(self.label(), prompt, max_output)?
                    } else {
                        budget.reserve_fitted(self.label(), prompt, max_output, requested_output)?
                    };
                    Some(reservation)
                } else {
                    None
                };
            // Observe every actual attempt after output fitting. Capture failure
            // never changes transport, and no prompt or credentials are retained.
            if let Ok(wire) = crate::agent::harness::run_identity::wire_identity_controls(bytes) {
                let _ = if origin.is_some() {
                    self.bind_wire_identity_origin(&wire, origin)
                } else {
                    self.bind_wire_identity(&wire)
                };
            }
            let mut accounting = self.accounting.attempt();
            if let Some(reservation) = reservation {
                accounting.reserve_formation(reservation);
            }
            accounting.request_bytes(bytes.len());
            // Raw progress diagnostics must not overwrite the live cockpit.
            // Redirected/headless stderr still retains the timing trace.
            let grok_start = (self.base_url_lc.starts_with("https://api.x.ai/")
                && !std::io::IsTerminal::is_terminal(&std::io::stderr()))
            .then(Instant::now);
            if grok_start.is_some() {
                eprintln!(
                    "[grok] request-headers start 0 ms; connect/read/write bounds {}/{}/{} ms",
                    self.policy.connect_timeout.as_millis(),
                    self.policy.read_timeout.as_millis(),
                    self.policy.write_timeout.as_millis()
                );
            }
            let response = req.send_bytes(bytes);
            if let Some(started) = grok_start {
                eprintln!(
                    "[grok] request-headers {} {} ms",
                    if response.is_ok() {
                        "complete"
                    } else {
                        "failed"
                    },
                    started.elapsed().as_millis()
                );
            }
            match response {
                Ok(r) => {
                    self.record_rate_limit(&r);
                    return Ok((r, accounting));
                }
                Err(ureq::Error::Status(code, r)) => {
                    // Snapshot the retry headers before the body read consumes the response.
                    let retry_ms_hdr = r.header("retry-after-ms").map(str::to_string);
                    let retry_hdr = r.header("retry-after").map(str::to_string);
                    let vetoed = provider_vetoes_retry(r.header("x-should-retry"));
                    let mut detail = String::new();
                    let _ = std::io::Read::read_to_string(
                        &mut accounting.response_reader(r.into_reader()),
                        &mut detail,
                    );
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&detail) {
                        accounting.observe(
                            value
                                .get("usage")
                                .and_then(super::usage::parse_http_usage)
                                .map(|usage| self.accounting_observation(usage)),
                        );
                        self.record_usage_json(&value);
                    }
                    drop(accounting); // Close the actual send before any retry sleep.
                    self.learn_context_window_from_error(&detail);
                    // A weekly/monthly quota exhaustion won't clear on retry, so
                    // surface it immediately rather than sleeping through the whole
                    // retry budget on a provider that's down until its window resets.
                    // Arm the circuit breaker so every call until the cooldown
                    // expires fails instantly instead of re-poking a dead window.
                    if code == 429 && is_quota_exhausted(&detail) {
                        self.arm_quota_gate(detail.trim());
                        return Err(crate::platform::secrets::redact_error(&format!(
                            "HTTP {code}: {}",
                            detail.trim()
                        )));
                    }
                    // A metering gateway's recovery contract outranks the
                    // status table: `run_action=stop` ends the run's model
                    // calls, and a reservation refusal the gateway says
                    // waiting will not fix is never answered by resending
                    // the same bytes. The seat lowers its own output limit
                    // here; the turn that owns the conversation makes the
                    // rest of the request smaller before it asks again.
                    if error_indicates_gateway_stop(&detail) {
                        return Err(crate::platform::secrets::redact_error(&format!(
                            "HTTP {code}: {}",
                            detail.trim()
                        )));
                    }
                    if error_indicates_reservation_exceeds(&detail) {
                        let sent = serde_json::from_slice::<serde_json::Value>(bytes)
                            .ok()
                            .and_then(|body| {
                                ["max_tokens", "max_completion_tokens", "max_output_tokens"]
                                    .iter()
                                    .find_map(|key| body.get(*key).and_then(|v| v.as_u64()))
                            });
                        let lowered = self
                            .note_reservation_refusal(sent, reservation_refusal(&detail).as_ref())
                            .map_or_else(String::new, |limit| {
                                format!(" {RESERVATION_LIMIT_LOWERED}{limit}]")
                            });
                        return Err(crate::platform::secrets::redact_error(&format!(
                            "HTTP {code}: {}{lowered}",
                            detail.trim()
                        )));
                    }
                    let gateway_retryable = error_indicates_gateway_retryable(&detail);
                    let queue_full = is_provider_queue_full(code, &detail);
                    let vetoed = vetoed && !queue_full;
                    let (attempt, retries, backoff_base, backoff_cap) = if queue_full {
                        (
                            queue_attempt,
                            p.queue_retries,
                            p.rate_limit_backoff_base,
                            p.rate_limit_backoff_cap,
                        )
                    } else if code == 429 {
                        (
                            rate_limit_attempt,
                            p.rate_limit_retries,
                            p.rate_limit_backoff_base,
                            p.rate_limit_backoff_cap,
                        )
                    } else {
                        (ordinary_attempt, p.retries, p.backoff_base, p.backoff_cap)
                    };
                    if (is_retryable_status(code) || gateway_retryable)
                        && attempt < retries
                        && !vetoed
                    {
                        let wait = super::retry::retry_after_from_headers(
                            |name| match name {
                                "retry-after-ms" => retry_ms_hdr.as_deref(),
                                "retry-after" => retry_hdr.as_deref(),
                                _ => None,
                            },
                            backoff_cap,
                        )
                        .unwrap_or_else(|| {
                            jittered(
                                backoff_delay(backoff_base, backoff_cap, attempt),
                                p.jitter,
                            )
                        });
                        if queue_full {
                            queue_attempt += 1;
                        } else if code == 429 {
                            rate_limit_attempt += 1;
                        } else {
                            ordinary_attempt += 1;
                        }
                        cancellable_sleep(wait, cancel);
                        continue;
                    }
                    return Err(crate::platform::secrets::redact_error(&format!(
                        "{}: {}",
                        provider_status_label(code, vetoed),
                        detail.trim()
                    )));
                }
                Err(e) => {
                    drop(accounting);
                    // Transport-level: connection refused/reset, connect timeout, DNS.
                    // Exactly the slow-LAN blips worth riding out. A rejected
                    // certificate is not one: the same chain fails the same way.
                    let configuration = is_permanent_transport_configuration(e.kind());
                    let rejected = error_indicates_certificate_rejected(&e.to_string());
                    if ordinary_attempt < p.retries && !rejected && !configuration {
                        let wait = jittered(
                            backoff_delay(p.backoff_base, p.backoff_cap, ordinary_attempt),
                            p.jitter,
                        );
                        ordinary_attempt += 1;
                        cancellable_sleep(wait, cancel);
                        continue;
                    }
                    return Err(crate::platform::secrets::redact_error(&format!(
                        "transport error after {} attempt(s): {}{e}",
                        ordinary_attempt + 1,
                        if configuration {
                            "[permanent transport configuration] "
                        } else {
                            ""
                        }
                    )));
                }
            }
        }
    }

    /// POST a chat body and return the parsed JSON response (non-streaming).
    fn post_chat(&self, body: serde_json::Value) -> Result<serde_json::Value, String> {
        let bytes = self.encode_request_body(body)?;
        let (r, mut accounting) = self.send_with_retry(&bytes, None, None)?;
        let v: serde_json::Value =
            serde_json::from_reader(accounting.response_reader(r.into_reader()))
                .map_err(|e| format!("decode response: {e}"))?;
        let v = match self.messages_flavor {
            Some(flavor) => deepseek_messages::to_chat_response_for(&v, flavor),
            None => v,
        };
        accounting.observe(
            v.get("usage")
                .and_then(super::usage::parse_http_usage)
                .map(|usage| self.accounting_observation(usage)),
        );
        self.record_usage_json(&v);
        // A 200 + {"error":…} envelope is a real failure, not a blank reply.
        if let Some(msg) = extract_api_error(&v) {
            return Err(format!("api error: {msg}"));
        }
        Ok(v)
    }

    fn encode_request_body(&self, body: serde_json::Value) -> Result<Vec<u8>, String> {
        let model = body
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if let Some(flavor) = self.messages_flavor {
            let body = deepseek_messages::to_messages_body_for(&body, flavor)?;
            return encode_json_bytes(&body).map_err(|e| format!("encode request: {e}"));
        }
        // Reuse a thread-local buffer so multi-hop turns don't re-allocate the
        // multi-KB request scratch on every encode. pxpipe still takes ownership.
        let bytes = encode_json_bytes(&body).map_err(|e| format!("encode request: {e}"))?;
        if !self.pxpipe_candidate {
            return Ok(bytes);
        }
        maybe_pxpipe_transform(PxpipeApi::ChatCompletions, &self.name, &model, bytes)
    }

    /// Test-only hook: inject cached metadata WITHOUT a network probe, so the
    /// reasoning-controls tests can exercise the `!supports_reasoning` path on
    /// a club pointed at a non-responsive host.
    #[cfg(test)]
    pub(crate) fn inject_metadata_for_tests(&self, metadata: Metadata) {
        if let Ok(mut g) = self.metadata.lock() {
            let changed = g.as_ref().map(|(old, _)| *old) != Some(metadata);
            *g = Some((metadata, std::time::Instant::now()));
            if changed {
                self.route_state_revision.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn context_window_from_error_detail(detail: &str) -> Option<usize> {
    let body: serde_json::Value = serde_json::from_str(detail).ok()?;
    let error = body.get("error").unwrap_or(&body);
    let error_type = error
        .get("type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let message = error
        .get("message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let typed_overflow = error_type.contains("context") && error_type.contains("exceed");
    let described_overflow = message.contains("context")
        && (message.contains("exceed") || message.contains("too large"));
    if !typed_overflow && !described_overflow {
        return None;
    }
    error
        .get("n_ctx")
        .and_then(serde_json::Value::as_u64)
        .and_then(|window| usize::try_from(window).ok())
        .filter(|window| *window > 0)
}

impl Club for HttpClub {
    fn supports_formation_budget(&self) -> bool {
        true
    }
    fn bind_run_identity(&self, _effort: Option<&str>) -> Result<(), String> {
        Ok(())
    }

    fn respond(&self, prompt: &str) -> Result<String, String> {
        match self.chat(&[ChatMsg::user(prompt)], &[])? {
            ClubReply::Text(t) => Ok(t),
            ClubReply::Calls(_) => Err("club requested a tool with no tools offered".to_string()),
        }
    }

    fn label(&self) -> &str {
        &self.name
    }

    fn env_namespace(&self) -> Option<&str> {
        Some(&self.env_prefix)
    }

    fn supports_exact_launch_model(&self, model: &str) -> bool {
        !self.follow_backend
            && self
                .model
                .lock()
                .ok()
                .is_some_and(|current| current.as_deref() == Some(model))
    }

    fn resolved_model_defaults(&self) -> serde_json::Value {
        let mut budgets = model_defaults::budgets(
            &self.model_identity().unwrap_or_default(),
            self.env_prefix(),
        );
        if self.cli_model {
            budgets["model_source"] = serde_json::json!("cli");
        }
        if let Some(effort) = self.effort_override.lock().ok().and_then(|g| g.clone()) {
            budgets["reasoning_effort"] = serde_json::json!(effort);
            budgets["reasoning_effort_source"] = serde_json::json!("env");
        }
        budgets
    }

    /// Reachable iff the OpenAI-compatible endpoint answers `GET /models`. Bounded
    /// by `is_ready`'s short fixed timeout, so the bag prober never stalls on a
    /// dead box. A quota-exhausted link reports unavailable without a probe: the
    /// endpoint would answer `/models` fine, but every chat is a guaranteed 429
    /// until its window resets, so for routing purposes it's down.
    fn is_available(&self) -> bool {
        if self.quota_gate_remaining().is_some() {
            return false;
        }
        self.is_ready()
    }

    fn warm_up(&self) {
        // Probe window/capability once so the first paid hop does not pay
        // cold `/models` + TLS setup on the operator's Enter key.
        self.ensure_metadata();
    }

    fn prewarm(self: Arc<Self>) {
        // Only before anything is known: a fresh or published window needs no
        // early probe, and one already in flight is enough.
        if self.metadata.lock().map(|g| g.is_some()).unwrap_or(true) {
            return;
        }
        let Ok(mut slot) = self.early_probe.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        let club = Arc::clone(&self);
        if let Ok(probe) = std::thread::Builder::new()
            .name("angel-club-prewarm".into())
            .spawn(move || club.probe_metadata())
        {
            *slot = Some(probe);
        }
    }

    fn quota_cooldown(&self) -> Option<Duration> {
        self.quota_gate_remaining().map(|(left, _)| left)
    }

    /// The live checkpoint id, once learned — only for clubs that follow their
    /// backend (fleet endpoints); env-pinned and catalog clubs return `None`
    /// so their configured alias/label stays authoritative.
    fn live_model_name(&self) -> Option<String> {
        if !self.follow_backend {
            return None;
        }
        self.model
            .lock()
            .ok()
            .and_then(|g| g.as_ref().filter(|s| !s.trim().is_empty()).cloned())
    }

    fn model_identity(&self) -> Option<String> {
        self.model
            .lock()
            .ok()
            .and_then(|model| model.as_ref().filter(|id| !id.trim().is_empty()).cloned())
    }

    /// HTTP routes expose their configured process-level hint as read-only. The
    /// picker deliberately cannot mutate it because a global env write could
    /// change another club or a multi-hop turn already in flight.
    fn reasoning_effort(&self) -> Option<String> {
        if effort_snapshot_enabled() {
            let snap = self.effort_snapshot_load();
            // Only *declared* incapability hides the effort.
            if snap.gate_reason.is_some() {
                return None;
            }
            return snap.override_effort.or(snap.env_effort).or_else(|| {
                (snap.dialect == ReasoningDialect::GlmThinking)
                    .then(|| self.glm_flash_idle_effort())
                    .flatten()
            });
        }
        // Only *declared* incapability hides the effort: a backend rejection or
        // a catalog "no" (OpenAI spelling; a GLM/Qwen dialect is itself truth).
        if self
            .reasoning_gate_reason(self.resolve_reasoning_dialect())
            .is_some()
        {
            return None;
        }
        // The operator's THINK-deck override wins over the env fallback.
        if let Some(over) = self.effort_override.lock().ok().and_then(|g| g.clone()) {
            return Some(over);
        }
        // Process-lifetime env cache: this runs on the draw path every frame.
        self.effort_env_read().or_else(|| {
            (self.resolve_reasoning_dialect() == ReasoningDialect::GlmThinking)
                .then(|| self.glm_flash_idle_effort())
                .flatten()
        })
    }

    /// The THINK ladder the agent panel offers for this club, in the club's
    /// resolved dialect. Empty only on *declared* incapability — a backend that
    /// rejected the field, or a catalog "no" under the default OpenAI spelling.
    /// Unknown capability offers the ladder: the deck lights up, and a strict
    /// server corrects a wrong guess on the first turn. A cached read only
    /// (mirrors [`reasoning_effort`](Club::reasoning_effort)), never a probe.
    fn reasoning_levels(&self) -> &[String] {
        static OPENAI_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        static GROK_46_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        static KIMI_K3_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        static DEEPSEEK_V4_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        static GLM_BINARY_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        static GLM_LOCKED_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        static QWEN_THINKING_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        static QWEN4_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        static LOCAL_DEEPSEEK_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

        let (dialect, gated) = if effort_snapshot_enabled() {
            let snap = self.effort_snapshot_load();
            (snap.dialect, snap.gate_reason.is_some())
        } else {
            let dialect = self.resolve_reasoning_dialect();
            (dialect, self.reasoning_gate_reason(dialect).is_some())
        };
        if gated {
            return &[];
        }
        if let Some(levels) = self
            .local_catalog_entry()
            .and_then(|entry| entry.levels.as_deref())
        {
            return levels;
        }
        if let Some(levels) = self.local_reasoning_profile.levels() {
            return LOCAL_DEEPSEEK_LEVELS
                .get_or_init(|| levels.iter().map(|level| (*level).to_string()).collect());
        }
        let model_l = self.model_id_cached().unwrap_or_default().to_ascii_lowercase();
        match dialect {
            ReasoningDialect::OpenAiEffort
                if is_kimi_k3_model(&model_l) || is_muse_spark_model(&model_l) =>
            {
                KIMI_K3_LEVELS.get_or_init(|| {
                    KIMI_K3_HTTP_EFFORT_LEVELS
                        .iter()
                        .map(|level| (*level).to_string())
                        .collect()
                })
            }
            ReasoningDialect::OpenAiEffort if is_grok_xhigh_model(&model_l) => {
                GROK_46_LEVELS.get_or_init(|| {
                    GROK_46_HTTP_EFFORT_LEVELS.map(str::to_owned).into()
                })
            }
            ReasoningDialect::OpenAiEffort if is_deepseek_v4_model(&model_l) => DEEPSEEK_V4_LEVELS
                .get_or_init(|| {
                    DEEPSEEK_V4_HTTP_EFFORT_LEVELS
                        .iter()
                        .map(|level| (*level).to_string())
                        .collect()
                }),
            ReasoningDialect::OpenAiEffort if is_qwen4_model(&model_l) => QWEN4_LEVELS
                .get_or_init(|| {
                    QWEN4_HTTP_EFFORT_LEVELS
                        .iter()
                        .map(|level| (*level).to_string())
                        .collect()
                }),
            ReasoningDialect::OpenAiEffort => OPENAI_LEVELS
                .get_or_init(|| HTTP_EFFORT_LEVELS.map(str::to_owned).into()),
            ReasoningDialect::GlmThinking if glm_thinking_locked_on(&model_l) => GLM_LOCKED_LEVELS
                .get_or_init(|| {
                    GLM_LOCKED_HTTP_EFFORT_LEVELS
                        .iter()
                        .map(|s| s.to_string())
                        .collect()
                }),
            ReasoningDialect::GlmThinking => {
                GLM_BINARY_LEVELS.get_or_init(|| vec!["none".into(), "high".into()])
            }
            ReasoningDialect::QwenEnableThinking => {
                QWEN_THINKING_LEVELS.get_or_init(|| vec!["none".into(), "high".into()])
            }
        }
    }

    fn set_reasoning_effort(&self, requested: &str) -> Option<String> {
        let canonical = self
            .reasoning_levels()
            .iter()
            .find(|level| level.eq_ignore_ascii_case(requested.trim()))?
            .clone();
        if let Ok(mut g) = self.effort_override.lock() {
            *g = Some(canonical.clone());
        }
        self.route_state_revision.fetch_add(1, Ordering::Relaxed);
        Some(canonical)
    }

    fn effort_gate_usage(&self) -> EffortGateUsage {
        self.effort_gate
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn route_metadata(&self) -> RouteMetadata {
        let (output_budget, output_budget_provenance) = self.output_budget_policy();
        // Declared capability is the *provider's* contract for this route, so it
        // requires a route we can identify as the provider's plus an exact family
        // id. A local/fleet serve reusing a DeepSeek id declares nothing and
        // keeps its own text-only identity, and a club that merely looks
        // DeepSeek by name never inherits the cloud model's capabilities.
        let model_l = self
            .model
            .lock()
            .ok()
            .and_then(|model| model.as_ref().map(|id| id.to_ascii_lowercase()))
            .unwrap_or_default();
        let input_modalities = if !self.images_ok() {
            vec!["text".to_string()]
        } else if self.is_deepseek_v4_provider_route(&model_l)
            || self.is_glm_provider_route(&model_l)
            || self.is_kimi_provider_route(&model_l)
            || self.is_meta_provider_route(&model_l)
            || self.is_anthropic_provider_route(&model_l)
            || self.is_gemini_provider_route(&model_l)
            || self.is_grok_provider_route(&model_l)
            || self.is_openai_provider_route(&model_l)
            || is_qwen4_model(&model_l)
        {
            let base = model_l.rsplit('/').next().unwrap_or(&model_l);
            static_model_input_modalities(base)
                .map(|modalities| modalities.iter().map(|m| (*m).to_string()).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        RouteMetadata {
            context_window: self
                .local_catalog_entry()
                .and_then(|entry| entry.capabilities.0)
                .map(|n| n as u64),
            output_budget,
            output_budget_provenance,
            input_modalities,
            ..RouteMetadata::default()
        }
    }

    fn header_route_metadata(&self) -> RouteMetadata {
        RouteMetadata {
            context_window: self
                .local_catalog_entry()
                .and_then(|entry| entry.capabilities.0)
                .map(|n| n as u64),
            ..Default::default()
        }
    }

    fn route_state_revision(&self) -> u64 {
        // The frame path must stay lock- and allocation-free. Product environment
        // controls are startup configuration; live model, capability, and effort
        // mutations increment this revision at their publication sites.
        self.route_state_revision.load(Ordering::Relaxed)
            + u64::from(
                self.local_mode
                    .as_ref()
                    .is_some_and(|(_, c)| c.entries.get().is_some()),
            )
    }

    fn metadata(&self) -> Option<Metadata> {
        self.ensure_metadata();
        self.metadata.lock().ok().and_then(|g| *g).map(|(m, _)| m)
    }

    fn metadata_cached(&self) -> Option<Metadata> {
        self.metadata.lock().ok().and_then(|g| *g).map(|(m, _)| m)
    }

    fn usage_accounting(&self) -> super::AccountingView {
        self.accounting.view()
    }

    fn token_usage(&self) -> Option<TokenUsage> {
        // Lock-free: the Agent bay meter asks this every frame.
        let stats = self.usage.load();
        (stats.turns > 0).then_some(stats)
    }

    fn cache_usage(&self) -> CacheUsage {
        self.cache_usage.load()
    }

    fn prompt_cache_capable(&self) -> bool {
        self.backend_prompt_cache_capable()
    }

    fn provider_compaction_budget(&self) -> Option<usize> {
        let model_l = self
            .model
            .lock()
            .ok()
            .and_then(|model| model.as_ref().map(|id| id.to_ascii_lowercase()))
            .unwrap_or_default();
        self.is_deepseek_v4_provider_route(&model_l)
            .then_some(DEEPSEEK_HARNESS_COMPACTION_BUDGET)
    }

    fn truncation_usage(&self) -> TruncationUsage {
        self.truncation
            .lock()
            .map(|stats| *stats)
            .unwrap_or_default()
    }

    fn chat(&self, messages: &[ChatMsg], tools: &[ToolDef]) -> Result<ClubReply, String> {
        self.chat_with_effort(messages, tools, None)
    }

    fn chat_with_effort(
        &self,
        messages: &[ChatMsg],
        tools: &[ToolDef],
        effort: Option<&str>,
    ) -> Result<ClubReply, String> {
        let _calibration = model_defaults::pin_request();
        set_pending_tool_reasoning(None);
        set_pending_tool_content(None);
        // Judge consult for metered, tool-less asks (fail-open, cached,
        // latency-bounded — see `provision.rs`). Staged, then consumed by the
        // body build below.
        if self.caveman_candidate
            && tools.is_empty()
            && let Some(d) = judge_directive(&self.name, messages)
            && let Ok(mut g) = self.provision_directive.lock()
        {
            *g = Some(d);
        }
        let (body, budget) = self.build_body_and_budget(messages, tools, false, effort)?;
        let sent = body.get("max_tokens").and_then(|v| v.as_u64());
        let carried_reasoning = Self::body_carries_reasoning(&body);
        let carried_tool_images = Self::body_carries_tool_images(&body);
        let carried_images = Self::body_carries_images(&body);
        let first = self.chat_body(body, tools);
        match &first {
            Err(e) if e.as_str() == TRUNCATED_OUTPUT_ERR => {}
            // The model produced reasoning but no answer (raw ` ` stream or a
            // `reasoning_content` field with empty content). One bounded,
            // history-preserving recovery: re-ask with a direct-answer
            // reminder. A second reasoning-only reply fails closed with the
            // original error — no recursion, no unbounded resend.
            Err(e) if e.as_str() == EMPTY_REPLY_REASONING_ONLY_ERR => {
                if !reasoning_only_retry_enabled() {
                    return first;
                }
                let Ok(mut retry) = self.build_body_with_effort(messages, tools, false, effort)
                else {
                    return first;
                };
                append_reasoning_only_cue(&mut retry, tools.is_empty());
                eprintln!(
                    "[club:{}] reply was reasoning-only — retrying with its ⠭ cue",
                    self.name
                );
                return self.chat_body(retry, tools);
            }
            // A strict backend rejecting the reasoning field is capability
            // truth, not a model failure: learn it once, then re-enter with the
            // full ladder intact — the learned gate guarantees the rebuilt body
            // can't re-offend, so this recursion is depth-one.
            Err(e) if self.learn_reasoning_rejection(e, carried_reasoning) => {
                return self.chat_with_effort(messages, tools, effort);
            }
            Err(e) if self.learn_tool_image_rejection(e, carried_tool_images) => {
                return self.chat_with_effort(messages, tools, effort);
            }
            // Same shape for image parts: a text-only endpoint rejecting the
            // multimodal part is capability truth, not a model failure. Learn
            // once, then re-enter — the rebuilt body drops every image part,
            // so this recursion is depth-one.
            Err(e) if self.learn_image_rejection(e, carried_images) => {
                return self.chat_with_effort(messages, tools, effort);
            }
            _ => return first,
        }
        // Truncation recovery: only unusable output (typically a half-written tool
        // call) reaches this seam. Only inferred defaults gain output room,
        // bounded by the existing resend count/maximum. Explicit operator caps
        // and provider-native limits are never enlarged.
        let schedule = budget.retry_schedule(sent);
        for (retry_index, escalated) in schedule.iter().copied().enumerate() {
            eprintln!(
                "[club:{}] output truncated at max_tokens={} — retry {}/{} at {escalated}",
                self.name,
                sent.unwrap_or(0),
                retry_index + 1,
                schedule.len()
            );
            let Ok(mut retry) = self.build_body_with_effort(messages, tools, false, effort) else {
                self.record_truncation(retry_index, false);
                return Err(self.truncation_policy(sent).incomplete_message());
            };
            retry["max_tokens"] = serde_json::json!(escalated);
            match self.chat_body(retry, tools) {
                Ok(reply) => {
                    self.record_truncation(retry_index + 1, true);
                    self.learn_output_budget(escalated);
                    return Ok(reply);
                }
                Err(error) if error == TRUNCATED_OUTPUT_ERR => continue,
                // A transport/auth/config failure is not output-cap evidence.
                // Preserve the original deterministic truncation error and stop.
                Err(_) => {
                    self.record_truncation(retry_index + 1, false);
                    return Err(self.truncation_policy(sent).incomplete_message());
                }
            }
        }
        self.record_truncation(schedule.len(), false);
        Err(self.truncation_policy(sent).incomplete_message())
    }

    fn chat_streaming(
        &self,
        messages: &[ChatMsg],
        tools: &[ToolDef],
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(StreamDelta),
    ) -> Result<ClubReply, String> {
        self.chat_streaming_with_effort(messages, tools, None, cancel, on_delta)
    }

    fn chat_streaming_with_effort(
        &self,
        messages: &[ChatMsg],
        tools: &[ToolDef],
        effort: Option<&str>,
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(StreamDelta),
    ) -> Result<ClubReply, String> {
        self.chat_streaming_captured(messages, tools, effort, None, cancel, on_delta)
    }

    fn chat_streaming_captured(
        &self,
        messages: &[ChatMsg],
        tools: &[ToolDef],
        effort: Option<&str>,
        origin: Option<(&str, &'static str)>,
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(StreamDelta),
    ) -> Result<ClubReply, String> {
        let _calibration = model_defaults::pin_request();
        set_pending_tool_reasoning(None);
        set_pending_tool_content(None);
        if self.caveman_candidate
            && tools.is_empty()
            && let Some(d) = judge_directive(&self.name, messages)
            && let Ok(mut g) = self.provision_directive.lock()
        {
            *g = Some(d);
        }
        let (body, budget) = self.build_body_and_budget(messages, tools, true, effort)?;
        if origin.is_some()
            && crate::agent::harness::run_identity::wire_effort(&body) == serde_json::json!("none")
        {
            return Err("requested effort cannot be serialized for this route".into());
        }
        let sent = body.get("max_tokens").and_then(|v| v.as_u64());
        let carried_reasoning = Self::body_carries_reasoning(&body);
        let carried_tool_images = Self::body_carries_tool_images(&body);
        let carried_images = Self::body_carries_images(&body);
        // Track whether any visible content reached the caller: an already-emitted
        // stream can't be replayed without duplicating output, so the retry below
        // only fires on a stream that produced nothing — the same rule
        // [`FallbackClub`] applies before routing around a failure.
        let mut emitted = false;
        let mut wrapped = |d: StreamDelta| {
            if matches!(d, StreamDelta::Content(_)) {
                emitted = true;
            }
            on_delta(d);
        };
        let first = self.stream_body_origin(body, tools, cancel, &mut wrapped, origin);
        match &first {
            Err(e) if e.as_str() == TRUNCATED_OUTPUT_ERR && !emitted => {}
            Err(e) if e.as_str() == TRUNCATED_OUTPUT_ERR => {
                self.record_truncation(0, false);
                return Err(self.truncation_policy(sent).incomplete_message());
            }
            // Reasoning-only reply (private thinking, no visible answer): one
            // bounded re-ask with a direct-answer reminder. No visible content
            // was emitted by definition, so replaying is safe. A second
            // reasoning-only stream fails closed with its error — no recursion.
            Err(e) if !emitted && e.as_str() == EMPTY_REPLY_REASONING_ONLY_ERR => {
                if !reasoning_only_retry_enabled() {
                    return first;
                }
                let Ok(mut retry) = self.build_body_with_effort(messages, tools, true, effort)
                else {
                    return first;
                };
                append_reasoning_only_cue(&mut retry, tools.is_empty());
                eprintln!(
                    "[club:{}] stream was reasoning-only — retrying with its ⠭ cue",
                    self.name
                );
                let mut retry_wrapped = |delta: StreamDelta| on_delta(delta);
                return self.stream_body_origin(retry, tools, cancel, &mut retry_wrapped, origin);
            }
            Err(e) if !emitted && e.as_str() == GLM_RUNAWAY_REASONING_ERR => {
                let mut last_err = first;
                let model_l = self.model_id_cached().unwrap_or_default().to_ascii_lowercase();
                let is_glm_or_qwen4 = model_l.contains("glm") || is_qwen4_model(&model_l);
                for attempt in 1..=2usize {
                    let require_tool = is_glm_or_qwen4
                        && !tools.is_empty()
                        && (messages.len() <= 10 || attempt >= 2);
                    let retry_effort = runaway_retry_effort(&model_l, effort, attempt);
                    let Ok(mut retry) =
                        self.build_body_with_effort(messages, tools, true, retry_effort)
                    else {
                        return last_err;
                    };
                    append_glm_runaway_cue(&mut retry, attempt, require_tool);
                    eprintln!(
                        "[club:{}] runaway/looping reasoning aborted — retry {}/2 (require_tool={}, effort={:?})",
                        self.name, attempt, require_tool, retry_effort
                    );
                    let mut retry_emitted = false;
                    let mut retry_wrapped = |delta: StreamDelta| {
                        if matches!(delta, StreamDelta::Content(_)) {
                            retry_emitted = true;
                        }
                        on_delta(delta);
                    };
                    let res =
                        self.stream_body_origin(retry, tools, cancel, &mut retry_wrapped, origin);
                    match &res {
                        Err(re) if !retry_emitted && re.as_str() == GLM_RUNAWAY_REASONING_ERR && attempt < 2 => {
                            last_err = res;
                            continue;
                        }
                        _ => return res,
                    }
                }
                return last_err;
            }
            // A rejection arrives before any SSE byte, so `!emitted` holds and
            // a re-entry duplicates nothing. Learn once; the rebuilt body drops
            // the field, so the recursion is depth-one.
            Err(e)
                if origin.is_none()
                    && !emitted
                    && self.learn_reasoning_rejection(e, carried_reasoning) =>
            {
                return self
                    .chat_streaming_captured(messages, tools, effort, origin, cancel, on_delta);
            }
            Err(e)
                if !emitted && self.learn_tool_image_rejection(e, carried_tool_images) =>
            {
                return self
                    .chat_streaming_captured(messages, tools, effort, origin, cancel, on_delta);
            }
            Err(e) if !emitted && self.learn_image_rejection(e, carried_images) => {
                return self
                    .chat_streaming_captured(messages, tools, effort, origin, cancel, on_delta);
            }
            _ => return first,
        }
        let schedule = budget.retry_schedule(sent);
        for (retry_index, escalated) in schedule.iter().copied().enumerate() {
            eprintln!(
                "[club:{}] output truncated at max_tokens={} — streaming retry {}/{} at {escalated}",
                self.name,
                sent.unwrap_or(0),
                retry_index + 1,
                schedule.len()
            );
            let Ok(mut retry) = self.build_body_with_effort(messages, tools, true, effort) else {
                self.record_truncation(retry_index, false);
                return Err(self.truncation_policy(sent).incomplete_message());
            };
            retry["max_tokens"] = serde_json::json!(escalated);
            let mut retry_emitted = false;
            let retry_result = {
                let mut wrapped_retry = |delta: StreamDelta| {
                    if matches!(delta, StreamDelta::Content(_)) {
                        retry_emitted = true;
                    }
                    on_delta(delta);
                };
                self.stream_body_origin(retry, tools, cancel, &mut wrapped_retry, origin)
            };
            match retry_result {
                Ok(reply) => {
                    self.record_truncation(retry_index + 1, true);
                    self.learn_output_budget(escalated);
                    return Ok(reply);
                }
                Err(error) if error == TRUNCATED_OUTPUT_ERR && !retry_emitted => continue,
                // Never replay after any visible retry output; doing so would
                // duplicate a partial answer in the live transcript.
                Err(_) => {
                    self.record_truncation(retry_index + 1, false);
                    return Err(self.truncation_policy(sent).incomplete_message());
                }
            }
        }
        self.record_truncation(schedule.len(), false);
        Err(self.truncation_policy(sent).incomplete_message())
    }
}

// Record actual controls even for ordinary adaptive/per-call requests, whose
// origin is not explicitly supplied. Table provenance must not claim an effort
// that was not sent.
pub(super) fn attribute_wire_effort(defaults: &mut serde_json::Value, body: &serde_json::Value) {
    let wire = crate::agent::harness::run_identity::wire_effort(body);
    let effective = body.get("reasoning_effort").cloned().unwrap_or_else(|| wire.clone());
    if defaults["reasoning_effort"] != effective {
        defaults["reasoning_effort_source"] = serde_json::json!("wire");
    }
    defaults["reasoning_effort"] = effective;
    defaults["resolved_reasoning_effort"] = wire;
}

impl HttpClub {
    /// One buffered chat round: POST an already-built body and decode the reply.
    /// Observe only the final serialized controls, never prompt or credential fields.
    pub(crate) fn bind_wire_identity(&self, body: &serde_json::Value) -> Result<(), String> {
        self.bind_wire_identity_origin(body, None)
    }

    fn bind_wire_identity_origin(
        &self,
        body: &serde_json::Value,
        origin: Option<(&str, &'static str)>,
    ) -> Result<(), String> {
        let mut defaults = self.resolved_model_defaults();
        attribute_wire_effort(&mut defaults, body);
        if let Some((requested, source)) = origin {
            defaults["requested_reasoning_effort"] = serde_json::json!(requested);
            defaults["resolved_reasoning_effort"] =
                crate::agent::harness::run_identity::wire_effort(body);
            defaults["reasoning_effort"] = defaults["resolved_reasoning_effort"].clone();
            defaults["reasoning_effort_source"] = serde_json::json!(source);
        }
        crate::agent::harness::run_identity::prepare_model_defaults(defaults);
        crate::agent::harness::run_identity::bind(
            crate::agent::harness::run_identity::Model {
                club: self.label().into(),
                id: body["model"].as_str().unwrap_or("unbound").into(),
                base_url: crate::agent::harness::run_identity::endpoint_identity(&self.base_url),
                driver: self.label().into(),
            },
            crate::agent::harness::run_identity::wire_effort(body),
            body.get("max_completion_tokens")
                .or_else(|| body.get("max_tokens"))
                .cloned()
                .unwrap_or_else(|| serde_json::json!("provider-native")),
        )
    }

    /// Split from [`Club::chat`] (whose body this was, verbatim) so the truncation
    /// retry can re-send an escalated body while an untruncated request stays
    /// byte-identical to before.
    fn chat_body(&self, body: serde_json::Value, tools: &[ToolDef]) -> Result<ClubReply, String> {
        let sent = body.get("max_tokens").and_then(|value| value.as_u64());
        let replay_private_reasoning = body
            .get("model")
            .and_then(|model| model.as_str())
            .is_some_and(|model| self.replays_private_reasoning(model));
        let v = self.post_chat(body)?;
        // Validate the response shape rather than silently treating a malformed
        // or empty body as a blank reply (which shows up as Angel saying nothing).
        let choice = match v["choices"].as_array().and_then(|c| c.first()) {
            Some(choice) => choice,
            None => {
                return Err(format!(
                    "club returned no choices — {}",
                    truncate_json(&v, 200)
                ));
            }
        };
        // A cut-off reply is only safe to keep when it's plain prose: a truncated
        // tool call (structured or prose-wrapped) has half-written args, so those
        // paths always fail closed. Prose is kept for `keep_truncated` links and
        // errors otherwise — computed here, acted on after we know the shape.
        let truncated = choice.get("finish_reason").and_then(|v| v.as_str()) == Some("length");
        let msg = &choice["message"];

        if let Some(tcs) = msg["tool_calls"].as_array() {
            self.remember_gemini_signatures(
                tcs.iter()
                    .filter_map(|tc| {
                        let id = tc["id"].as_str().filter(|id| !id.is_empty())?;
                        let extra = tc.get("extra_content").filter(|x| !x.is_null())?;
                        Some((id.to_string(), extra.clone()))
                    })
                    .collect(),
            );
            let calls: Vec<ToolCall> = tcs
                .iter()
                .enumerate()
                .filter_map(|(idx, tc)| {
                    let id = tc["id"]
                        .as_str()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("call_{idx}"));
                    let name = tc["function"]["name"]
                        .as_str()
                        .or_else(|| tc["name"].as_str())?
                        .to_string();
                    let raw_val = if !tc["function"]["arguments"].is_null() {
                        &tc["function"]["arguments"]
                    } else {
                        &tc["arguments"]
                    };
                    let raw = if let Some(s) = raw_val.as_str() {
                        s.to_string()
                    } else if raw_val.is_object() || raw_val.is_array() {
                        raw_val.to_string()
                    } else {
                        "{}".to_string()
                    };
                    let args = parsed_tool_args(&id, &raw);
                    Some(ToolCall { id, name, args })
                })
                .collect();
            if !calls.is_empty() {
                if truncated {
                    return Err(TRUNCATED_OUTPUT_ERR.to_string());
                }
                let reasoning = response_reasoning(msg)
                    .filter(|reasoning| !reasoning.is_empty())
                    .filter(|reasoning| reasoning.len() <= TOOL_REASONING_RECEIPT_MAX_BYTES)
                    .map(str::to_string);
                set_pending_tool_reasoning(replay_private_reasoning.then_some(reasoning).flatten());
                let content = msg["content"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string);
                set_pending_tool_content(content);
                return Ok(ClubReply::Calls(calls));
            }
        }

        // No structured tool calls — but recover one the model wrote into the text
        // (explicit wrappers only) before treating the content as a final answer.
        // Only when tools were actually offered: a tool-less request (swarm/deli
        // workers) can't execute anything, so wrapper-looking text stays prose.
        let raw_content = msg["content"].as_str().unwrap_or("");
        // Local R1/Qwen3 distills can carry the whole ` ` marker dialect
        // inside `content` (no protocol `reasoning_content`). Split it so the
        // answer is clean and chain-of-thought never becomes reply text or
        // persisted history. The reasoning half is private and, matching how
        // protocol reasoning on plain-text replies is treated, is not
        // surfaced here. Kill-switch: ANGEL_REASONING_MARKERS=0.
        let mut marker_reasoning = String::new();
        let content: std::borrow::Cow<'_, str> =
            if response_reasoning(msg).is_some() || !marker_splitting_enabled() {
                std::borrow::Cow::Borrowed(raw_content)
            } else {
                let sp = split_marker_text(raw_content);
                marker_reasoning = sp.reasoning;
                std::borrow::Cow::Owned(sp.content)
            };
        let protocol_reasoning = response_reasoning(msg)
            .filter(|reasoning| !reasoning.is_empty())
            .filter(|reasoning| reasoning.len() <= TOOL_REASONING_RECEIPT_MAX_BYTES)
            .map(str::to_string);
        if !tools.is_empty() {
            let recovered = extract_prose_tool_calls(&content);
            if !recovered.is_empty() {
                if truncated {
                    return Err(TRUNCATED_OUTPUT_ERR.to_string());
                }
                set_pending_tool_reasoning(
                    replay_private_reasoning
                        .then_some(protocol_reasoning)
                        .flatten(),
                );
                return Ok(ClubReply::Calls(recovered));
            }
        }
        // No tool calls: expect text. An empty answer here means the turn would
        // render as a blank reply, so surface it as an error the user can see
        // (and the harness can retry) instead.
        if content.trim().is_empty() {
            let protocol_reasoning = response_reasoning(msg).is_some_and(|r| !r.trim().is_empty());
            return Err(if truncated {
                TRUNCATED_OUTPUT_ERR.to_string()
            } else if !marker_reasoning.is_empty() || protocol_reasoning {
                // Reasoning-only reply: the caller makes one bounded
                // direct-answer retry before failing closed.
                EMPTY_REPLY_REASONING_ONLY_ERR.to_string()
            } else {
                "club returned an empty reply (no text and no tool calls)".to_string()
            });
        }
        // Cut off at the token cap but we have usable prose: a fail-closed club
        // surfaces the error (the caller retries / shrinks the request); a SOTA
        // link keeps the partial draft as material, marked so it's never mistaken
        // for a complete answer.
        if truncated && !self.keep_truncated {
            return Err(TRUNCATED_OUTPUT_ERR.to_string());
        }
        // DeepSeek's thinking mode wants every reasoned turn back while tools
        // are offered, final answers included, and a self-hosted serve renders
        // an answer's reasoning into its prefix too.
        set_pending_tool_reasoning(
            replay_private_reasoning
                .then_some(protocol_reasoning)
                .flatten(),
        );
        if truncated {
            self.record_retained_truncation();
            return Ok(ClubReply::Text(mark_truncated(
                &content,
                self.truncation_policy(sent),
            )));
        }
        Ok(ClubReply::Text(content.into_owned()))
    }

    /// One streaming chat round: POST an already-built body and forward deltas.
    /// Split from [`Club::chat_streaming`] (whose body this was, verbatim) for the
    /// same reason as [`Self::chat_body`].
    fn stream_body(
        &self,
        body: serde_json::Value,
        tools: &[ToolDef],
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(StreamDelta),
    ) -> Result<ClubReply, String> {
        // TTSR: opt-in stream rules. With none configured (the default) the
        // attempt loop below is a single `is_empty()` short-circuit, so the
        // hot path is untouched.
        self.stream_body_with_rules(
            body,
            tools,
            cancel,
            on_delta,
            &crate::agent::stream_rules::StreamRules::global(),
        )
    }

    fn stream_body_origin(
        &self,
        body: serde_json::Value,
        tools: &[ToolDef],
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(StreamDelta),
        origin: Option<(&str, &'static str)>,
    ) -> Result<ClubReply, String> {
        if origin.is_none() {
            return self.stream_body(body, tools, cancel, on_delta);
        }
        self.stream_body_with_rules_origin(
            body,
            tools,
            cancel,
            on_delta,
            &crate::agent::stream_rules::StreamRules::global(),
            origin,
        )
    }

    /// [`Self::stream_body`] with the TTSR rule set passed explicitly. Only the
    /// wrapper above and tests call this: tests supply isolated rules instead
    /// of racing the process-wide, file-backed snapshot.
    fn stream_body_with_rules(
        &self,
        body: serde_json::Value,
        tools: &[ToolDef],
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(StreamDelta),
        rules: &crate::agent::stream_rules::StreamRules,
    ) -> Result<ClubReply, String> {
        self.stream_body_with_rules_origin(body, tools, cancel, on_delta, rules, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn stream_body_with_rules_origin(
        &self,
        body: serde_json::Value,
        tools: &[ToolDef],
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(StreamDelta),
        rules: &crate::agent::stream_rules::StreamRules,
        origin: Option<(&str, &'static str)>,
    ) -> Result<ClubReply, String> {
        let model = body["model"].as_str().unwrap_or_default().to_string();
        let wire = super::wire_log::WireCall::new(&self.name, &model, "chat");
        let result = self.stream_body_observed(body, tools, cancel, on_delta, rules, &wire, origin);
        wire.finish(&result);
        result
    }

    /// The streaming round itself; `wire` observes it (see [`super::wire_log`]).
    #[allow(clippy::too_many_arguments)]
    fn stream_body_observed(
        &self,
        body: serde_json::Value,
        tools: &[ToolDef],
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(StreamDelta),
        rules: &crate::agent::stream_rules::StreamRules,
        wire: &super::wire_log::WireCall,
        origin: Option<(&str, &'static str)>,
    ) -> Result<ClubReply, String> {
        std::thread::scope(|scope| {
            use std::io::Read as _;
            let sent = body.get("max_tokens").and_then(|value| value.as_u64());
            let model_l_obs = body
                .get("model")
                .and_then(|model| model.as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let replay_private_reasoning = !model_l_obs.is_empty()
                && self.replays_private_reasoning(&model_l_obs);
            let is_glm_obs = self.is_glm_provider_route(&model_l_obs);
            let is_qwen4_obs = is_qwen4_model(&model_l_obs);
            let runaway_retries = glm_runaway_retry_count(&body);
            let is_hop1_obs = !tools.is_empty()
                && !body.get("messages").and_then(|m| m.as_array()).is_some_and(|ms| {
                    ms.iter()
                        .any(|m| m.get("role").and_then(|r| r.as_str()) == Some("tool"))
                });
            let glm_think_abort_secs = if is_glm_obs {
                let base = if is_hop1_obs {
                    let h1 = glm_hop1_think_abort_secs();
                    if h1 > 0 { h1 } else { glm_hop_think_abort_secs() }
                } else {
                    glm_hop_think_abort_secs()
                };
                glm_think_abort_budget_secs(base, runaway_retries)
            } else if is_qwen4_obs {
                let base = qwen4_low_effort_think_abort_secs(is_hop1_obs, &body);
                if base == 0 {
                    0
                } else if runaway_retries == 0 {
                    base
                } else if runaway_retries == 1 {
                    base.min(60)
                } else {
                    base.max(120)
                }
            } else {
                0
            };
            let glm_loop_guard = if is_glm_obs {
                glm_reasoning_loop_guard_enabled()
            } else {
                universal_reasoning_loop_guard_enabled()
            };
            // No clock on a live stream: a model thinking behind keep-alives or a
            // quiet socket is never cut. The stream ends when the server ends it,
            // or when the operator cancels (which aborts the socket at once).
            // Per-line cap: a server that drips bytes without ever sending `\n` would
            // otherwise grow the line buffer without bound (OOM).
            // Seed-once process cache — hop start no longer getenv's these knobs.
            let (max_line, max_rule_retries) = stream_hop_knobs();
            wire.arm();

            let mut body = body;
            let mut fired: std::collections::HashSet<usize> = std::collections::HashSet::new();
            let mut rule_attempts = 0usize;

            'attempt: loop {
                // Only a TTSR rule retry ever needs `body` again (to inject its
                // reminder below), and the delta loop can only trip a rule under
                // this exact predicate. When no retry is possible — the default:
                // no rules configured — encode by move instead of deep-cloning the
                // full request tree (entire history, base64 attachments, tool
                // schemas) every attempt, matching the buffered
                // [`Self::post_chat`] path.
                let can_retry = !rules.is_empty() && rule_attempts < max_rule_retries;
                let bytes = if can_retry {
                    self.encode_request_body(body.clone())?
                } else {
                    self.encode_request_body(std::mem::take(&mut body))?
                };
                let abort = ureq::AbortHandle::default();
                let _cancel_read = super::sse::CancelReadGuard::new(scope, cancel, abort.clone());
                wire.phase("request");
                let (resp, mut accounting) =
                    self.send_with_retry_origin(&bytes, Some(cancel), Some(&abort), origin)?;
                wire.phase("streaming");
                let stream_started = Instant::now();
                let mut next_loop_check_bytes: usize = 16_384;
                let mut last_heartbeat = None;
                let poolable = stream_body_poolable(&resp);
                let mut reader = BufReader::new(accounting.response_reader(resp.into_reader()));
                let mut acc = StreamAccumulator::default();
                if self.cumulative_tool_args {
                    acc = acc.with_cumulative_tool_args();
                }
                let mut usage_commit = StreamUsageCommit::from_attempt(self, accounting);
                let mut saw_data = false;
                let mut saw_done = false;
                // The terminal event arrived before the body's end: the rest
                // (the chunked terminator) still holds the connection.
                let mut tail_unread = false;
                let mut messages_stream = self
                    .messages_flavor
                    .map(deepseek_messages::StreamTranslator::new);
                let mut raw: Vec<u8> = Vec::new();
                let mut rule_tripped: Option<(usize, String)> = None;
                // A retryable TTSR attempt is speculative. The caller cannot
                // retract already-emitted text, so hold its deltas until the
                // attempt commits; a tripped rule drops them before retrying.
                // The ordinary no-rules streaming path still emits immediately.
                let mut pending_deltas = Vec::new();

                'stream: loop {
                    if cancel.load(Ordering::Relaxed) {
                        // User interrupted mid-reply: keep the text so far, drop any
                        // half-assembled tool call (its args JSON would be incomplete).
                        emit_pending_stream_deltas(&mut pending_deltas, on_delta);
                        return Ok(ClubReply::Text(acc.content));
                    }
                    raw.clear();
                    // Keep this read scope and its enclosing stream-labelled exit unchanged.
                    #[allow(clippy::never_loop)]
                    let reached_eof = loop {
                        if cancel.load(Ordering::Relaxed) {
                            emit_pending_stream_deltas(&mut pending_deltas, on_delta);
                            return Ok(ClubReply::Text(acc.content));
                        }
                        // Cap the single-line read at `max_line + 1` so an endless
                        // newline-free stream cannot grow `raw` without bound.
                        let remaining = max_line.saturating_add(1).saturating_sub(raw.len());
                        if remaining == 0 {
                            return Err(format!(
                                "stream line exceeded {max_line} bytes (ANGEL_STREAM_MAX_LINE_BYTES) \
                             — likely a non-SSE or runaway response"
                            ));
                        }
                        let read = {
                            let mut limited = (&mut reader).take(remaining as u64);
                            limited.read_until(b'\n', &mut raw)
                        };
                        if cancel.load(Ordering::Relaxed) {
                            emit_pending_stream_deltas(&mut pending_deltas, on_delta);
                            return Ok(ClubReply::Text(acc.content));
                        }
                        match read {
                            // EOF after a timed-out partial line still leaves a line
                            // to parse; an empty buffer is the real end of stream.
                            Ok(0) => break raw.is_empty(),
                            Ok(_) => break false,
                            Err(error) => {
                                // A provider may close immediately after its terminal
                                // finish chunk without an OpenAI `[DONE]` sentinel.
                                // The explicit finish reason is enough to commit.
                                if acc.finish_reason.is_some() {
                                    break 'stream;
                                }

                                // Mid-stream read error. Keep already-streamed
                                // plain text (no pending tool call), but never present
                                // the severed response as an ordinary complete answer.
                                if !acc.content.is_empty() && acc.tool_calls.is_empty() {
                                    return Err(retain_interrupted_stream(
                                        acc.content,
                                        &mut pending_deltas,
                                        on_delta,
                                    ));
                                }
                                return Err(format!(
                                    "{INCOMPLETE_STREAM_ERR}: stream read error: {error}"
                                ));
                            }
                        }
                    };
                    if reached_eof {
                        break;
                    }
                    wire.bytes(raw.len());
                    if raw.len() > max_line {
                        return Err(format!(
                            "stream line exceeded {max_line} bytes (ANGEL_STREAM_MAX_LINE_BYTES) \
                         — likely a non-SSE or runaway response"
                        ));
                    }
                    let decoded = String::from_utf8_lossy(&raw);
                    let line = decoded.trim_end_matches(['\n', '\r']);
                    let translated = messages_stream
                        .as_mut()
                        .map(|stream| stream.line(line).unwrap_or_default());
                    let line = translated.as_deref().unwrap_or(line);
                    match parse_sse_line(line) {
                        SseEvent::Done => {
                            wire.event("done");
                            saw_done = true;
                            tail_unread = true;
                            break;
                        }
                        SseEvent::Ignore => {
                            // Blank lines only separate SSE events; comments are keep-alives.
                            if !line.trim().is_empty() {
                                wire.keepalive();
                            }
                            if line.trim_start().starts_with(':') {
                                // The model already finished; only the protocol
                                // sentinel (and maybe a trailing usage frame) is
                                // missing behind the keep-alives. Commit it.
                                if acc.finish_reason.is_some() {
                                    tail_unread = true;
                                    break;
                                }
                                // A keep-alive is a live stream: a model thinking.
                                emit_stream_heartbeat(&mut last_heartbeat, on_delta);
                            }
                            continue;
                        }
                        SseEvent::Chunk(chunk) => {
                            // Error frames can carry the attempt's final usage too.
                            usage_commit.observe(&chunk);
                            if chunk.get("usage").is_some_and(serde_json::Value::is_object)
                                && let Some(usage) = usage_commit.raw_usage()
                            {
                                wire.set_usage(usage);
                            }
                            // Some servers stream an {"error":…} frame instead of a status.
                            if let Some(msg) = extract_api_error(&chunk) {
                                return Err(format!("api error: {msg}"));
                            }
                            saw_data = true;
                            let d = acc.apply_chunk(&chunk);
                            wire.event("chunk");
                            if d.model_activity {
                                match (&d.content, &d.reasoning) {
                                    (None, None) => wire.tool_frame(),
                                    (content, reasoning) => {
                                        if let Some(c) = content {
                                            wire.text(c.len());
                                        }
                                        if let Some(r) = reasoning {
                                            wire.reasoning(r.len());
                                        }
                                    }
                                }
                            }
                            if let Some(c) = d.content {
                                if can_retry {
                                    pending_deltas.push(PendingStreamDelta::Content(c));
                                } else {
                                    on_delta(StreamDelta::Content(&c));
                                }
                                // TTSR: has the answer drifted into a rule's pattern?
                                // (`can_retry` is this attempt's loop-top predicate,
                                // so a trip implies the body was cloned, not moved.)
                                if can_retry
                                    && let Some((idx, rule)) =
                                        rules.first_new_match(&acc.content, &fired)
                                {
                                    rule_tripped = Some((idx, rule.reminder.clone()));
                                    break;
                                }
                            }
                            if let Some(r) = d.reasoning {
                                if can_retry {
                                    pending_deltas.push(PendingStreamDelta::Reasoning(r));
                                } else {
                                    on_delta(StreamDelta::Reasoning(&r));
                                }
                                if acc.content.is_empty() && acc.tool_calls.is_empty() {
                                    let r_len = acc.reasoning_text().len();
                                    if glm_think_abort_secs > 0
                                        && stream_started.elapsed().as_secs() >= glm_think_abort_secs
                                    {
                                        let fam = if is_glm_obs {
                                            "GLM"
                                        } else if is_qwen4_obs {
                                            "Qwen4"
                                        } else {
                                            "model"
                                        };
                                        eprintln!(
                                            "[club:{}] {fam} {} thinking exceeded {}s ({} reasoning bytes, 0 tool frames) — aborting to act now",
                                            self.name,
                                            if is_hop1_obs { "Hop-1" } else { "single-hop" },
                                            glm_think_abort_secs,
                                            r_len
                                        );
                                        abort.abort();
                                        return Err(GLM_RUNAWAY_REASONING_ERR.to_string());
                                    }
                                    if glm_loop_guard && r_len >= next_loop_check_bytes {
                                        next_loop_check_bytes = r_len + 2_048;
                                        if detect_reasoning_repetition_loop(acc.reasoning_text()) {
                                            eprintln!(
                                                "[club:{}] streaming reasoning repetition loop detected at {} bytes — aborting",
                                                self.name, r_len
                                            );
                                            abort.abort();
                                            return Err(GLM_RUNAWAY_REASONING_ERR.to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if let Some((idx, reminder)) = rule_tripped {
                    // A stream rule matched mid-generation: inject it as a system
                    // reminder and retry the request, discarding the drifted partial.
                    // (`body` still holds the original request here — a rule only
                    // trips under `can_retry`, which encoded from a clone above.)
                    // `fired` stops the same rule from looping; `max_rule_retries`
                    // bounds the total. The reminder rides in the request body rather
                    // than being taxed onto every turn.
                    fired.insert(idx);
                    rule_attempts += 1;
                    inject_stream_reminder(&mut body, &reminder);
                    continue 'attempt;
                }

                // No terminal frame means the response is incomplete, even when
                // the server closes cleanly or has sent no model data at all.
                // Never dispatch half-assembled tool calls or commit partial prose.
                if !saw_done && acc.finish_reason.is_none() {
                    if !acc.content.is_empty() && acc.tool_calls.is_empty() {
                        return Err(retain_interrupted_stream(
                            acc.content,
                            &mut pending_deltas,
                            on_delta,
                        ));
                    }
                    return Err(if acc.tool_calls.is_empty() {
                        INCOMPLETE_STREAM_ERR.to_string()
                    } else {
                        format!("{INCOMPLETE_STREAM_ERR}; incomplete tool call discarded")
                    });
                }
                if tail_unread && poolable {
                    release_stream_tail(reader);
                }
                if let Some(usage) = messages_stream
                    .as_ref()
                    .and_then(deepseek_messages::StreamTranslator::native_usage)
                    .or_else(|| usage_commit.raw_usage())
                {
                    wire.set_usage(usage);
                }

                if acc.finish_reason.as_deref() == Some("length") {
                    // Keep cut-off *prose* for a SOTA link (nothing half-written),
                    // fail closed everywhere else.
                    if self.keep_truncated
                        && !acc.content.trim().is_empty()
                        && acc.tool_calls.is_empty()
                    {
                        self.record_retained_truncation();
                        emit_pending_stream_deltas(&mut pending_deltas, on_delta);
                        return Ok(ClubReply::Text(mark_truncated(
                            &acc.content,
                            self.truncation_policy(sent),
                        )));
                    }
                    return Err(TRUNCATED_OUTPUT_ERR.to_string());
                }
                let reasoning = acc.take_reasoning();
                // A first-party Messages seat replays its signed thinking
                // blocks verbatim, not their (by default empty) text.
                let reasoning = messages_stream
                    .as_mut()
                    .and_then(deepseek_messages::StreamTranslator::take_replay)
                    .unwrap_or(reasoning);
                let had_reasoning = !reasoning.is_empty();
                wire.set_finish_reason(acc.finish_reason.as_deref());
                self.remember_gemini_signatures(acc.tool_call_extras());
                let reply = acc.into_reply(!tools.is_empty());
                // Tool-call turns and answers alike: DeepSeek's thinking mode
                // wants every reasoned turn back while tools are offered.
                let reasoning = (!reasoning.is_empty()
                    && reasoning.len() <= TOOL_REASONING_RECEIPT_MAX_BYTES
                    && replay_private_reasoning)
                    .then_some(reasoning);
                set_pending_tool_reasoning(reasoning);
                if let ClubReply::Text(t) = &reply
                    && t.trim().is_empty()
                {
                    // A reasoning model that only thought (raw ` ` stream or
                    // a `reasoning_content` field) produced private reasoning
                    // but no answer. Distinguish it from a plain empty reply
                    // so the caller can make one bounded direct-answer retry.
                    if had_reasoning {
                        return Err(EMPTY_REPLY_REASONING_ONLY_ERR.to_string());
                    }
                    return Err(if saw_data {
                        "club returned an empty reply (no text and no tool calls)".to_string()
                    } else {
                        "club stream produced no data".to_string()
                    });
                }
                emit_pending_stream_deltas(&mut pending_deltas, on_delta);
                return Ok(reply);
            }
        })
    }
}

/// The reasoning-only retry carries its reminder as a route — `⠭⠛` (answer
/// directly) with no tools offered, `⠭⠓` (emit the tool call) with tools —
/// on a trailing user line: the prefix stays byte-identical for servers that
/// cache it, and a strict template accepts a user turn at the tail.
fn append_reasoning_only_cue(body: &mut serde_json::Value, no_tools: bool) {
    use crate::agent::harness::book::x_execution::{ANSWER_DIRECTLY, EMIT_TOOL_CALL};
    let route = if no_tools {
        ANSWER_DIRECTLY
    } else {
        EMIT_TOOL_CALL
    };
    if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
        messages.push(serde_json::json!({ "role": "user", "content": route.cells() }));
    }
}

/// Add a TTSR stream-rule reminder to the leading system block of the request
/// body, so the retried stream sees the correction. Strict Qwen chat templates
/// reject any system message after a user/assistant message, so appending the
/// reminder used to turn reasoning-only recovery into an HTTP 400. Merge into
/// the first system message when possible; otherwise insert one at the front.
/// A no-op if the body has no `messages` array (non-chat-completions shape).
fn inject_stream_reminder(body: &mut serde_json::Value, reminder: &str) {
    let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return;
    };
    let reminder = format!("[stream-rule reminder] {reminder}");
    let leading_system_content = messages.first_mut().and_then(|message| {
        if message.get("role").and_then(|role| role.as_str()) == Some("system") {
            message.get_mut("content")
        } else {
            None
        }
    });
    if let Some(content) = leading_system_content {
        match content {
            serde_json::Value::String(existing) => {
                existing.push_str("\n\n");
                existing.push_str(&reminder);
                return;
            }
            serde_json::Value::Array(parts) => {
                parts.push(serde_json::json!({ "type": "text", "text": reminder }));
                return;
            }
            _ => {}
        }
    }
    messages.insert(
        0,
        serde_json::json!({ "role": "system", "content": reminder }),
    );
}

pub(crate) fn opencode_session(base_url_lc: &str) -> Option<&'static str> {
    if !base_url_lc.contains("opencode.ai/zen") {
        return None;
    }
    static SESSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    Some(SESSION.get_or_init(|| {
        std::env::var("ANGEL_OPENCODE_SESSION")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                format!("angel-{}-{nanos:x}", std::process::id())
            })
    }))
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http_launch__tests.rs"]
mod launch_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__opencode_session_tests.rs"]
mod opencode_session_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__usage_accounting_tests.rs"]
mod usage_accounting_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__usage_projection_tests.rs"]
mod usage_projection_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__native_usage_contract_fixture_tests.rs"]
mod native_usage_contract_fixture_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__supplemental_chat_usage_fixture_tests.rs"]
mod supplemental_chat_usage_fixture_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__trajectory_byte_tests.rs"]
mod trajectory_byte_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__prefix_stability_tests.rs"]
mod prefix_stability_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__glm_image_recovery_tests.rs"]
mod glm_image_recovery_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__dead_peer_tests.rs"]
mod dead_peer_tests;

#[cfg(test)]
#[path = "../../../../tests/cockpit/club/http__reservation_tests.rs"]
mod reservation_tests;
