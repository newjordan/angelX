# The Delve (angelX Game Cartridge)

The co-op dungeon, kingdom overworld, and Knights Wish game cartridge for [angelX](https://github.com/newjordan/angelX).

Core `angelX` ships only **Glass** and the **coding CLI** to stay lean. Plugging this cartridge into `~/.angelX/cartridges/delve` adds the Delve binary (`bin/angel-delve`), rules worker (`cockpit/systems/delve/engine`), and game assets (`dungeon`, `kingdom`, `realm`, `knights`, `workshop`, `world3d`, and `delve/rules`).

## Install

```sh
# Install via angelX plugin manager
angelX plugin install delve

# Or during initial install
ANGELX_WITH_DELVE=1 curl -fsSL https://raw.githubusercontent.com/newjordan/angelX/main/install.sh | sh

# Or offline from a downloaded cartridge tarball
ANGELX_DELVE_ARCHIVE=/path/to/angelX-delve-<platform>.tar.gz ./setup.sh
```

## Use

- Interactive `angelX` automatically loads the Delve cartridge when installed.
- Pass `--delve` to require it or `--no-delve` to launch the lean coding CLI.
- Headless CLI commands (`--ask`, `--task`, `--version`, `plugin`) always use the lean core binary unless `--delve` is passed.
- Inside the cockpit: `/dungeon`, `/world`, `/together`, `/village`, `/game`.

## Unplug

```sh
angelX plugin remove delve
# or
rm -rf ~/.angelX/cartridges/delve
```
