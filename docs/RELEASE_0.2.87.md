# angelX 0.2.87: the strata update

The coding harness gets the fixes proven across the 0.2.87 pre-releases: whole
shell output, red test runs read as measurements, native tool allowlists, a
loop that keeps its conversation, and compaction measured from what the
provider reports. Knights Wish digs below its caves into the strata, the
hillside comes alive with seasons, weather and animals, and a new cave fight
is laid out tile by tile as you win it.

## Upgrade

```sh
angelX update
```

Or install fresh with the one line in the [README](../README.md). From a source
checkout, `git pull` and run `./bin/angelX` again.

## The harness

- **The shell returns a whole page.** The shell tool returns its output up to
  the tool ceiling instead of a 4,000-byte excerpt, and says when the sandbox
  helper stopped work a command left running.
- **A red test run is a measurement.** A test command that exits red (also
  behind `timeout`, an env prefix, a subshell or a loop) no longer counts as a
  failed tool call, and a test run after a heredoc write in the same command
  counts as a test attempt.
- **Tool allowlists and your own system prompt.** `--tools` / `ANGEL_TOOLS`
  limit a run to the named tools, `--system-prompt-file` replaces the default
  task system prompt, and `ANGEL_DEADLINE_EPOCH` gives a run a wall-clock end.
- **Loops keep their conversation.** A loop iteration can continue the
  conversation it finished, a paused and resumed loop goes on where it stopped,
  and a line typed to a waiting loop steers it. A turn the provider declined
  is never sent again.
- **A plain notice for number sweeps.** After a run of numbers-only edits, each
  followed by a check, the harness says once that the lowest setting that
  passes once is not a result.
- **Compaction.** It is measured from the input tokens the provider last
  reported, keeps the prompt cache when autocompact is off, and fits a
  gateway's reservation limit by compacting locally with the task's opening
  kept. `ANGEL_TASK_RESUME_SESSION` resumes a saved session in a `--task` run.
- **Provider errors.** OpenAI Responses gateway errors keep their own words,
  a failed tool call on the Messages wire is flagged `is_error`, and the
  standing system blocks keep their own cache breakpoint.
- `ANGEL_BOOK_CUES=0` turns the harness's braille cues off.

## Knights Wish

### The strata

Below the cave lie layers of rock with their yields. Sink a mine head, lay
track, and carts and shaft lifts carry ore up; past the hundredth layer a
winding engine carries knights down to the deeps, where delvers' caches wait
to be found. Charges and fuses, pumps that burn charcoal, a minute's strike
for ore, contracts from the kingdom, and a ledger at the pithead that says
what to fix first. Every knight new to mining is told what the strata are for.

### The knocking

A cave fight that starts on one chamber in a void. As the kills mount, the
fight offers pieces to lay around you, halls, galleries, springs, vents,
fungus, ore, powder, a vault with its chest, a mine rail with a cart, and the
layout you build decides the fights. The Old Knocker comes at the end; a lift
cage takes the party down to the next floor. Elevators are hung and track is
laid by hand, a layout can be kept and shared as a code for others to follow,
and whole caves go out to a file and come back in.

### The living land

The hillside around the Keep has its seasons and weather: wind in the woods,
rain and snow, living water in the moat. Rabbits, deer and birds keep to the
land, glades have a vitality that felling and building lower and time heals,
and an over-numerous kind is the camp's quarry. Thirty finds lie out on the
hillside, and white doves wheel over the ones nobody has made yet.

### Also in Knights Wish

- **Wish tiers.** A delve gives each knight three wishes and a super wish, and
  floor 2 a spell wish, shown as pips and a star on screen.
- **Tab** leads with what the knight carries, each thing with a line saying
  what it does and why you'd want it. A tap keeps the sheet up, a hold peeks.
- **Every knight carries one flask**, and mana potions fill the ultimate.
- **Felling and masonry are arcade play**: swings judged on a beat, streaks,
  relays of logs and blocks passed hand to hand, gems carried home in a block.
- **Pixel stacks.** Castles, woods, stone, carts and the core sample are drawn
  as pixel stacks from any camera.
- A fallen friend's skull set on a monster raises the friend when it dies.
- After five minutes on a floor with its guardian unfound, an arrow points the
  way to the boss, and to the Boss Key first while the boss door is shut.
- A browser seat on a software GPU draws with the page's own presenter, and a
  visible page whose frames stopped keeps its link alive.
