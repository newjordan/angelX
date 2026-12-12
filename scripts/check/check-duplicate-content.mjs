#!/usr/bin/env node
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { dirname, relative, resolve, sep } from 'node:path'
import { pathToFileURL } from 'node:url'

const SCRIPT = 'check-duplicate-content'

export function globToRegExp(glob) {
  let out = '^'
  for (let i = 0; i < glob.length; i += 1) {
    const ch = glob[i]
    if (ch === '*') {
      if (glob[i + 1] === '*') {
        if (glob[i + 2] === '/') {
          out += '(?:.*/)?'
          i += 2
        } else {
          out += '.*'
          i += 1
        }
      } else {
        out += '[^/]*'
      }
    } else if (ch === '?') {
      out += '[^/]'
    } else if ('\\^$.|+()[]{}'.includes(ch)) {
      out += `\\${ch}`
    } else {
      out += ch
    }
  }
  return new RegExp(`${out}$`, 'u')
}

const compiled = new Map()

function asRegExp(glob) {
  if (!compiled.has(glob)) compiled.set(glob, globToRegExp(glob))
  return compiled.get(glob)
}

export function matchesAny(path, globs) {
  return globs.some((g) => asRegExp(g).test(path))
}

export const DEFAULT_RULES = [
  {
    id: 'art-slot-kits',
    reason:
      "Imported slot art keeps a v1 and a v2 kit for each slot, and crates/delve/build.rs embeds the kits a slot's map.json names under `embed_kits`; a piece the v2 pass left alone is the same file in both kits, and frames of one animation that hold still (blank ghosts, held poses) share pixels. build.rs embeds by slot and piece name, so each name is load-bearing.",
    all_match: ['crates/delve/assets/art-slots/**'],
    min_members: 2,
  },
  {
    id: 'boss-library-studies',
    reason:
      "A boss's library keeps every study it was chosen from (`library-vN-study-K-pose.png`) beside the chosen pose (`library-vN-pose.png`), which is a copy of the winning study; crates/delve/build.rs embeds the chosen names and the studies only under the boss-library-review feature.",
    all_match: ['cockpit/assets/dungeon/bosses/**'],
    min_members: 2,
  },
  {
    id: 'held-animation-frames',
    reason:
      "Hall-game and arcade frames are looked up by state and beat: a tell's last beat (`-tell-3`) holds its first, a damage beat or a stage's idle shares that stage's pose, and the arcade knight's defeat holds a frame. The copies keep every state's frame table whole.",
    all_match: [
      'crates/delve/assets/pennon/**',
      'crates/delve/assets/rafterwake/**',
      'crates/delve/assets/arcade/knight/**',
    ],
    min_members: 2,
  },
  {
    id: 'labyrinth-complete-upstream-bundle',
    reason:
      'The complete pinned MIT upstream workflow is retained verbatim under cockpit/research/labyrinth/upstream/. Its dashboard/schema/license also have runtime and notice locations; UPSTREAM.json records every exact source hash.',
    all_match: ['cockpit/research/labyrinth/**', 'third-party/labyrinth-exploration-LICENSE.txt'],
    some_match: ['cockpit/research/labyrinth/upstream/**'],
    min_members: 2,
  },
  {
    id: 'python-package-markers',
    reason:
      'Empty or one-line `__init__.py` package markers. Identical by Python convention, not by copy.',
    all_basenames: ['__init__.py'],
    max_bytes: 2048,
  },
  {
    id: 'benchmark-sandbox-ignore-markers',
    reason:
      'Per-directory `.gitignore` markers: each benchmark sandbox needs its own so its outputs stay untracked.',
    all_basenames: ['.gitignore'],
  },
  {
    id: 'empty-files',
    reason:
      'Zero-byte files: empty log captures and store lock markers. They are identical because they carry no content at all, so grouping them is an artifact of hashing the empty string rather than a duplicated record.',
    max_bytes: 0,
    min_members: 2,
  },
  {
    id: 'empty-store-lock-markers',
    reason: 'Empty `*.json.lock` store lock markers; identical because they have no payload.',
    name_suffix: '.json.lock',
  },
  {
    id: 'validation-receipts',
    reason:
      'Immutable validation evidence under `notes/validation/`. A capture is written both as a raw `.log` and as its JSON receipt, and re-captured per install candidate.',
    all_match: ['notes/validation/**'],
    min_members: 2,
  },
  {
    id: 'website-doc-figures',
    reason:
      'The product site at website/ serves the figures its guides discuss from website/assets/docs-images/, byte-for-byte the same files as docs/images/, so a page does not depend on another host for those pictures and cannot drift from the guide.',
    all_match: ['website/assets/docs-images/**', 'docs/images/**'],
    each_match: ['website/assets/docs-images/**', 'docs/images/**'],
    min_members: 2,
  },
  {
    id: 'benchmark-run-records',
    reason:
      'Per-run benchmark records. A task definition is copied from `benchmarks/realwork/**` into the published `docs/benchmarks/**` record, and repeated baselines differ only in name.',
    all_match: ['docs/benchmarks/**', 'benchmarks/**'],
    some_match: ['docs/benchmarks/**'],
    min_members: 2,
  },
  {
    id: 'research-embed-archive-pair',
    reason:
      'The embedded runtime copy under `cockpit/research/sloptomizer/` is byte-for-byte identical to its receipted archival source under `experimental/sloptomizer/upstream/`. Both sides are load-bearing: the first is compiled into the cockpit binary by `include_bytes!`, the second is the provenance archive. `scripts/check/check-research-embed.mjs` asserts the pair stays identical and matches the recorded sha256, so the copy cannot silently fork.',
    all_match: ['cockpit/research/sloptomizer/**', 'experimental/sloptomizer/upstream/**'],
    each_match: ['cockpit/research/sloptomizer/**', 'experimental/sloptomizer/upstream/**'],
    min_members: 2,
  },
  {
    id: 'frozen-evidence-snapshots',
    reason:
      'The 11-12 improvement loop and the 10-31 Mage experiments keep their evidence as frozen copies of the files they measured (control and candidate trees, receipts, exit codes) under `reports/`, which never ships. A copy there matching the live file, or another snapshot, is the record working as intended. Only these two archives are named, so a duplicate anywhere else still fails.',
    some_match: ['reports/angelx-improvements-20261112/**', 'reports/mage-grok47-*/**'],
    min_members: 2,
  },
  {
    id: 'propbake-out-and-cave-props',
    reason:
      'A cave prop baked by `tools/propbake/bake.js` lands in its default output folder `tools/propbake/out/` and the same bake is copied into `crates/delve/assets/cave_props/`, which the game loads. Naming the exact pairs keeps any other duplicate between the two a hard failure.',
    exact_paths: [
      ['crates/delve/assets/cave_props/orechunk-tints.ink', 'tools/propbake/out/orechunk-tints.ink'],
      ['crates/delve/assets/cave_props/windlass-turning.ink', 'tools/propbake/out/windlass-turning.ink'],
    ],
  },
  {
    id: 'retained-portrait-generation',
    reason:
      'Retired portrait generations kept as original artwork (see cockpit/assets/agents/README.md). The current renderer selects the helms pose sheets, so these legacy PNGs are inert. `codex-active.png` and `codex-neutral.png` are byte-identical, which means one label of that retired generation is a copy rather than a distinct pose; art triage owns that call. Naming the exact pair keeps a future asset duplicate a hard failure.',
    exact_paths: [
      ['cockpit/assets/agents/codex-active.png', 'cockpit/assets/agents/codex-neutral.png'],
    ],
  },
  {
    id: 'helms-guide-promotion',
    reason:
      'Each helms agent sheet is the knight guide art it was promoted from, kept under both names and recorded in cockpit/assets/agents/helms/manifest.json (`generation: gritty knight sheet, promoted from the guide art`, `original: knight-0N-sprite-sheet-guide.png (this dir, unmodified)`). Both sides are load-bearing: cockpit/src/ui/helm.rs loads the agent-named sheet, and the guide file is the provenance record for that promotion. Pinning the exact pairs keeps a new asset duplicate a hard failure instead of quietly joining this set.',
    exact_paths: [
      [
        'cockpit/assets/agents/helms/sparky.png',
        'cockpit/assets/agents/helms/knight-03-sprite-sheet-guide.png',
      ],
      [
        'cockpit/assets/agents/helms/codex.png',
        'cockpit/assets/agents/helms/knight-05-sprite-sheet-guide.png',
      ],
    ],
  },
  {
    id: 'bench-score-legacy-fallback',
    reason:
      'attempts-output-{theme}.png is an explicit backwards-compatibility alias for score-{theme}.png generated by scripts/readme-charts/render_readme_graphs.py.',
    exact_paths: [
      ['docs/images/bench/attempts-output-dark.png', 'docs/images/bench/score-dark.png'],
      ['docs/images/bench/attempts-output-light.png', 'docs/images/bench/score-light.png'],
    ],
  },
  {
    id: 'bend-license-in-cartridge',
    reason:
      'The vfx example cartridge is installed on its own, so it carries the Bend Apache-2.0 license it builds with beside its sources; third-party/bend-LICENSE.txt is the same text for the repository notice. Both copies are verbatim upstream.',
    exact_paths: [
      ['docs/examples/cartridges/vfx/licenses/Bend-Apache-2.0.txt', 'third-party/bend-LICENSE.txt'],
    ],
  },
  {
    id: 'bend-game-case-mains',
    reason:
      "delve/rules/games_a builds each game into delve/.ga/<game>/ with the same generated cases_main.bend driver, which imports that folder's own rules.bend; the bytes are equal but each folder is a separate Bend build root.",
    all_match: ['delve/.ga/*/cases_main.bend'],
    min_members: 2,
  },
  {
    id: 'game-palette-for-two-painters',
    reason:
      "The game's ink palette, written by scripts/delve/inks_hex.py: crates/delve reads it for its arena dyes test and pxl, and crates/kiln embeds it as realm.hex for its painter. Each crate builds on its own, so each keeps the file in its tree.",
    exact_paths: [['crates/delve/assets/demon-hand/inks.hex', 'crates/kiln/assets/realm.hex']],
  },
  {
    id: 'doppelganger-forms-seated',
    reason:
      'The operator seated five models in their first-poll doppelganger forms: DeepSeek, LongCat and Laguna at the Round Table, and the Kimi augur and Nemotron artificer in the chapel and smithy pools (cockpit/assets/realm/avatars/roster.json). The doppelganger set is kept whole under cockpit/assets/realm/doppelgangers/ as the record of that poll, so each seated form is also a doppelganger sprite. Pinning the exact pairs keeps any other realm duplicate a hard failure.',
    exact_paths: [
      [
        'cockpit/assets/realm/avatars/round-table/sprite/deepseek.png',
        'cockpit/assets/realm/doppelgangers/sprites/deepseek.png',
      ],
      [
        'cockpit/assets/realm/avatars/round-table/sprite/longcat.png',
        'cockpit/assets/realm/doppelgangers/sprites/longcat.png',
      ],
      [
        'cockpit/assets/realm/avatars/round-table/sprite/laguna.png',
        'cockpit/assets/realm/doppelgangers/sprites/laguna.png',
      ],
      [
        'cockpit/assets/realm/avatars/pools/smithy/sprite/nemotron-artificer.png',
        'cockpit/assets/realm/doppelgangers/sprites/nemotron.png',
      ],
      [
        'cockpit/assets/realm/avatars/pools/chapel/sprite/kimi-augur.png',
        'cockpit/assets/realm/doppelgangers/sprites/kimi.png',
      ],
    ],
  },
  {
    id: 'cartridge-example-license',
    reason:
      'Each example cartridge under docs/examples/cartridges is installed on its own, so it carries the repository MIT license text beside its sources.',
    exact_paths: [
      [
        'LICENSE',
        'docs/examples/cartridges/delve/LICENSE',
        'docs/examples/cartridges/dig/LICENSE',
        'docs/examples/cartridges/lean-kernel/LICENSE',
        'docs/examples/cartridges/rea/LICENSE',
      ],
    ],
  },
  {
    id: 'quick-rig-fixtures-and-samples',
    reason:
      'The delve quick-rig tests read their own fixture copies of the bestiary sketches so they run without tools/; tools/sprite-rig/samples/bestiary keeps the originals for the rig tool. Each tree builds and tests on its own.',
    all_match: [
      'crates/delve/tests/fixtures/quick-rig/**',
      'tools/sprite-rig/samples/bestiary/*.txt',
    ],
    each_match: ['crates/delve/tests/fixtures/quick-rig/**'],
  },
  {
    id: 'art-engine-per-world',
    reason:
      'The lanternward and moonfall worlds each carry the same art/engine.py beside their art, so either world regenerates its pieces without the other.',
    exact_paths: [
      ['crates/delve/assets/lanternward/art/engine.py', 'crates/delve/assets/moonfall/art/engine.py'],
    ],
  },
]

