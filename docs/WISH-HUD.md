# Wishes in the seat HUD

## What a delve gives: 3 wishes, a super wish, and floor 2's spell wish

The players, 2026-11-20: "have a super wish, 3 regular wishes, and a 'spell
wish' that occurs only on the second floor. the spell wish should be a
massive blast of some kind or a huge effect with a long cooldown, not
something that effects your gun."

| Wish | How many | When and where |
| --- | --- | --- |
| Plain wish | 3, at the delve's start | Any time in the delve, anywhere: T, or E at a genie's lamp. Spent by default. |
| Super wish | 1, at the delve's start | The scroll's middle choice (**Super wish**, two steps up the ladder) while a plain wish is held: spent only when picked. With nothing else left it is the scroll's own. It also frees the genie on a full gauge. |
| Spell wish | 1, on arriving on floor 2 | Floor 2 only, anywhere on it. Its scroll comes first (a shooting star's aside). It fades as the party leaves floor 2. |

Floors no longer give wishes of their own (`overclass::FLOOR_WISHES` is 0;
the genie freed gives one each floor below), and a floor's boss gives a
wishmote, not a super wish. Found wishes (a fallen star's shard, the
tavern lamp, the crossroads, a fairy's, the sky's gift) still add to the
plain ones. A knight who joins a delve under way holds a start's three and
a super, and on floor 2 its spell wish.

**The spell wish** (`rules::spell_wish`) is never a ladder step and never a
gift to the knight's shots. Its scroll offers: **Spell wish** (the words
made a great spell, on its own key), **the genie's deal** (the same and a
purse, filling no freedom), and **a plain wish instead** (one step up the
words' ladder, the spell wish kept; the super wish instead when no plain one
is held). A great spell is made by rule from the wish the words name, a
known one or the entry the host's runners write for new words, whatever its
kind: the entry's own area cast (shape and element) at the card checker's
biggest size, or a falling star; with neither, the shape and element its
words and name say (a bolt becomes a pillar, a ring a nova; default an
arcane nova). Every great spell also strikes every foe in the room for 60
(`nova 60`), a holy one mends its caster 40 besides, and it recharges in 60
seconds. It goes in a spell slot (keys 1-4), checked by the card checker and
`spell_wish::is_great` (a spell, a meteor or size-3 area, nova 40 or more,
cooldown 45 s or more, no arm, guard or held effect); a card that is not is
refused and the wish kept. New words are spent at the scroll (`Asked.spell`)
and land as a great spell made of whatever entry comes back; if none does,
the spell wish comes back (a plain wish, once floor 2 is behind). The host's
brief for words said on a spell wish asks for the area spell they name.

**On screen.** The party band shows each knight's wishes left as pips under
their name: a gold diamond for each plain wish (one hollow for none; one pip
and the count when a narrow card cannot fit them), the super wish's gold star
(hollow once spent), and the spell wish's spark: grey on floor 1 while it is
still to come, lit blue on floor 2 while held, hollow once said, gone below.
The seat's own card adds the T key. The wish sign says **3 WISHES + A SUPER**
as a delve starts and **A SPELL WISH** (`T: A GREAT SPELL, THIS FLOOR ONLY`)
on arriving on floor 2; the seat's notice says the same. The scroll labels a
spell wish's words **SPELL WISH:**, its held line counts `+ SPELL`, and a line
under it says when the spell wish is: `FLOOR 2 BRINGS A SPELL WISH: A GREAT
SPELL` on floor 1, `THE SPELL WISH IS FLOOR 2'S ALONE: SAY IT HERE` on floor
2. The wish line's note reads `A spell wish: say a great spell. Floor 2 only`
while it is held.

Saved and on the wire: `Hero.spell_wish`, `Offer.spell`, `Asked.spell`,
`Window.spell` and the scroll policy's `Facts.spell_wish` are serde-default
fields left out while false, so old saves load and a quiet run writes
nothing new; `genie::Take` gains `Super` and `Plain`. Guests read the band
from the snapshot's knights and floor.

