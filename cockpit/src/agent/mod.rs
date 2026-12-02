//! The model runtime: harness, tools, providers, sandbox, and edit plumbing.

pub(crate) mod advisor;
pub(crate) mod agy_acp;
pub(crate) mod approval;
pub(crate) mod backplane;
pub(crate) mod club;
pub(crate) mod code_mode;
pub(crate) mod codex_catalog;
pub(crate) mod codex_startup;
pub(crate) mod compaction;
pub(crate) mod conflict;
pub(crate) mod formations;
pub(crate) mod git;
pub(crate) mod harness;
pub(crate) mod hashline;
pub(crate) mod hotload;
pub(crate) mod lsp;
pub(crate) mod mcp;
pub(crate) mod openai_codex;
pub(crate) mod sandbox;
pub(crate) mod service_process;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use service_process::tests as process_test_support;
pub(crate) mod staged_edit;
pub(crate) mod steer;
pub(crate) mod stream_rules;
pub(crate) mod swarm;
pub(crate) mod swarm_delegate;
pub(crate) mod tools;
pub(crate) mod turn;