function ruleMatches(rule, group) {
  const paths = group.map((m) => m.path)
  if (rule.min_members && paths.length < rule.min_members) return false
  if (rule.max_bytes != null && Math.max(...group.map((m) => m.size)) > rule.max_bytes) {
    return false
  }
  if (rule.exact_paths) {
    const sorted = [...paths].sort().join('\n')
    const listed = rule.exact_paths.some((set) => [...set].sort().join('\n') === sorted)
    if (!listed) return false
  }
  if (rule.all_basenames) {
    const allowed = new Set(rule.all_basenames)
    if (!paths.every((p) => allowed.has(p.split('/').pop()))) return false
  }
  if (rule.name_suffix && !paths.every((p) => p.endsWith(rule.name_suffix))) return false
  if (rule.name_prefix && !paths.every((p) => p.split('/').pop().startsWith(rule.name_prefix))) {
    return false
  }
  if (rule.all_match && !paths.every((p) => matchesAny(p, rule.all_match))) return false
  if (rule.some_match && !paths.some((p) => matchesAny(p, rule.some_match))) return false
  if (rule.each_match && !rule.each_match.every((g) => paths.some((p) => matchesAny(p, [g])))) {
    return false
  }
  return true
}

export function explainGroup(group, rules = DEFAULT_RULES) {
  return rules.find((rule) => ruleMatches(rule, group)) || null
}

