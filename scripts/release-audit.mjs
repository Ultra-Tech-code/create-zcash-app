#!/usr/bin/env node
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

const PUBLISHABLE_PACKAGES = [
  'packages/cli',
  'packages/dev',
  'packages/sdk',
  'packages/core',
  'packages/dashboard',
  'packages/core/npm/darwin-arm64',
  'packages/core/npm/darwin-x64',
  'packages/core/npm/linux-x64-gnu',
  'packages/core/npm/linux-arm64-gnu',
  'packages/core/npm/win32-x64-msvc',
];

const BANNED_PATTERNS = [
  { name: 'Zebra 7.x prose', regex: /Zebra 7\./g },
  { name: 'zfnd/zebra:7 image', regex: /zfnd\/zebra:7/g },
  { name: 'Zallet beta.4', regex: /beta\.4/g },
  { name: 'NU7 standalone', regex: /NU7 standalone/g },
  { name: 'ZIP 259 branch', regex: /ZIP 259 branch/g },
  { name: 'NU7 active at block 2', regex: /NU7 active at block 2/g },
  { name: 'shielded NU7 transactions', regex: /shielded NU7 transactions/g },
  { name: 'NU7 regtest mode', regex: /NU7 regtest mode/g },
  { name: 'NU7 is now active', regex: /NU7 is now active/g },
];

const TEXT_EXTENSIONS = new Set([
  '.js', '.mjs', '.cjs', '.ts', '.tsx', '.jsx', '.json', '.md', '.txt',
  '.yml', '.yaml', '.toml', '.sh', '.html', '.css', '.svg', '.d.ts',
]);

function loadAllowlist() {
  const allowlistPath = path.join(REPO_ROOT, 'docs/dev/stale-allowlist.txt');
  const lines = fs.readFileSync(allowlistPath, 'utf8').split('\n');
  const dirEntries = [];
  const lineEntries = [];
  for (const raw of lines) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    if (line.startsWith('DIR:')) {
      const rest = line.slice(4);
      const [prefix, reason] = rest.split('|').map((s) => s.trim());
      if (!prefix || !reason) {
        throw new Error(`Invalid DIR allowlist entry in docs/dev/stale-allowlist.txt: ${raw}`);
      }
      dirEntries.push({ prefix, reason });
    } else if (line.startsWith('LINE:')) {
      const rest = line.slice(5);
      const parts = rest.split('|').map((s) => s.trim());
      if (parts.length < 3 || !parts[0] || !parts[1] || !parts[2]) {
        throw new Error(`Invalid LINE allowlist entry in docs/dev/stale-allowlist.txt: ${raw}`);
      }
      lineEntries.push({ file: parts[0], substring: parts[1], reason: parts.slice(2).join(' | ') });
    } else {
      throw new Error(`Allowlist entry must start with DIR: or LINE:: ${raw}`);
    }
  }
  return { dirEntries, lineEntries };
}

function isDirAllowlisted(relPath, allowlist) {
  const normalized = relPath.replace(/\\/g, '/');
  return allowlist.dirEntries.some((entry) => normalized === entry.prefix || normalized.startsWith(entry.prefix));
}

function isLineAllowlisted(relPath, lineText, allowlist) {
  const normalized = relPath.replace(/\\/g, '/');
  return allowlist.lineEntries.some((entry) => entry.file === normalized && lineText.includes(entry.substring));
}

function isTextFile(filePath) {
  const base = path.basename(filePath);
  if (base === 'Dockerfile' || base === 'README' || base === 'LICENSE') return true;
  if (filePath.endsWith('.d.ts')) return true;
  return TEXT_EXTENSIONS.has(path.extname(filePath).toLowerCase());
}

function walkFiles(dir) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    if (ent.name === 'node_modules' || ent.name === '.git') continue;
    const full = path.join(dir, ent.name);
    if (ent.isDirectory()) {
      out.push(...walkFiles(full));
    } else if (ent.isFile()) {
      out.push(full);
    }
  }
  return out;
}

