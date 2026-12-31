//! Read-only onboarding guidance for model connections.

const USAGE: &str =
    "usage: /connect [grok|openai|daybreak|glm|deepseek|openrouter|anthropic|gemini|local]";

fn policy_text() -> String {
    let api = match std::env::var("ANGEL_API_CLUBS") {
        Ok(value) if value.trim().is_empty() => "empty (none)".to_string(),
        Ok(value) if value.trim().eq_ignore_ascii_case("none") => "none".to_string(),
        Ok(value) => format!("{value} (allowlist)"),
        Err(_) => "unset (all configured API families)".to_string(),
    };
    let consult = match std::env::var("ANGEL_ALLOW_SOTA_CONSULT") {
        Ok(value) if value.trim().eq_ignore_ascii_case("0") => "0 (disabled)".to_string(),
        Ok(value) => format!("{value} (enabled when truthy)"),
        Err(_) => "unset (enabled)".to_string(),
    };
    let solo = if crate::agent::tools::solo::solo_mode_active() {
        "on (consults restricted)"
    } else {
        "off"
    };
    format!("policy: ANGEL_API_CLUBS={api}; ANGEL_ALLOW_SOTA_CONSULT={consult}; /solo={solo}")
}

pub(crate) fn connect_text(provider: Option<&str>) -> String {
    let Some(provider) = provider.map(str::trim).filter(|value| !value.is_empty()) else {
        return format!(
            "{USAGE}\n\
             Setup instructions; run /model after configuring and restarting.\n\
             Easiest: /setup opens a menu that does all of this for you.\n\
             providers: grok · openai · daybreak · glm · deepseek · openrouter · anthropic · gemini · local\n\
             {}\n\
             after setup: /model · /think · /status",
            policy_text()
        );
    };

    let key = provider.to_ascii_lowercase();
    let body = match key.as_str() {
        "grok" => {
            "Grok account OAuth\n\
            1. Install the Grok CLI and run: grok login --oauth\n\
            2. Default credential store: ~/.grok/auth.json\n\
            3. Optional paths: ANGEL_GROK_OAUTH_FILE or ANGEL_GROK_HOME/GROK_HOME\n\
            4. Optional model: ANGEL_GROK_MODEL or GROK_MODEL (default: grok-4.7)\n\
            API-key alternative: set XAI_API_KEY or ANGEL_GROK_KEY for the separate\n\
            `grok-api` route, with ANGEL_GROK_API_URL and ANGEL_GROK_API_MODEL/GROK_API_MODEL\n\
            as needed (API model selection is separate from OAuth model selection).\n\
            OAuth and API routes are separate; this command does not test readiness."
        }
        "openai" => {
            "OpenAI/ChatGPT account OAuth\n\
            1. Sign in with the Codex CLI: codex login\n\
            2. Default credential store: ~/.codex/auth.json\n\
            3. Override the store with CODEX_HOME; choose a model with ANGEL_OPENAI_MODEL\n\
            API-key alternative: set ANGEL_OPENAI_KEY/OPENAI_API_KEY and an explicit\n\
            ANGEL_OPENAI_API_MODEL/OPENAI_MODEL for the separate `openai-api` route.\n\
            The cockpit reuses the Codex login. Use /model after setup to choose a catalog\n\
            entry and /think to choose its supported reasoning level."
        }
        "daybreak" => {
            "Daybreak / ChatGPT account OAuth\n\
            Reuses the Codex CLI login and the same startup catalog as `openai`.\n\
            The seat appears only when that catalog lists a Daybreak access program\n\
            for an account model; it does not grant or bypass account eligibility.\n\
            Select explicitly with ANGEL_DRIVER=daybreak or --driver daybreak.\n\
            Optional pins: ANGEL_DAYBREAK_MODEL and ANGEL_DAYBREAK_REASONING_EFFORT.\n\
            Use /model and /think after setup; invalid pins remain selection errors.\n\
            /connect prints guidance only and does not test account readiness."
        }
        "glm" => {
            "GLM API connection\n\
            Configure ANGEL_GLM_URL and ANGEL_GLM_MODEL when the defaults do not fit.\n\
            Credentials use ANGEL_GLM_KEY, GLM_API_KEY, ZHIPU_API_KEY, BIGMODEL_API_KEY,\n\
            or the URL-specific ZAI_API_KEY. Values are read by the provider adapter and\n\
            are never displayed by /connect."
        }
        "deepseek" => {
            "DeepSeek API connection\n\
            Optional endpoint: ANGEL_DEEPSEEK_URL (default: https://api.deepseek.com/v1).\n\
            Optional model: ANGEL_DEEPSEEK_MODEL or DEEPSEEK_MODEL.\n\
            Credential keys: ANGEL_DEEPSEEK_KEY or DEEPSEEK_API_KEY. Set these outside the\n\
            composer; /connect only prints the names of supported settings."
        }
        "openrouter" => {
            "OpenRouter API connection\n\
            Set ANGEL_OPENROUTER_URL/OPENROUTER_BASE_URL, ANGEL_OPENROUTER_MODEL/OPENROUTER_MODEL,\n\
            and ANGEL_OPENROUTER_KEY/OPENROUTER_API_KEY. OpenRouter requires an explicit\n\
            model and credential before its catalog is offered. /connect does not test it."
        }
        "anthropic" | "claude" => {
            "Anthropic API connection\n\
            Set ANTHROPIC_API_KEY or ANGEL_ANTHROPIC_KEY. The anthropic seat uses\n\
            ANGEL_ANTHROPIC_MODEL when set, otherwise claude-sonnet-5-5.\n\
            Claude Opus 5.5 is a separate seat on that same key. Select it with\n\
            /model claude-opus-5-5 or ANGEL_DRIVER=claude-opus-5-5 (opus and\n\
            opus-5.5 select it too). Optional endpoint: ANGEL_ANTHROPIC_URL.\n\
            /connect does not display or test the key."
        }
        "gemini" | "carbon" | "hydrogen" | "neon" => {
            "Google Gemini API connection\n\
            Set GEMINI_API_KEY or ANGEL_CARBON_KEY. The carbon seat uses\n\
            ANGEL_CARBON_MODEL when set, otherwise gemini-4-carbon.\n\
            Gemini 4 Hydrogen (gemini-4-hydrogen) and Gemini 4 Neon (gemini-4-neon)\n\
            are separate seats on that same key. Select them with /model or\n\
            ANGEL_DRIVER=carbon|hydrogen|neon (or full ids). Optional endpoint:\n\
            ANGEL_CARBON_URL. Metered: seated by name, never a MoA role or fallback.\n\
            /connect does not display or test the key."
        }
        "local" => {
            "Local model connection\n\
            Set ANGEL_LOCAL_URL; use ANGEL_LOCAL_MODEL to pin one model, or\n\
            ANGEL_LOCAL_MODELS to list model IDs on this endpoint. ANGEL_LOCAL_URLS\n\
            adds endpoints (url or name=url) to the same local box. ANGEL_SCAN=1\n\
            enables opt-in discovery; local endpoints may not require credentials.\n\
            Use /model to select a discovered route after it is configured.\n\
            Treebeard compactor (a local helper beside a paid driver): serve\n\
            https://huggingface.co/unsloth/Qwen3.6-35B-A3B-GGUF and point ANGEL_COMPACT_URL\n\
            at it; docs/MODELS.md has the recipe."
        }
        _ => return format!("unknown provider {provider:?}\n{USAGE}"),
    };
    format!("{body}\n\nnext: /model · /think · /status")
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/model_setup__tests.rs"]
mod tests;
