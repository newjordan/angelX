# /commands

Enter commands in the cockpit composer. `/help all` shows built-in help; `Tab`
completes a command. Brackets below mean optional arguments. Commands that launch
model work use the configured routes and can incur provider charges.

## Everyday work

| Command | Behavior |
|---|---|
| `/help [topic\|all]`, `/?` | Show command help. |
| `/connect [grok\|openai\|glm\|deepseek\|openrouter\|local]` | Show model setup instructions and current provider policy. |
| `/model [filter\|exact@effort\|auto]` | Open model selection or choose a route. |
| `/think [filter]` | Choose a supported thinking level; aliases `/thinking`, `/effort`. |
| `/status`, `/usage`, `/context [all]` | Inspect session state, reported usage and retained context. |
| `/mcp`, `/tools` | Inspect available tools and MCP connections. |
| `/skills [check\|search <query>\|<name>[,<name>...] [task]]` | Inspect, find or select playbooks. |
| `/plugins [search <words>\|info <id>\|install <id>\|update [id]\|remove <id>\|setup <id>\|check <dir>]` | Find, install, update and remove [plugins](PLUGINS.md); `angelX plugin submit` publishes one. |
| `/cd <path>`, `/workspace <path>` | Change project and start a fresh model thread. |
| `/mention <file>` | Attach workspace file context. |
| `/diff [all\|staged] [--stat]`, `/review` | Inspect changes or request a review. |
| `/check [args]`, `/test [args]`, `/lint [args]`, `/verify [args]` | Run local checks; `/verify` runs the verification ladder. |
| `/build [args]`, `/run [args]`, `/bench [args]`, `/doc [args]`, `/tree [args]` | Run the corresponding Cargo operation. |
| `/fmt [check\|write]` | Check formatting or apply formatter changes. |
| `/diagnostics <file>`, `/symbols <file>`, `/symbol <query>` | Request LSP diagnostics or symbols; requires an available server. |
| `/definition <file> <symbol>`, `/references <file> <symbol>`, `/hover <file> <symbol>` | Query LSP source relationships or documentation. |
| `/init` | Create project instructions. |
| `/plan`, `/personality <style>` | Set planning or response guidance. |
| `/rate useful\|miss` | Record feedback on the last answer. |
| `/stop` | Interrupt active work; `Esc` / `Ctrl-C` also soft-interrupt. |
| `/ps` | Inspect background work. |

Native Cargo verifiers reject workspace-controlled Cargo/toolchain configuration.
For those projects, use an explicitly pinned command through the shell tool;
the refusal is not a successful check.

## Sessions and context

| Command | Behavior |
|---|---|
| `/new`, `/clear` | Start a new conversation. |
| `/sessions`, `/resume [id]` | List or resume current-project sessions; no ID selects the latest. |
| `/peers` | List peer angelX instances publishing heartbeats to the shared peer directory (`ANGEL_PEER_DIR` / `~/.angelX/peers.json`, default `~/.angelX/peers/`), plus recent guardian resurrections recorded there. |
| `/save`, `/rename <name>`, `/fork` | Save, rename or fork the session. |
| `/archive`, `/delete` | Archive or delete the current session. |
| `/history [1-50]`, `/retry`, `/undo`, `/redo` | Inspect or revise conversation history. |
| `/compact` | Compact retained conversation context. |
| `/copy [number\|all\|live\|code [number]\|stage [path\|text]]` | Copy a response/code block, or the displayed Stage artifact location (`stage`, `stage path`) or loaded document preview (`stage text`). |
| `/raw` | Export visible user/assistant conversation to a local file. |
| `/memories [add <text>\|forget <n>\|clear]`, `/recall [query]` | Manage or retrieve project memory. |
| `/dossier`, `/ledger [N]`, `/turns [N]` | Inspect memory state or recorded turn evidence. |
| `/atlas [query]`, `/vault` | Open reviewed project knowledge or its artifact view. |
| `/kg [stats]` | Inspect the workspace's typed knowledge graph. |
| `/atlas observe <path> [symbol]`, `/atlas trace <id>` | Record a source observation or inspect its links. |
| `/atlas add`, `/atlas accept`, `/atlas revise`, `/atlas reject`, `/atlas link`, `/atlas promote`, `/atlas challenge`, `/atlas forget`, `/atlas tend` | Knowledge editing/review verbs; invoke a verb for its argument help. |
| `/refine [status\|add …\|del <id>\|rollback <event>\|seed-light]` | Manage supplemental harness state. |
| `/btw [topic]` | Enter or leave an ephemeral side thread. |
| `/import [<n>\|latest]` | Import a recent local Codex conversation. |
| `/exit`, `/quit` | Save and exit; active work can defer shutdown. |

## Goals and research