function scanText(content, label, currentVersion, violations, relPath = null, allowlist = null) {
  const lines = content.split('\n');
  for (let i = 0; i < lines.length; i++) {
    const lineText = lines[i];
    if (relPath && allowlist && isLineAllowlisted(relPath, lineText, allowlist)) {
      continue;
    }
    const lineLabel = lines.length > 1 ? `${label}:${i + 1}` : label;
    for (const { name, regex } of BANNED_PATTERNS) {
      regex.lastIndex = 0;
      const m = regex.exec(lineText);
      if (m) {
        violations.push(`${lineLabel}: matched banned pattern "${name}" ("${m[0]}")`);
      }
    }
    const alphaRegex = /0\.1\.0-alpha\.\d+/g;
    let am;
    while ((am = alphaRegex.exec(lineText)) !== null) {
      const ver = am[0];
      if (ver === currentVersion) continue;
      const before = lineText.slice(Math.max(0, am.index - 24), am.index);
      const after = lineText.slice(am.index + ver.length, am.index + ver.length + 30);
      if (/(?:in\s+|pre-|before\s+|from\s+|since\s+)[`'"]?$/i.test(before) || /^[`'"]?\s*(?:changes|or an earlier release)\b/i.test(after)) {
        continue;
      }
      violations.push(`${lineLabel}: stale version "${ver}" (expected "${currentVersion}")`);
      break;
    }
  }
}

function assert(cond, msg, violations) {
  if (!cond) violations.push(msg);
}

async function main() {
  const rootPkg = JSON.parse(fs.readFileSync(path.join(REPO_ROOT, 'package.json'), 'utf8'));
  const currentVersion = rootPkg.version;
  const allowlist = loadAllowlist();
  const violations = [];

  console.log(`=== Release Audit (target version: ${currentVersion}) ===`);

  // 1. Scan repo docs/src and README.md
  for (const file of [path.join(REPO_ROOT, 'README.md'), ...walkFiles(path.join(REPO_ROOT, 'docs/src'))]) {
    const rel = path.relative(REPO_ROOT, file);
    if (isDirAllowlisted(rel, allowlist)) continue;
    if (!isTextFile(file)) continue;
    const content = fs.readFileSync(file, 'utf8');
    scanText(content, `repo:${rel}`, currentVersion, violations, rel, allowlist);
  }

  // 2. Pack all 10 publishable packages into a temp dir & inspect every extracted file
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'zcash-release-audit-'));
  const tarballsDir = path.join(tmpRoot, 'tarballs');
  const extractedDir = path.join(tmpRoot, 'extracted');
  fs.mkdirSync(tarballsDir, { recursive: true });
  fs.mkdirSync(extractedDir, { recursive: true });

  let cliExtractedPkgDir = null;

  try {
    for (const pkgRel of PUBLISHABLE_PACKAGES) {
      const pkgDir = path.join(REPO_ROOT, pkgRel);
      const pkgJson = JSON.parse(fs.readFileSync(path.join(pkgDir, 'package.json'), 'utf8'));
      assert(
        pkgJson.version === currentVersion,
        `${pkgRel}/package.json version "${pkgJson.version}" !== root "${currentVersion}"`,
        violations
      );

      const packOut = execSync(`pnpm pack --pack-destination "${tarballsDir}"`, {
        cwd: pkgDir,
        encoding: 'utf8',
      }).trim().split('\n').pop();
      const tgzPath = path.isAbsolute(packOut) ? packOut : path.join(tarballsDir, packOut);
      const pkgExtract = path.join(extractedDir, pkgRel.replace(/\//g, '_'));
      fs.mkdirSync(pkgExtract, { recursive: true });
      execSync(`tar -xzf "${tgzPath}" -C "${pkgExtract}"`);

      const innerPkgDir = path.join(pkgExtract, 'package');
      if (pkgRel === 'packages/cli') cliExtractedPkgDir = innerPkgDir;

      for (const file of walkFiles(innerPkgDir)) {
        const innerRel = path.relative(innerPkgDir, file).replace(/\\/g, '/');
        if (
          innerRel.startsWith('tests/') ||
          innerRel.startsWith('test/') ||
          innerRel.startsWith('spikes/') ||
          innerRel === '.env' ||
          innerRel.startsWith('.env.')
        ) {
          violations.push(`tarball(${pkgJson.name}): unexpected file "${innerRel}"`);
          continue;
        }
        if (!isTextFile(file)) continue;
        // For dashboard .next, skip webpack/next internal cache if any; scan server/static/standalone JS/HTML
        const content = fs.readFileSync(file, 'utf8');
        scanText(content, `tarball(${pkgJson.name}):${innerRel}`, currentVersion, violations);
      }

      if (pkgJson.bin) {
        for (const [binName, binRel] of Object.entries(pkgJson.bin)) {
          const binPath = path.join(innerPkgDir, binRel);
          assert(fs.existsSync(binPath), `tarball(${pkgJson.name}): missing bin ${binName} at ${binRel}`, violations);
          if (fs.existsSync(binPath)) {
            const st = fs.statSync(binPath);
            assert((st.mode & 0o111) !== 0, `tarball(${pkgJson.name}): bin ${binRel} is not executable`, violations);
            const firstLine = fs.readFileSync(binPath, 'utf8').split('\n')[0];
            assert(
              firstLine.startsWith('#!/usr/bin/env node'),
              `tarball(${pkgJson.name}): bin ${binRel} missing node shebang (got: ${firstLine})`,
              violations
            );
          }
        }
      }
    }

    // 3. Check CLI exports (NETWORK_CHOICES, REGTEST_STACK_CHOICES, STACK_IMAGES, STACK_VERSIONS)
    assert(cliExtractedPkgDir !== null, 'create-zcash-app tarball was not extracted', violations);
    if (cliExtractedPkgDir) {
      const cliEnv = {
        ...process.env,
        NODE_PATH: [
          path.join(REPO_ROOT, 'packages/cli/node_modules'),
          path.join(REPO_ROOT, 'node_modules'),
        ].join(path.delimiter),
      };
      const exportCheck = spawnSync(
        process.execPath,
        [
          '-e',
          `const m = require(${JSON.stringify(path.join(cliExtractedPkgDir, 'dist/index.js'))}); console.log(JSON.stringify({ STACK_IMAGES: m.STACK_IMAGES, STACK_VERSIONS: m.STACK_VERSIONS, NETWORK_CHOICES: m.NETWORK_CHOICES, REGTEST_STACK_CHOICES: m.REGTEST_STACK_CHOICES }));`,
        ],
        { env: cliEnv, encoding: 'utf8' }
      );
      assert(exportCheck.status === 0, `packed CLI export check failed: ${exportCheck.stderr}`, violations);
      if (exportCheck.status !== 0) {
        throw new Error(`Cannot inspect packed CLI exports: ${exportCheck.stderr}`);
      }
      const { STACK_IMAGES, STACK_VERSIONS, NETWORK_CHOICES, REGTEST_STACK_CHOICES } = JSON.parse(exportCheck.stdout);

      const netText = NETWORK_CHOICES.map((c) => `${c.title} ${c.description ?? ''}`).join('\n');
      const stackText = REGTEST_STACK_CHOICES.map((c) => `${c.title} ${c.description ?? ''}`).join('\n');
      assert(netText.includes('NU8'), 'NETWORK_CHOICES regtest label must mention NU8', violations);
      assert(stackText.includes(STACK_VERSIONS.zebra), `REGTEST_STACK_CHOICES missing Zebra ${STACK_VERSIONS.zebra}`, violations);
      assert(stackText.includes(STACK_VERSIONS.lightwalletd), `REGTEST_STACK_CHOICES missing lightwalletd ${STACK_VERSIONS.lightwalletd}`, violations);
      assert(stackText.includes(STACK_VERSIONS.zallet), `REGTEST_STACK_CHOICES missing Zallet ${STACK_VERSIONS.zallet}`, violations);

      // 4. Scaffold lightwalletd, zaino, full, and testnet watch-only projects from packed CLI
      const scaffoldRoot = path.join(tmpRoot, 'scaffold');
      fs.mkdirSync(scaffoldRoot, { recursive: true });
      const cliBin = path.join(cliExtractedPkgDir, 'dist/index.js');

      for (const stack of ['lightwalletd', 'zaino', 'full']) {
        const appName = `app-${stack}`;
        const run = spawnSync(
          process.execPath,
          [cliBin, appName, '--network', 'regtest', '--regtest-stack', stack, '--key-source', 'generate', '--docker-compose'],
          { cwd: scaffoldRoot, env: cliEnv, encoding: 'utf8' }
        );
        assert(run.status === 0, `scaffold(${stack}) failed: ${run.stderr}`, violations);
        if (run.status !== 0) continue;

        const appDir = path.join(scaffoldRoot, appName);
        const composePath = path.join(appDir, 'docker-compose.yml');
        const zebraTomlPath = path.join(appDir, 'zebra.toml');
        const envLocal = fs.readFileSync(path.join(appDir, '.env.local'), 'utf8');
        const readme = fs.readFileSync(path.join(appDir, 'README.md'), 'utf8');

        if (stack === 'lightwalletd') {
          assert(fs.existsSync(composePath), 'scaffold(lightwalletd) must generate docker-compose.yml', violations);
          assert(fs.existsSync(zebraTomlPath), 'scaffold(lightwalletd) must generate zebra.toml', violations);
          const compose = fs.readFileSync(composePath, 'utf8');
          const zebraToml = fs.readFileSync(zebraTomlPath, 'utf8');
          assert(compose.includes(STACK_IMAGES.zebra), `scaffold(lightwalletd) compose missing ${STACK_IMAGES.zebra}`, violations);
          assert(compose.includes(STACK_IMAGES.lightwalletd), `scaffold(lightwalletd) compose missing ${STACK_IMAGES.lightwalletd}`, violations);
          assert(compose.includes('-c'), 'scaffold(lightwalletd) compose must pass explicit -c to zebrad', violations);
          assert(/NU8\s*=\s*5/.test(zebraToml), 'scaffold(lightwalletd) zebra.toml must set NU8 = 5', violations);
          assert(readme.includes('docker compose up -d'), 'scaffold(lightwalletd) README should mention docker compose up -d', violations);
        } else {
          assert(!fs.existsSync(composePath), `scaffold(${stack}) must NOT generate standalone docker-compose.yml`, violations);
          assert(!fs.existsSync(zebraTomlPath), `scaffold(${stack}) must NOT generate standalone zebra.toml`, violations);
          assert(!readme.includes('docker compose up -d'), `scaffold(${stack}) README must NOT mention docker compose up -d`, violations);
        }

        if (stack === 'zaino') {
          assert(envLocal.includes('ZCASH_REGTEST_NU7_ONLY=1'), 'scaffold(zaino) .env.local must set ZCASH_REGTEST_NU7_ONLY=1', violations);
        } else {
          assert(!envLocal.includes('ZCASH_REGTEST_NU7_ONLY=1'), `scaffold(${stack}) .env.local must NOT set ZCASH_REGTEST_NU7_ONLY=1`, violations);
        }

        assert(readme.includes('npx zcash-dev regtest up'), `scaffold(${stack}) README missing "npx zcash-dev regtest up"`, violations);
        assert(readme.includes('pnpm dashboard'), `scaffold(${stack}) README missing "pnpm dashboard"`, violations);
      }

      // Testnet watch-only scaffold
      const testnetRun = spawnSync(
        process.execPath,
        [
          cliBin,
          'app-testnet-watch',
          '--network', 'testnet',
          '--remote',
          '--key-source', 'ufvk',
          '--ufvk', 'uviewtest1exampleufvkplaceholder000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000',
          '--no-docker-compose',
        ],
        { cwd: scaffoldRoot, env: cliEnv, encoding: 'utf8' }
      );
      assert(testnetRun.status === 0, `scaffold(testnet watch-only) failed: ${testnetRun.stderr}`, violations);
      if (testnetRun.status === 0) {
        const envLocal = fs.readFileSync(path.join(scaffoldRoot, 'app-testnet-watch', '.env.local'), 'utf8');
        assert(envLocal.includes('ZCASH_NETWORK=testnet'), 'scaffold(testnet) .env.local missing ZCASH_NETWORK=testnet', violations);
        assert(envLocal.includes('ZCASH_UFVK='), 'scaffold(testnet) .env.local missing ZCASH_UFVK=', violations);
        assert(!/^ZCASH_MNEMONIC=/m.test(envLocal), 'scaffold(testnet watch-only) .env.local must not include uncommented ZCASH_MNEMONIC=', violations);
      }
    }
  } finally {
    fs.rmSync(tmpRoot, { recursive: true, force: true });
  }

  if (violations.length > 0) {
    console.error(`\n❌ Release audit FAILED with ${violations.length} violation(s):`);
    for (const v of violations) {
      console.error(`  - ${v}`);
    }
    process.exit(1);
  }

  console.log('✅ Release audit passed: 10 tarballs, docs/src, README.md, CLI menus, and 4 scaffolded apps verified.');
}

main().catch((err) => {
  console.error('❌ Release audit error:', err);
  process.exit(1);
});