## Before 2026-11-20

The count is the knight's current **phrasebook window allowance**: 1 when
`Run::can_wish(id)` is true, otherwise 0. Each room clear and Sanctuary entry
opens a window with one wish per living knight. A fight closes it. Unused
wishes do not accumulate; there is no gold cost or floor/run stockpile.

The T line submits words. The cockpit matches the phrasebook against that
knight's deck and grants its next available tier, replacing the earlier tier.
Unknown words can be taught by the cockpit; starting that lesson spends the
window immediately. A known grant spends the window only on success. A full
ladder, full spell slots, invalid card or full book cannot spend it. `grant`
itself is also used by tools and delayed lessons; interactive callers own the
`can_wish` check. The HUD does not change any of these rules.

Sanctuary custom reforging has its existing separate once-per-floor allowance
(`can_reforge`, `reforged_on`); this count does not combine it with phrasebook
wishes. Realm building wishes use the shared treasury and are also separate.

Each browser seat reads its own knight's count beside the action wells, on a
registered `dgn.hud.chrome` status plate. The cell sidebar shows the same
count and reason near health, including in compact mode. The local knight's
details come first in the sidebar. A new window produces a short earned
notice; authoritative window consumption produces a spent notice, including
learning before a card arrives. Falls, revivals and fight closure do not
produce spending notices.

No Run, save, command, protocol or simulation field changes. `Hud.wishes` is
derived locally from the existing replicated window and health, with a serde
default for older local HUD JSON. Clients observe changes rather than sending
new notice events. The development host now accepts the existing known-wish
action kinds 1/2 for browser QA; unknown phrases are refused there without
spending because it has no teaching service.

Review: `ANGEL_WISH_SHOTS=DIR cargo test --manifest-path cockpit/Cargo.toml
--bin angel write_wish_hud_review -- --ignored --test-threads=1` writes four-seat
native frames, the real terminal cell buffers as HTML, and before/after Run
snapshots. Start the dev host with the before snapshot, `--scene first
--bots 3 --idle-bots`, join the browser before bots, press T, submit
`triple shot`, and confirm 1 becomes 0 only for that seat.

## The wish scroll and the genie

A wish asked for (the T line, a picked known wish, a browser seat's words)
no longer grants at once: the host's run opens the knight's wish scroll
(`rules::genie`, `Hero::offer`) with three ways to have it, and nothing is
spent until one is picked with 1, 2 or 3 (a tap on the browser's choice
slips); Esc rolls it up. As you said; bolder (a step further up the ladder
for a third of the knight's health) or, without that step, the genie's whim
(a wish he picks) or, for a super wish, save some (one step and a plain wish
kept); and the genie's deal (the wish plus gold, or a mending and gold, which
fills none of his freedom). Only the ladder's checked tiers are granted, so
the card checker and the wish caps still decide what a wish gives. Learned
words are spent the same way (`Run::asked`), but the host sends them to a
grant runner the moment the scroll opens on them (`teach_spoken`): the model
writes while the knight chooses, and the choice only says how the entry is
granted, at once when it was written first. Rolled up, or picked for the
genie's whim, the entry is still written into the phrasebook for next time,
granted to no one, and no wish is spent on it. A known wish, the freeing
words and a knight still being made wait for the pick, as before.

Every sealed wish fills the party's freedom gauge (`Genie::freedom`, out of
100) by its grade and the tier it reached, double for a super wish. Full, a
knight with a super wish may say "I wish the genie were free": every knight
sees him freed, and from then on every floor below gives each knight a wish. Old saves
load with an empty gauge and no scroll open.

