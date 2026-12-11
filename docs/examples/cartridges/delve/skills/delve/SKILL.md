---
name: delve
description: Use the Delve game cartridge (co-op dungeon, kingdom overworld, and Knights Wish) installed alongside angelX.
---

# The Delve cartridge

The Delve is installed as a separate cartridge in `${ANGEL_CARTRIDGE_DIR}` (`~/.angelX/cartridges/delve`), keeping core `angelX` (Glass + coding CLI) lean.

## Launching

- Interactive `angelX` automatically loads the Delve cartridge when installed.
- Force Delve explicitly: `angelX --delve`
- Run lean coding CLI even with Delve installed: `angelX --no-delve`
- Headless commands (`--ask`, `--task`, `--version`, `plugin`) always use the lean core binary unless `--delve` is passed.

## In-cockpit commands (when running with Delve)

- `/dungeon` — enter the co-op dungeon
- `/world` — walk the kingdom overworld
- `/together` — host or join a co-op session
- `/village` — visit the home settlement
- `/game` — list cartridges in the game slot

## Unplugging

Remove `~/.angelX/cartridges/delve` (or run `angelX plugin remove delve`) to reclaim disk space and return to core `angelX` only.