export function listTrackedFiles(root) {
  const out = execFileSync('git', ['-C', root, 'ls-files', '-z'], {
    encoding: 'buffer',
    maxBuffer: 256 * 1024 * 1024,
  })
  return out
    .toString('utf8')
    .split('\0')
    .filter(Boolean)
    .map((p) => p.split(sep).join('/'))
    .sort()
}

const sha256 = (path) => createHash('sha256').update(readFileSync(path)).digest('hex')

export function findDuplicateGroups(root, files = listTrackedFiles(root)) {
  const bySize = new Map()
  for (const rel of files) {
    const abs = resolve(root, rel)
    let stat
    try {
      stat = statSync(abs)
    } catch {
      continue
    }
    if (!stat.isFile()) continue
    if (!bySize.has(stat.size)) bySize.set(stat.size, [])
    bySize.get(stat.size).push({ path: rel, size: stat.size })
  }
  const byHash = new Map()
  for (const members of bySize.values()) {
    if (members.length < 2) continue
    for (const member of members) {
      const digest = sha256(resolve(root, member.path))
      if (!byHash.has(digest)) byHash.set(digest, [])
      byHash.get(digest).push(member)
    }
  }
  const groups = []
  for (const [digest, members] of byHash) {
    if (members.length < 2) continue
    members.sort((a, b) => a.path.localeCompare(b.path))
    const redundant = members.reduce((sum, m) => sum + m.size, 0) - members[0].size
    groups.push({
      digest,
      size: members[0].size,
      members,
      redundant_bytes: redundant,
    })
  }
  return groups.sort(
    (a, b) => b.redundant_bytes - a.redundant_bytes || a.digest.localeCompare(b.digest),
  )
}