The window and the browser draw the scroll over the knight's own view
(`render::genie`, the art team's genie from `crates/delve/assets/genie`,
cut by `scripts/delve/genie_art.py`); a terminal drawing cells draws its own
half-block scroll. Review: `ANGEL_WISH_SCROLL_SHOTS=DIR cargo test -p
angel-delve --lib write_wish_scroll_shots -- --ignored` (pixels) and the
same variable with `cargo test --bin angel write_wish_scroll_cells --
--ignored` in cockpit/ (cells).

## The wish altar and the grant runners

Wishes are made at the wish altar (`rules::altar`): a stone plinth with
the genie's lamp on it, in the first floor's start room, in every
Sanctuary and beside an open floor's arrival. A knight who holds a wish
walks up and presses E at the lamp: their wish line opens on their own
screen (the browser's text line, a terminal's scroll), the same line T
opens anywhere. Nothing is spent by rubbing; the scroll's choice spends it.

New words go to the host's grant runners (`crates/realm-host/src/together_grants.rs`):
eight threads, started and warmed when a delve begins, each taking one wish
at once. A runner asks the host's model for the phrasebook entry as a
reply (no tools, no turn of the host's own), checks it with the game's
checker, has it mended once if turned away, and hands it back; the host
appends it to the workspace's phrasebook and grants it on its next look,
mid-fight or not. No wish waits on another, nor on the host's own turns;
a knight may have three in flight at once, scrolls still being chosen
among them. While any is in flight the
lamp smokes and a curl rises over its knight's head; when one lands the
lamp flares, the knight is lit by sparks, everyone hears `wish_grant`,
and the knight's screen says what they were given.

A runner's call reasons at `medium` when the host's model has an effort to
choose (`ANGEL_WISH_EFFORT` sets another; `inherit` keeps the cockpit's own).
At the cockpit's xhigh, six wishes at once took 83-172 s a call and two of
six were handed back; at medium, 9-31 s and five of six landed. A wish
entry's `vfx` lines may stand outside its tiers: each tier that names no
recipe of its own takes them.

Stress: `cargo test --bin angel wish_stress` in cockpit/ drives the host's
own wishes with the delve on its threads (spoken, at the lamp, three slow
ones in flight, unfocused, beside a joined friend, holding a star's, a super
and a freedom wish). With `--ignored`: `stress_real_model_wishes` (the
host's model writing six at once; `WISH_STRESS_WORDS`, `WISH_STRESS_OUT`),
`stress_seat_cadence` and `stress_seat_cadence_heavy` (how evenly a joined
seat hears the ticks; `WISH_STRESS_SAVE`, `WISH_STRESS_BOOK`,
`WISH_STRESS_ENEMIES`, `ANGEL_DELVE_SYSTEM` for the rules worker).

Host stress kit: `scripts/stress/host-kit/run.sh <binary> <label> [secs]` hosts a
five-knight party on a nested seat (the host plus four headless-browser
guests playing), lands it on floor 4 with a held set of wishes, and writes
the frame log, the saves' write times, thread samples and screenshots to
`$RUNS_BASE/result-<label>` (`frames.py` summarises the frame log). It is
driven by `ANGEL_DELVE_STRESS_LANDING`, `_WISHES`, `_PER` and `_PARTY` (the
party descends by itself) and, with `ANGEL_STRESS_LOG=1`, by the timing lines
the checkpoint, the claim cycle and the save gate then print on stderr;
`ANGEL_STRESS_HOME_QUIET_MS` shortens the rest after a claim that changed
nothing. Unset, none of these do anything.

Timing bench: `ANGEL_WISH_TIMING=<dir> [ANGEL_WISH_TIMING_REAL=1] cargo
test --bin angel wish_grant_timing -- --ignored --nocapture` in cockpit/;
`wish_choose_timing` the same way times words spoken to granted with the
knight taking `ANGEL_WISH_CHOOSE_MS` to pick.
Shots: `ANGEL_ARENA_SHOTS=<dir> cargo test -p angel-delve
write_wish_altar_shots -- --ignored`. The development host stands in for
the runners with `--grant-after SECS`.
