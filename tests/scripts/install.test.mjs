import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import {
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  realpathSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import test from 'node:test'
import { RELEASE_PATHS, REQUIRED_RELEASE_FILES } from '../../scripts/release/release-evidence.mjs'

const root = fileURLToPath(new URL('../..', import.meta.url))
const installer = join(root, 'install.sh')
const setup = join(root, 'scripts/runtime/angel-setup.sh')
const platform = {
  'linux/x64': 'linux-x86_64',
  'linux/arm64': 'linux-arm64',
  'darwin/arm64': 'macos-arm64',
}[`${process.platform}/${process.arch}`]

function scratch(t) {
  const dir = mkdtempSync(join(tmpdir(), 'angelx-install-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

function write(path, text, mode = 0o644) {
  mkdirSync(join(path, '..'), { recursive: true })
  writeFileSync(path, text, { mode })
}

function fakePackage(dir, version, { runs = true, prebuilt = true, glass = false } = {}) {
  const top = join(dir, 'pkg', `angelX-${version}-${platform}`)
  write(join(top, 'bin/angelX'), '#!/bin/sh\necho launcher\n', 0o755)
  if (glass) write(join(top, 'bin/glass'), '#!/bin/sh\necho glass\n', 0o755)
  write(
    join(top, 'cockpit/target/release/angel'),
    runs ? `#!/bin/sh\necho "angelX-cockpit ${version}"\n` : '#!/bin/sh\nexit 1\n',
    0o755,
  )
  if (prebuilt) write(join(top, 'PREBUILT.json'), `{\n  "version": "${version}"\n}\n`)
  const archive = join(dir, `angelX-${version}.tar.gz`)
  const tar = spawnSync('tar', ['-czf', archive, '-C', join(dir, 'pkg'), `angelX-${version}-${platform}`])
  assert.equal(tar.status, 0, String(tar.stderr))
  rmSync(join(dir, 'pkg'), { recursive: true })
  return archive
}

function install(home, archive) {
  return spawnSync('sh', [installer], {
    env: { HOME: home, PATH: process.env.PATH, ANGELX_ARCHIVE: archive, SHELL: '/bin/bash' },
    encoding: 'utf8',
  })
}

test('the installer, setup and packaging ship in release archives', () => {
  for (const path of [
    'install.sh',
    'scripts/runtime/angel-setup.sh',
    'scripts/release/build-prebuilt.sh',
    'scripts/release/package-prebuilt.sh',
    'scripts/release/build-delve-cartridge.sh',
    'scripts/release/package-delve-cartridge.sh',
    'tests/scripts/install.test.mjs',
  ]) {
    assert.ok(RELEASE_PATHS.includes(path), path)
    assert.ok(REQUIRED_RELEASE_FILES.includes(path), path)
  }
})

test('install.sh installs a package and links the angelX command', { skip: !platform }, (t) => {
  const dir = scratch(t)
  const home = join(dir, 'home')
  mkdirSync(home)
  const run = install(home, fakePackage(dir, '9.9.1'))
  assert.equal(run.status, 0, run.stderr)
  assert.match(run.stdout, /angelX 9\.9\.1 is installed/)
  assert.equal(readlinkSync(join(home, '.angelX/current')), `releases/9.9.1-${platform}`)
  assert.equal(
    realpathSync(join(home, '.local/bin/angelX')),
    realpathSync(join(home, `.angelX/releases/9.9.1-${platform}/bin/angelX`)),
  )
  assert.ok(lstatSync(join(home, '.local/bin/angelx')).isSymbolicLink())
})

test('install.sh puts glass, its terminal, on the PATH', { skip: !platform }, (t) => {
  const dir = scratch(t)
  const home = join(dir, 'home')
  mkdirSync(home)
  const run = install(home, fakePackage(dir, '9.9.1', { glass: true }))
  assert.equal(run.status, 0, run.stderr)
  assert.match(run.stdout, /glass, its terminal, is installed too/)
  assert.equal(readlinkSync(join(home, '.local/bin/glass')), join(home, '.angelX/current/bin/glass'))
  const again = install(home, fakePackage(dir, '9.9.2', { glass: true }))
  assert.equal(again.status, 0, again.stderr)
  assert.equal(
    realpathSync(join(home, '.local/bin/glass')),
    realpathSync(join(home, `.angelX/releases/9.9.2-${platform}/bin/glass`)),
  )
})

test('install.sh never replaces a glass the user already has', { skip: !platform }, (t) => {
  const dir = scratch(t)
  const home = join(dir, 'home')
  write(join(home, '.local/bin/glass'), '#!/bin/sh\necho mine\n', 0o755)
  const run = install(home, fakePackage(dir, '9.9.1', { glass: true }))
  assert.equal(run.status, 0, run.stderr)
  assert.match(run.stdout, /left as it is/)
  assert.equal(readFileSync(join(home, '.local/bin/glass'), 'utf8'), '#!/bin/sh\necho mine\n')
})

test('install.sh puts the command on the PATH once, unless asked not to', { skip: !platform }, (t) => {
  const dir = scratch(t)
  const home = join(dir, 'home')
  mkdirSync(home)
  const rc = join(home, process.platform === 'darwin' ? '.bash_profile' : '.bashrc')
  const first = install(home, fakePackage(dir, '9.9.1'))
  assert.equal(first.status, 0, first.stderr)
  assert.match(first.stdout, /Open a new terminal window/)
  assert.match(first.stdout, /cd your-project && angelX/)
  const line = `export PATH="${join(home, '.local/bin')}:$PATH"`
  assert.ok(readFileSync(rc, 'utf8').includes(line))
  assert.equal(install(home, fakePackage(dir, '9.9.2')).status, 0)
  assert.equal(readFileSync(rc, 'utf8').split(line).length - 1, 1, 'added once')
  const other = join(dir, 'other')
  mkdirSync(other)
  const kept = spawnSync('sh', [installer], {
    env: { HOME: other, PATH: process.env.PATH, ANGELX_ARCHIVE: fakePackage(dir, '9.9.3'), SHELL: '/bin/zsh', ANGELX_NO_MODIFY_PATH: '1' },
    encoding: 'utf8',
  })
  assert.equal(kept.status, 0, kept.stderr)
  assert.match(kept.stdout, /Add .* to your PATH first/)
  assert.ok(!existsSync(join(other, '.zshrc')))
})

test('install.sh replaces nothing when the package is wrong or will not run', { skip: !platform }, (t) => {
  const dir = scratch(t)
  const home = join(dir, 'home')
  mkdirSync(home)
  assert.equal(install(home, fakePackage(dir, '9.9.1')).status, 0)
  for (const archive of [
    fakePackage(dir, '9.9.2', { prebuilt: false }),
    fakePackage(dir, '9.9.3', { runs: false }),
  ]) {
    const run = install(home, archive)
    assert.notEqual(run.status, 0)
    assert.equal(readlinkSync(join(home, '.angelX/current')), `releases/9.9.1-${platform}`)
  }
  assert.deepEqual(
    readdirSync(join(home, '.angelX/releases')).filter((name) => !name.startsWith('.')),
    [`9.9.1-${platform}`],
  )
})

function launchPrebuilt(t, prebuiltJson, args = []) {
  const dir = scratch(t)
  const top = join(dir, 'angelX')
  write(join(top, 'bin/angelX'), readFileSync(join(root, 'bin/angelX')), 0o755)
  const policy = 'scripts/check/angel-club-policy.sh'
  write(join(top, policy), readFileSync(join(root, policy)))
  write(join(top, 'cockpit/target/release/angel'), '#!/bin/sh\necho "ANGEL_GLASS=${ANGEL_GLASS:-}"\n', 0o755)
  write(join(top, 'PREBUILT.json'), `${JSON.stringify(prebuiltJson, null, 2)}\n`)
  mkdirSync(join(dir, 'home'))
  return spawnSync('bash', [join(top, 'bin/angelX'), ...args], {
    cwd: dir,
    env: { HOME: join(dir, 'home'), PATH: process.env.PATH, DISPLAY: ':9' },
    encoding: 'utf8',
  })
}

test('a prebuilt opens the window only when its binary carries one', (t) => {
  const old = launchPrebuilt(t, { version: '0.2.4' })
  assert.equal(old.status, 0, old.stderr)
  assert.match(old.stdout, /^ANGEL_GLASS=0$/m, 'an old prebuilt stays in the terminal')
  const asked = launchPrebuilt(t, { version: '0.2.4' }, ['--glass'])
  assert.match(asked.stdout, /^ANGEL_GLASS=0$/m, '--glass cannot open a window the binary lacks')
  assert.match(asked.stderr, /no window of its own/)
  const glass = launchPrebuilt(t, { version: '9.9.1', glass: true })
  assert.equal(glass.status, 0, glass.stderr)
  assert.match(glass.stdout, /^ANGEL_GLASS=1$/m, 'a glass prebuilt opens its window on a desktop')
  const term = launchPrebuilt(t, { version: '9.9.1', glass: true }, ['--term'])
  assert.match(term.stdout, /^ANGEL_GLASS=0$/m, '--term still keeps it in the terminal')
  const lateTerm = launchPrebuilt(t, { version: '9.9.1', glass: true }, ['.', '--term'])
  assert.equal(lateTerm.status, 0, lateTerm.stderr)
  assert.match(lateTerm.stdout, /^ANGEL_GLASS=0$/m, '--term after the workspace keeps it in the terminal')
  const lateGlass = launchPrebuilt(t, { version: '0.2.4' }, ['.', '--glass'])
  assert.match(lateGlass.stdout, /^ANGEL_GLASS=0$/m, 'a late --glass cannot open a window the binary lacks')
  assert.match(lateGlass.stderr, /no window of its own/)
})

test('install.sh upgrades in place and keeps the previous release', { skip: !platform }, (t) => {
  const dir = scratch(t)
  const home = join(dir, 'home')
  mkdirSync(home)
  for (const version of ['9.9.1', '9.9.2', '9.9.3']) {
    assert.equal(install(home, fakePackage(dir, version)).status, 0)
  }
  assert.equal(readlinkSync(join(home, '.angelX/current')), `releases/9.9.3-${platform}`)
  assert.deepEqual(
    readdirSync(join(home, '.angelX/releases'))
      .filter((name) => !name.startsWith('.'))
      .sort(),
    [`9.9.2-${platform}`, `9.9.3-${platform}`],
  )
})

async function modelServer(t, models) {
  const server = createServer((request, response) => {
    if (request.url === '/v1/models') {
      response.setHeader('Content-Type', 'application/json')
      response.end(JSON.stringify({ object: 'list', data: models.map((id) => ({ id, object: 'model', owned_by: 'vllm' })) }))
    } else {
      response.statusCode = 404
      response.end('{}')
    }
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  return `127.0.0.1:${server.address().port}`
}

function runSetup(home, answers, env = {}) {
  return new Promise((resolve) => {
    const child = spawn('bash', [setup], {
      env: { HOME: home, PATH: process.env.PATH, ANGEL_SETUP_PORTS: '', ...env },
      stdio: ['pipe', 'pipe', 'pipe'],
    })
    let stdout = ''
    child.stdout.on('data', (chunk) => (stdout += chunk))
    child.stderr.on('data', (chunk) => (stdout += chunk))
    child.on('close', (status) => resolve({ status, stdout }))
    child.stdin.end(answers)
  })
}

test('setup saves a model server typed by address, privately', async (t) => {
  const dir = scratch(t)
  const address = await modelServer(t, ['coder-large', 'coder-small'])
  const run = await runSetup(dir, `a\n${address}\n2\n`)
  assert.equal(run.status, 0, run.stdout)
  const settings = join(dir, '.angelX/angel.env')
  assert.equal(statSync(settings).mode & 0o777, 0o600)
  const text = readFileSync(settings, 'utf8')
  assert.match(text, new RegExp(`^ANGEL_LOCAL_URL='http://${address}/v1'$`, 'm'))
  assert.match(text, /^ANGEL_LOCAL_MODEL='coder-small'$/m)
  assert.match(text, /^ANGEL_DRIVER='local'$/m)
})

test('setup picks a key from the environment and keeps the rest of the file', async (t) => {
  const dir = scratch(t)
  write(join(dir, '.angelX/angel.env'), "FOO='kept'\nANGEL_DRIVER='local'\n", 0o600)
  const run = await runSetup(dir, '1\n', { DEEPSEEK_API_KEY: 'sk-test' })
  assert.equal(run.status, 0, run.stdout)
  assert.match(run.stdout, /DeepSeek, key in \$DEEPSEEK_API_KEY/)
  const text = readFileSync(join(dir, '.angelX/angel.env'), 'utf8')
  assert.match(text, /^FOO='kept'$/m)
  assert.match(text, /^ANGEL_DRIVER='deepseek'$/m)
  assert.doesNotMatch(text, /ANGEL_DRIVER='local'/)
  assert.doesNotMatch(text, /sk-test/)
})

test('setup offers Claude Opus 5.5 from the Anthropic env key without saving the key', async (t) => {
  const dir = scratch(t)
  const run = await runSetup(dir, '1\n', { ANTHROPIC_API_KEY: 'sk-ant-test' })
  assert.equal(run.status, 0, run.stdout)
  assert.match(run.stdout, /Claude Opus 5\.5, key in \$ANTHROPIC_API_KEY/)
  const text = readFileSync(join(dir, '.angelX/angel.env'), 'utf8')
  assert.match(text, /^ANGEL_DRIVER='claude-opus-5-5'$/m)
  assert.doesNotMatch(text, /sk-ant-test/)
  assert.doesNotMatch(text, /ANTHROPIC_API_KEY=/)
})

test('setup quotes saved values for the shell that loads them', async (t) => {
  const dir = scratch(t)
  const address = await modelServer(t, ["it's-a-model"])
  const run = await runSetup(dir, `a\n${address}\n`)
  assert.equal(run.status, 0, run.stdout)
  const settings = join(dir, '.angelX/angel.env')
  const loaded = spawnSync('bash', ['-c', `set -a; . "${settings}"; printf %s "$ANGEL_LOCAL_MODEL"`], {
    encoding: 'utf8',
  })
  assert.equal(loaded.stdout, "it's-a-model")
})

test('angelX setup runs the wizard and skipping still marks setup done', (t) => {
  const dir = scratch(t)
  const run = spawnSync('bash', [join(root, 'bin/angelX'), 'setup'], {
    env: { HOME: dir, PATH: process.env.PATH, ANGEL_SETUP_PORTS: '' },
    input: 's\n',
    encoding: 'utf8',
  })
  assert.equal(run.status, 0, run.stderr)
  assert.match(run.stdout, /Skipped/)
  assert.ok(existsSync(join(dir, '.angelX/angel.env')))
})

test('prebuilt angelX only defaults ANGEL_GLASS=1 when PREBUILT.json includes glass', (t) => {
  const dir = scratch(t)
  const pkg = join(dir, 'prebuilt')
  const launcherText = readFileSync(join(root, 'bin/angelX'), 'utf8')
  write(join(pkg, 'bin/angelX'), launcherText, 0o755)
  write(
    join(pkg, 'scripts/check/angel-club-policy.sh'),
    readFileSync(join(root, 'scripts/check/angel-club-policy.sh'), 'utf8'),
    0o755,
  )
  write(
    join(pkg, 'cockpit/target/release/angel'),
    '#!/bin/sh\nprintf "ANGEL_GLASS=%s\\n" "${ANGEL_GLASS:-}"\n',
    0o755,
  )
  write(join(dir, 'home/.angelX/angel.env'), "ANGEL_DRIVER='local'\n", 0o600)

  const baseEnv = {
    HOME: join(dir, 'home'),
    PATH: process.env.PATH,
    DISPLAY: ':99',
    WAYLAND_DISPLAY: '',
    TMUX: '',
    SSH_CONNECTION: '',
    SSH_TTY: '',
  }

  write(
    join(pkg, 'PREBUILT.json'),
    JSON.stringify({ version: '0.2.4', features: 'no default features (no video decoding)' }, null, 2),
  )
  const withoutGlass = spawnSync('bash', [join(pkg, 'bin/angelX')], {
    env: baseEnv,
    encoding: 'utf8',
  })
  assert.equal(withoutGlass.status, 0, withoutGlass.stderr)
  assert.match(withoutGlass.stdout, /^ANGEL_GLASS=0$/m)

  write(
    join(pkg, 'PREBUILT.json'),
    JSON.stringify({ version: '0.2.5', features: 'glass (no video decoding)' }, null, 2),
  )
  const withGlass = spawnSync('bash', [join(pkg, 'bin/angelX')], {
    env: baseEnv,
    encoding: 'utf8',
  })
  assert.equal(withGlass.status, 0, withGlass.stderr)
  assert.match(withGlass.stdout, /^ANGEL_GLASS=1$/m)
})

test('prebuilt angelX stays lean by default and routes to the separate Delve cartridge when installed', (t) => {
  const dir = scratch(t)
  const pkg = join(dir, 'prebuilt')
  const home = join(dir, 'home')
  write(join(pkg, 'bin/angelX'), readFileSync(join(root, 'bin/angelX'), 'utf8'), 0o755)
  write(
    join(pkg, 'scripts/check/angel-club-policy.sh'),
    readFileSync(join(root, 'scripts/check/angel-club-policy.sh'), 'utf8'),
    0o755,
  )
  write(
    join(pkg, 'cockpit/target/release/angel'),
    '#!/bin/sh\nprintf "BIN=core DELVE_DIR=%s\\n" "${ANGEL_DELVE_DIR:-}"\n',
    0o755,
  )
  write(
    join(pkg, 'PREBUILT.json'),
    JSON.stringify({ version: '0.2.9', glass: true, delve: false }, null, 2),
  )
  write(join(home, '.angelX/angel.env'), "ANGEL_DRIVER='local'\n", 0o600)

  const env = { HOME: home, PATH: process.env.PATH, ANGEL_GLASS: '0' }
  const lean = spawnSync('bash', [join(pkg, 'bin/angelX')], { env, encoding: 'utf8' })
  assert.equal(lean.status, 0, lean.stderr)
  assert.match(lean.stdout, /^BIN=core DELVE_DIR=$/m)

  const missingDelve = spawnSync('bash', [join(pkg, 'bin/angelX'), '--delve'], { env, encoding: 'utf8' })
  assert.notEqual(missingDelve.status, 0)
  assert.match(missingDelve.stderr, /Delve cartridge is not installed/)

  const cart = join(home, '.angelX/cartridges/delve')
  write(
    join(cart, 'bin/angel-delve'),
    '#!/bin/sh\nprintf "BIN=delve DELVE_DIR=%s SYSTEM=%s\\n" "${ANGEL_DELVE_DIR:-}" "${ANGEL_DELVE_SYSTEM:-}"\n',
    0o755,
  )
  write(join(cart, 'cockpit/systems/delve/engine'), '#!/bin/sh\nexit 0\n', 0o755)

  const withCart = spawnSync('bash', [join(pkg, 'bin/angelX')], { env, encoding: 'utf8' })
  assert.equal(withCart.status, 0, withCart.stderr)
  assert.match(withCart.stdout, new RegExp(`^BIN=delve DELVE_DIR=${cart.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')} SYSTEM=`, 'm'))

  const noDelveFlag = spawnSync('bash', [join(pkg, 'bin/angelX'), '--no-delve'], { env, encoding: 'utf8' })
  assert.equal(noDelveFlag.status, 0, noDelveFlag.stderr)
  assert.match(noDelveFlag.stdout, /^BIN=core DELVE_DIR=$/m)

  const headless = spawnSync('bash', [join(pkg, 'bin/angelX'), '--version'], { env, encoding: 'utf8' })
  assert.equal(headless.status, 0, headless.stderr)
  assert.match(headless.stdout, /^BIN=core DELVE_DIR=$/m)
})

test('install.sh installs the Delve cartridge when ANGELX_DELVE_ARCHIVE is given', { skip: !platform }, (t) => {
  const dir = scratch(t)
  const home = join(dir, 'home')
  mkdirSync(home)

  const coreTop = join(dir, 'core-pkg', `angelX-0.2.9-${platform}`)
  write(join(coreTop, 'bin/angelX'), '#!/bin/sh\necho launcher\n', 0o755)
  write(join(coreTop, 'bin/glass'), '#!/bin/sh\necho glass\n', 0o755)
  write(join(coreTop, 'cockpit/target/release/angel'), '#!/bin/sh\necho "angelX-cockpit 0.2.9"\n', 0o755)
  write(join(coreTop, 'PREBUILT.json'), '{\n  "version": "0.2.9",\n  "glass": true,\n  "delve": false\n}\n')
  write(
    join(coreTop, 'docs/examples/cartridges/delve/cartridge.toml'),
    readFileSync(join(root, 'docs/examples/cartridges/delve/cartridge.toml'), 'utf8'),
  )
  write(
    join(coreTop, 'docs/examples/cartridges/delve/setup.sh'),
    readFileSync(join(root, 'docs/examples/cartridges/delve/setup.sh'), 'utf8'),
    0o755,
  )
  write(
    join(coreTop, 'docs/examples/cartridges/delve/skills/delve/SKILL.md'),
    readFileSync(join(root, 'docs/examples/cartridges/delve/skills/delve/SKILL.md'), 'utf8'),
  )
  const coreArchive = join(dir, `angelX-${platform}.tar.gz`)
  assert.equal(
    spawnSync('tar', ['-czf', coreArchive, '-C', join(dir, 'core-pkg'), `angelX-0.2.9-${platform}`]).status,
    0,
  )

  const delveTop = join(dir, 'delve-pkg', `angelX-delve-0.2.9-${platform}`)
  write(join(delveTop, 'DELVE.json'), '{\n  "schema": "angelX-delve-cartridge/v1",\n  "version": "0.2.9"\n}\n')
  write(join(delveTop, 'bin/angel-delve'), '#!/bin/sh\necho "angelX-cockpit 0.2.9 (delve)"\n', 0o755)
  write(join(delveTop, 'cockpit/systems/delve/engine'), '#!/bin/sh\nexit 0\n', 0o755)
  const delveArchive = join(dir, `angelX-delve-${platform}.tar.gz`)
  assert.equal(
    spawnSync('tar', ['-czf', delveArchive, '-C', join(dir, 'delve-pkg'), `angelX-delve-0.2.9-${platform}`]).status,
    0,
  )

  const run = spawnSync('sh', [installer], {
    env: {
      HOME: home,
      PATH: process.env.PATH,
      ANGELX_ARCHIVE: coreArchive,
      ANGELX_DELVE_ARCHIVE: delveArchive,
      SHELL: '/bin/bash',
    },
    encoding: 'utf8',
  })
  assert.equal(run.status, 0, run.stderr)
  assert.match(run.stdout, /The Delve cartridge 0\.2\.9 is plugged in/)
  assert.ok(existsSync(join(home, '.angelX/cartridges/delve/bin/angel-delve')))
  assert.ok(existsSync(join(home, '.angelX/cartridges/delve/cartridge.toml')))
  assert.ok(existsSync(join(home, '.angelX/cartridges/delve/DELVE.json')))
})