export function auditDuplicateContent(root, { rules = DEFAULT_RULES, files } = {}) {
  const tracked = files || listTrackedFiles(root)
  const groups = findDuplicateGroups(root, tracked)
  const explained = []
  const unexplained = []
  const unusedRuleIds = new Set(rules.map((r) => r.id))
  for (const group of groups) {
    const rule = explainGroup(group.members, rules)
    if (rule) {
      unusedRuleIds.delete(rule.id)
      explained.push({ ...group, rule_id: rule.id, reason: rule.reason })
    } else {
      unexplained.push(group)
    }
  }
  return {
    script: SCRIPT,
    root: relative(process.cwd(), root) || '.',
    tracked_files: tracked.length,
    duplicate_groups: groups.length,
    explained_groups: explained.length,
    unexplained_groups: unexplained.length,
    redundant_bytes: groups.reduce((sum, g) => sum + g.redundant_bytes, 0),
    unused_rules: [...unusedRuleIds].sort(),
    explained,
    unexplained,
    status: unexplained.length ? 'fail' : 'pass',
  }
}

function parseArgs(argv) {
  const opts = { root: process.cwd(), json: false, strict: false, receipt: null }
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]
    if (arg === '--root') opts.root = resolve(argv[++i])
    else if (arg === '--json') opts.json = true
    else if (arg === '--strict') opts.strict = true
    else if (arg === '--receipt') opts.receipt = resolve(argv[++i])
    else if (arg === '--help' || arg === '-h') opts.help = true
    else throw new Error(`unknown argument: ${arg}`)
  }
  return opts
}