| Command | Behavior |
|---|---|
| `/goal [text]` | Inspect or set the durable objective. |
| `/goal go`, `/goal tick`, `/goal rounds <N\|unset>` | Advance work or set its round bound. |
| `/goal criteria <text>`, `/goal cmd <check>`, `/goal note <text>` | Set acceptance criteria, verifier or a note. |
| `/goal pause`, `/goal resume`, `/goal blocked <reason>`, `/goal done`, `/goal clear` | Control objective state. |
| `/loop [iterations=N] <task>` | Start an autonomous loop; `iterations=N` sets an optional bound. `/loop` alone opens its workshop. |
| `/loop status`, `/loop pause`, `/loop resume`, `/loop stop` | Inspect or control the loop. |
| `/loop deli`, `/loop podrace <task>`, `/loop endless [task]` | Select optional loop modes; `endless` removes operator caps. |
| `/handoff-rl [iterations=N] <task>` | Start a competition loop with context clearing and evidence reinjection. |
| `/moa`, `/moa ledger`, `/moa <message>` | Configure a formation, inspect its ledger or use an armed roster. |
| `/graph [list\|run <name> <task>\|status\|stop]` | Inspect or run declared agent graphs. |
| `/campaign [status\|new <objective>\|import-goal\|criterion …\|start\|advance\|review\|pause\|resume\|abandon]` | Manage a project proof contract and review gate. |
| `/rl [run [flags]\|status\|stop]`, `/reinforce` | Open reinforcement views or run a measured campaign. `/rl run --help` lists flags. |
| `/self [goal\|status\|integrate\|discard\|reborn]` | Edit in a worktree; approved merges [restart and resume automatically](SELF_MODEL.md#applying-an-update-in-the-cockpit). `reborn` retries manually. |
| `/solo [on\|off\|status]` | Disable paid consultant/delegate paths for self-managed work. |
| `/relentless [on\|off\|status]` | Enable execution nudges for stalled turns. |
| `/research [keep\|table\|smithy\|observatory\|library]` | Navigate the research workspace. |
| `/observatory [campaign <id>\|open <report-id>]` | Inspect campaign/report evidence. |
| `/labyrinth [init\|status\|check\|frontier\|plan\|route <from> <to> [established]]` | Start or read the workspace's research map of questions, evidence, proofs and refutations. [Guide](LABYRINTH.md). |
| `/science [query]`, `/repos [query]` | Start literature or GitHub repository searches. |
| `/learn [topic]`, `/library [topic]`, `/tutor [topic]` | Open the Librarium or start a lesson. |
| `/ask [question]`, `/practice` | Ask the tutor or revisit recall prompts. |
| `/quest [theme\|sample\|lex]`, `/quest gauntlet <question>` | Inspect reasoning maps or explicitly query multiple models. |
| `/cut`, `/habits`, `/conductor`, `/still`, `/village` | Inspect authored changes, improvement state or configured fleet state. |

`benchmark_compare`, `loop_research` and `rl_campaign` are model tools, not
slash commands. See [environment settings](../cockpit/docs/ENV.md).

`/graph run polyglot-departments <task>` assigns eight non-game application
departments of roughly 25,000 Rust lines each. Their analysis nodes can run in
parallel; the graph orders code-writing nodes because they share a workspace,
then integrates and reviews the result. The graph is a starting assignment:
its line counts are approximate and its path boundaries are instructions to
the agents, not filesystem-enforced restrictions.

## Display and execution controls

| Command | Behavior |
|---|---|
| `/show <image\|video\|report>`, `/hide` | Open or close Scryglass media; video requires a video-enabled build. |
| `/see <image>`, `/hear <audio>` | Attach media to the model flow; route capabilities apply. |
| `/open <n\|url\|module>`, `/media` | Open a media card, URL or module; browse media. |
| `/modules`, `/close <module>`, `/layout save\|load <name>`, `/layout reload-manifests` | Inspect modules, save/restore pane layout, or reload the native surface manifests. |

| `/world [ride\|enter\|leave\|weather\|zoom]`, `/world help` | Navigate the overworld map, Dotmax scenery and room views. |
| `/world visit school`, `/world visit school-study`, `/world visit school-vault` | Visit the School of Magic, its study, or its underground evidence archive. |
| `/dungeon [start]` | Walk to the Delve's gate (`start` skips the walk). F4 expands the game; Esc returns to the composer. [The Delve](DELVE.md). |
| `/dungeon_host --N [--watch]`, `/dungeon join <link>`, `/dungeon leave` | Host up to five friends with one link that plays in a browser, with nothing installed, or in a friend's angelX; join a friend's Delve; or go home. `--watch` hosts without a knight of your own. |
| `/dungeon tune [<knob> <value>]` | List the run's knobs, or set one while it runs; kept across delves in `.angel/dungeon/tune.json`. |
| `/dungeon settlement`, `/dungeon deposit <name>`, `/dungeon inspect` | Visit the hall your loops built, place a worker's research report there as an exhibit, or read the one beside you. [Release notes](RELEASE_0.2.0.md#loops-leave-a-settlement). |
| `/world visit stables`, `/world visit lists` | Walk the party into the stables or onto the lists, rooms of the world beside the Delve's gate. `/world visit tournament` is a camera visit on the map. |
| `/dungeon stable [select Bramble\|Cinder\|Mist\|tend\|status]` | Walk to the stables; saddle or tend a mount (as the stall and trough plates do). |
| `/dungeon tournament [status]` | Walk onto the lists' mount plate, where the joust is ridden. [The joust](DELVE.md#the-stables-and-the-lists). |
| `/world follow` | Return from an explicit visit to the working knight; active quests use the 3D adventure view. |
| `/world walk` | Step onto the map as your own knight. [Walking the map](#walking-the-map). |
| `/raytrace`, `/cube` | Display the debug cube. |
| `/heart` | Show or hide the Heartglass as floating modules over angelX's window; `/heart plate` explicitly puts it on its leaned plate, and `/heart float` returns to the floating default. `/heart demo` shows its synthetic demo campaign (no VE data read; safe to record anywhere). [The Heartglass](HEARTGLASS.md). |
| `/tourney calibrate <scene>` | Display a calibration animation; it does not indicate a won run. |
| `/trace`, `/rollout` | Toggle the tool transcript; `/rollout` shows the current session file path. |
| `/redraw` | Repaint the terminal; also `Ctrl-L`. |
| `/keymap [key action]`, `/vim [on\|off]` | Inspect/remap keys or use modal composition. |
| `/statusline <text>`, `/title <text>`, `/pet <name>` | Set the header item, terminal title or header pet glyph. |
| `/sandbox`, `/debug-config`, `/hooks` | Inspect sandbox, configuration or hooks. |
| `/approvals [on\|off\|probe\|selftest]` | Control or exercise the approval gate. |
| `/yolo [on\|off\|status\|smart\|full]`, `/yolos [on\|off\|status]` | Change execution authority. Read [SECURITY.md](../SECURITY.md) first. |
| `/experimental` | Inspect or toggle optional experiments. |

`/layout reload-manifests` reads all six files in the active resource root's
`cockpit/modules/` directory. It applies them together only if every file parses
and retains its registered ID and native kind; an error leaves the current
configuration in place. Current pane geometry, focus where available, and
operator activation choices survive the reload. Data-source requirements take
effect immediately; default rectangles and startup activation do not change
existing surfaces. The embedded manifests remain the startup defaults, so run
the command again after restarting to apply disk edits. This reloads surface
configuration, not executable code. Finish saving the files before invoking it;
the command reads each file once and does not coordinate concurrent editors.

Compatibility names with limited behavior: `/setup-default-sandbox` and
`/sandbox-add-read-dir` only display sandbox status; `/approve` and
`/test-approval` direct you to `/approvals`; `/theme` does not change the palette.
`/logout` gives credential-location guidance. `/ide`, `/app`, `/plugins` and
`/feedback` have no corresponding cockpit subsystem. `/selftest` aliases `/solo`.

Sources: [parser and completion](../cockpit/src/ui/input.rs),
[command dispatch](../cockpit/src/app/control/commands.rs),
[built-in help](../cockpit/src/app/local_command.rs).

### Walking the map

Click the Realm map, press `p` on it after F4, or type `/world walk`. Your own
knight steps out beside the harness's knight, who keeps working.

- Arrows or WASD walk. A click on the map walks there by road; a click on a
  building walks to its door.
- At a door a sign says where it leads. Enter, F or Space goes in (below);
  other places only say their name.
- Esc leaves. While a turn runs, Esc stops the turn first. Walking also ends
  when the map leaves the pane or the pane loses focus.
- While your knight is called to the Delve, a click on the map still goes
  through its gate; `/world walk` steps onto the map instead.

| Door | Opens |
|---|---|
| Keep, Gatehouse, Rookery, Smithy, Chapel | the landmark's room |
| Round Table | the formation board |
| Scriptorium | the library shelves |
| Observatory | the Wizard's Tower |
| The Lists | the lists, where the joust is ridden |
| Knights Tournament | the stables |
| Sloptomizer School | the school's study |
| A house's castle | that house's model in the model menu |
| The Delve's gate | the Delve's menu, from the bank across its stream |

### Copying work shown in Stage

- **Right-click the Stage artifact** (or `/copy stage`, `/copy stage path`) copies the displayed artifact's absolute local path or remote URL. It does not upload the file or copy image pixels.
- **Shift+right-click a local report** (or `/copy stage text`) copies the loaded local document preview, with the same control-character escaping and truncation markers as Stage. It does not fetch remote pages. Wait for a document to load before using it.
- These commands reuse OSC-52 clipboard delivery and always write recoverable fallbacks: `~/.angelX/stage-location.txt` and `~/.angelX/stage-document.txt`. The receipt distinguishes a clipboard request from confirmed delivery.
- With no media overlay displayed (world, lessons, catalog, or an empty Stage), copying Stage fails explicitly rather than copying an agent reply or a previously displayed artifact.
- Image inspection keeps its **Fit** button and **Ctrl+right-click** reset gesture. Plain right-click copying leaves the image zoom, composer draft, and active model turn unchanged.
- Right-clicks in other panes, modal dialogs, or PTY-owned mouse regions retain their existing behavior. Some terminal configurations reserve Shift+mouse gestures; `/copy stage text` remains available there.
