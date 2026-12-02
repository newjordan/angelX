//! Read-only research navigation; claim edits use ordinary reviewed file tools.
use crate::agent::harness::book::labyrinth_campaign as legend;
use crate::agent::{club::ToolDef, harness::Tool};
use crate::drive::labyrinth;
use serde_json::{Value, json};
use std::path::PathBuf;

pub(crate) struct LabyrinthTool {
    workspace: PathBuf,
}
impl LabyrinthTool {
    pub(crate) fn new(workspace: PathBuf) -> Self {
        Self { workspace }
    }
}
impl Tool for LabyrinthTool {
    fn name(&self) -> &str {
        "labyrinth"
    }
    fn def(&self) -> ToolDef {
        ToolDef {
            name: self.name().into(),
            description: legend::MAP.cells(),
            params: json!({"type":"object","properties":{
                "action":{"type":"string","enum":["status","check","frontier","plan","hunt","route"]},
                "task":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":24},
                "from":{"type":"string"},"to":{"type":"string"},
                "policy":{"type":"string","enum":["explore","established"]},
                "direction":{"type":"string","enum":["lower","higher"]},
                "lane":{"type":"integer","minimum":1,"maximum":16},
                "elapsed_secs":{"type":"number","minimum":0},
                "rem_secs":{"type":"number","minimum":0},
                "budget_left_pct":{"type":"number","minimum":0,"maximum":1},
                "req_left_pct":{"type":"number","minimum":0,"maximum":1},
                "req_left":{"type":"integer","minimum":0},
                "start_stance":{"type":"integer","minimum":1,"maximum":3},
                "recovery_stage":{"type":"integer","minimum":1,"maximum":4},
                "clean_slate":{"type":"boolean"}
            },"required":["action"],"additionalProperties":false}),
        }
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        let Some(map) = labyrinth::load(&self.workspace)? else {
            return Ok(json!({"initialized":false,"enable":"/labyrinth init"}).to_string());
        };
        let result = match args["action"].as_str().unwrap_or("status") {
            "status" | "check" => map.status(),
            "frontier" => map.frontier(
                args["task"].as_str(),
                args["limit"].as_u64().unwrap_or(12).min(24) as usize,
            ),
            "plan" => map.plan(
                args["task"].as_str(),
                args["limit"].as_u64().unwrap_or(6).min(24) as usize,
            ),
            "hunt" => {
                let direction = match args["direction"].as_str() {
                    Some(raw) => Some(
                        labyrinth::search_wheel::Direction::parse(raw)
                            .ok_or("direction must be lower or higher")?,
                    ),
                    None => None,
                };
                let query = labyrinth::search_wheel::WheelQuery {
                    direction,
                    lane: args["lane"].as_u64().map(|n| n.max(1) as usize),
                    elapsed_secs: args["elapsed_secs"].as_f64(),
                    rem_secs: args["rem_secs"].as_f64(),
                    budget_left_pct: args["budget_left_pct"].as_f64(),
                    req_left_pct: args["req_left_pct"].as_f64(),
                    req_left: args["req_left"]
                        .as_u64()
                        .map(|n| n.min(u64::from(u32::MAX)) as u32),
                    start_stance: args["start_stance"].as_u64().map(|n| n.clamp(1, 3) as u8),
                    recovery_stage: args["recovery_stage"].as_u64().map(|n| n.clamp(1, 4) as u8),
                    clean_slate: args["clean_slate"].as_bool().unwrap_or(false),
                };
                map.hunt(args["task"].as_str(), &query)
            }
            "route" => {
                let explore = match args["policy"].as_str().unwrap_or("explore") {
                    "explore" => true,
                    "established" => false,
                    _ => return Err("policy must be explore or established".into()),
                };
                map.route(
                    args["from"].as_str().ok_or("route needs from")?,
                    args["to"].as_str().ok_or("route needs to")?,
                    explore,
                )?
            }
            _ => return Err("unknown labyrinth action".into()),
        };
        serde_json::to_string(&result).map_err(|error| error.to_string())
    }
}