function render(report) {
  const lines = [
    `duplicate content: ${report.status}`,
    `  tracked files    ${report.tracked_files}`,
    `  duplicate groups ${report.duplicate_groups} (${report.explained_groups} explained, ${report.unexplained_groups} unexplained)`,
    `  redundant bytes  ${report.redundant_bytes}`,
  ]
  for (const group of report.explained) {
    lines.push(`  ok   ${group.members.length}x ${group.size}B  [${group.rule_id}]`)
    for (const member of group.members) lines.push(`         ${member.path}`)
  }
  for (const group of report.unexplained) {
    lines.push(`  FAIL ${group.members.length}x ${group.size}B  unexplained duplicate`)
    for (const member of group.members) lines.push(`         ${member.path}`)
  }
  if (report.unexplained.length) {
    lines.push(
      '',
      'Add a rule to scripts/check/check-duplicate-content.mjs naming why each group exists,',
    )
    lines.push('or remove the duplicate copy.')
  }
  return lines.join('\n')
}

export function run(argv = process.argv.slice(2)) {
  const opts = parseArgs(argv)
  if (opts.help) {
    console.log(
      'usage: check-duplicate-content.mjs [--root DIR] [--json] [--strict] [--receipt FILE]',
    )
    return 0
  }
  const report = auditDuplicateContent(opts.root)
  if (opts.strict) {
    report.status = report.duplicate_groups ? 'fail_strict' : 'pass'
    report.unexplained = report.duplicate_groups ? [...report.explained, ...report.unexplained] : []
    report.explained = []
  }
  if (opts.receipt) {
    mkdirSync(dirname(opts.receipt), { recursive: true })
    writeFileSync(opts.receipt, `${JSON.stringify(report, null, 2)}\n`)
  }
  console.log(opts.json ? JSON.stringify(report, null, 2) : render(report))
  return report.status === 'pass' ? 0 : 1
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    process.exitCode = run()
  } catch (error) {
    console.error(`${SCRIPT}: ${error.message}`)
    process.exitCode = 2
  }
}
