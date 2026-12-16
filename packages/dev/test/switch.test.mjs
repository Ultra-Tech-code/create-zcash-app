import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const devBinPath = path.resolve(__dirname, '../dist/cli.js');

const TEST_MNEMONIC = 'abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about';
const ORIGINAL_ENV = `# WARNING: ZCASH_MNEMONIC is a SPENDING SECRET.
# Never commit this file. Never share this phrase with anyone.
# Regtest/throwaway use only unless you understand the risk. Anyone with this phrase can spend the funds.
# create-zcash-app environment config
# keep this comment exactly
ZCASH_NETWORK=regtest
ZCASH_REGTEST_STACK=lightwalletd
ZCASH_CONNECTION_MODE=local
ZCASH_ENDPOINT=127.0.0.1:39067
ZCASH_ZEBRA_RPC=http://127.0.0.1:39232
ZCASH_BIRTHDAY=12345
ZCASH_ACCOUNT_INDEX=3
ZCASH_MNEMONIC=${TEST_MNEMONIC}
ZCASH_UFVK=uviewregtest1example
CUSTOM_UNRELATED_KEY=keep-me
`;

function makeProject(envContent = ORIGINAL_ENV) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'switch-test-'));
  fs.writeFileSync(path.join(dir, '.env.local'), envContent, { mode: 0o600 });
  fs.writeFileSync(path.join(dir, 'zcash.config.json'), JSON.stringify({ network: 'regtest' }, null, 2));
  return dir;
}

function backups(dir) {
  return fs.readdirSync(dir).filter((name) => name.startsWith('.env.local.bak-'));
}

function runSwitch(dir, args) {
  return spawnSync(process.execPath, [devBinPath, 'switch', ...args], {
    cwd: dir,
    encoding: 'utf8',
    input: '',
  });
}

describe('zcash-dev switch .env.local handling', () => {
  it('preserves unrelated keys, comments and header; creates a 0600 backup; updates network keys', () => {
    const dir = makeProject();
    try {
      const run = runSwitch(dir, ['testnet', '--remote']);
      assert.strictEqual(run.status, 0, `switch failed: ${run.stderr}\n${run.stdout}`);
      assert.ok(
        fs.readFileSync(path.join(dir, '.gitignore'), 'utf8').includes('.env.local.bak-*\n'),
        'missing .gitignore gets the backup pattern appended'
      );
      assert.ok(run.stdout.includes('Added .env.local.bak-*'), 'one line printed when .gitignore is updated');

      const env = fs.readFileSync(path.join(dir, '.env.local'), 'utf8');
      assert.ok(env.startsWith('# WARNING: ZCASH_MNEMONIC is a SPENDING SECRET.\n'), 'mnemonic warning header preserved');
      assert.ok(env.includes('# keep this comment exactly\n'), 'unrelated comment preserved');
      assert.ok(env.includes('ZCASH_REGTEST_STACK=lightwalletd\n'), 'unrelated key preserved');
      assert.ok(env.includes('ZCASH_ACCOUNT_INDEX=3\n'), 'account index preserved');
      assert.ok(env.includes(`ZCASH_MNEMONIC=${TEST_MNEMONIC}\n`), 'mnemonic line preserved');
      assert.ok(env.includes('ZCASH_UFVK=uviewregtest1example\n'), 'ufvk preserved');
      assert.ok(env.includes('CUSTOM_UNRELATED_KEY=keep-me'), 'unknown key preserved');
      assert.ok(env.includes('ZCASH_NETWORK=testnet\n'));
      assert.ok(env.includes('ZCASH_CONNECTION_MODE=remote\n'));
      assert.ok(env.includes('ZCASH_ENDPOINT=testnet.zec.rocks:443\n'));
      assert.ok(!/^ZCASH_ZEBRA_RPC=/m.test(env), 'stale local Zebra RPC is not left active on remote');
      assert.ok(env.includes('# ZCASH_ZEBRA_RPC=http://127.0.0.1:39232'), 'old Zebra RPC is commented with a note');
      assert.ok(!/^ZCASH_BIRTHDAY=/m.test(env), 'birthday is not left active after network change');
      assert.ok(env.includes('# ZCASH_BIRTHDAY=12345'), 'old birthday is commented out');
      assert.ok(run.stdout.includes('Set a birthday for testnet'), 'birthday note printed');
      for (const command of ['tx', 'block', 'supply', 'info']) {
        assert.ok(run.stdout.includes(command), `remote local-Zebra note mentions ${command}`);
      }

      const files = backups(dir);
      assert.strictEqual(files.length, 1, 'one backup created');
      const backup = path.join(dir, files[0]);
      assert.match(files[0], /^\.env\.local\.bak-\d{4}-\d{2}-\d{2}T.*Z/);
      assert.strictEqual(fs.readFileSync(backup, 'utf8'), ORIGINAL_ENV, 'backup equals original file');
      assert.strictEqual(fs.statSync(backup).mode & 0o777, 0o600, 'backup mode is 0600');
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it('leaves an existing .gitignore untouched when it already ignores backup files', () => {
    const dir = makeProject();
    const gitignorePath = path.join(dir, '.gitignore');
    const originalGitignore = '# keep\nnode_modules/\n.env.local\n.env.local.bak-*\n';
    fs.writeFileSync(gitignorePath, originalGitignore);
    try {
      const run = runSwitch(dir, ['testnet', '--remote']);
      assert.strictEqual(run.status, 0, `switch failed: ${run.stderr}\n${run.stdout}`);
      assert.strictEqual(fs.readFileSync(gitignorePath, 'utf8'), originalGitignore, '.gitignore unchanged');
      assert.ok(!run.stdout.includes('Added .env.local.bak-*'), 'no update line when already ignored');
      assert.strictEqual(backups(dir).length, 1, 'backup created');
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it('refuses to write a backup when .gitignore cannot be updated', () => {
    const dir = makeProject();
    const gitignorePath = path.join(dir, '.gitignore');
    fs.writeFileSync(gitignorePath, 'node_modules/\n');
    fs.chmodSync(gitignorePath, 0o444);
    try {
      const run = runSwitch(dir, ['testnet', '--remote']);
      assert.notStrictEqual(run.status, 0, 'must exit non-zero');
      assert.match(run.stderr + run.stdout, /Refusing to write backup/);
      assert.match(run.stderr + run.stdout, /\.gitignore/);
      assert.strictEqual(fs.readFileSync(path.join(dir, '.env.local'), 'utf8'), ORIGINAL_ENV, 'env file unchanged');
      assert.strictEqual(backups(dir).length, 0, 'no backup written');
    } finally {
      try { fs.chmodSync(gitignorePath, 0o644); } catch {}
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it('uses git check-ignore inside a git repository and appends the pattern when missing', () => {
    const dir = makeProject();
    fs.writeFileSync(path.join(dir, '.gitignore'), 'node_modules/\n');
    const init = spawnSync('git', ['init', '-q'], { cwd: dir, encoding: 'utf8' });
    assert.strictEqual(init.status, 0, `git init failed: ${init.stderr}`);
    try {
      const run = runSwitch(dir, ['testnet', '--remote']);
      assert.strictEqual(run.status, 0, `switch failed: ${run.stderr}\n${run.stdout}`);
      assert.ok(
        fs.readFileSync(path.join(dir, '.gitignore'), 'utf8').includes('.env.local.bak-*\n'),
        'git project gets the backup pattern appended'
      );
      assert.ok(run.stdout.includes('Added .env.local.bak-*'), 'one line printed when .gitignore is updated');
      const check = spawnSync('git', ['check-ignore', '-q', '--', backups(dir)[0]], { cwd: dir, encoding: 'utf8' });
      assert.strictEqual(check.status, 0, 'backup path is ignored by git');
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it('non-TTY mainnet switch with a mnemonic refuses without --yes and changes nothing', () => {
    const dir = makeProject();
    try {
      const run = runSwitch(dir, ['mainnet', '--remote']);
      assert.notStrictEqual(run.status, 0, 'must refuse without --yes');
      assert.match(run.stderr + run.stdout, /WARNING: ZCASH_MNEMONIC/);
      assert.match(run.stderr + run.stdout, /--yes/);
      assert.ok(!(run.stderr + run.stdout).includes(TEST_MNEMONIC), 'mnemonic is never printed');
      assert.strictEqual(fs.readFileSync(path.join(dir, '.env.local'), 'utf8'), ORIGINAL_ENV, 'env file unchanged');
      assert.strictEqual(backups(dir).length, 0, 'no backup or rewrite on refusal');
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it('mainnet switch with a mnemonic warns loudly and proceeds with --yes', () => {
    const dir = makeProject();
    try {
      const run = runSwitch(dir, ['mainnet', '--remote', '--yes']);
      assert.strictEqual(run.status, 0, `switch failed: ${run.stderr}\n${run.stdout}`);
      assert.match(run.stdout + run.stderr, /WARNING: ZCASH_MNEMONIC/);
      assert.match(run.stdout + run.stderr, /MAINNET/);
      assert.ok(!(run.stdout + run.stderr).includes(TEST_MNEMONIC), 'mnemonic is never printed');
      const env = fs.readFileSync(path.join(dir, '.env.local'), 'utf8');
      assert.ok(env.includes(`ZCASH_MNEMONIC=${TEST_MNEMONIC}\n`), 'existing mnemonic line preserved');
      assert.strictEqual(backups(dir).length, 1, 'backup created');
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it('regtest switch restores the local Zebra RPC default', () => {
    const remoteEnv = ORIGINAL_ENV
      .replace('ZCASH_NETWORK=regtest', 'ZCASH_NETWORK=testnet')
      .replace('ZCASH_CONNECTION_MODE=local', 'ZCASH_CONNECTION_MODE=remote')
      .replace('ZCASH_ENDPOINT=127.0.0.1:39067', 'ZCASH_ENDPOINT=testnet.zec.rocks:443')
      .replace('ZCASH_ZEBRA_RPC=http://127.0.0.1:39232\n', '');
    const dir = makeProject(remoteEnv);
    try {
      const run = runSwitch(dir, ['regtest']);
      assert.strictEqual(run.status, 0, `switch failed: ${run.stderr}\n${run.stdout}`);
      const env = fs.readFileSync(path.join(dir, '.env.local'), 'utf8');
      assert.ok(env.includes('ZCASH_NETWORK=regtest\n'));
      assert.ok(env.includes('ZCASH_ZEBRA_RPC=http://127.0.0.1:39232\n'), 'regtest sets local Zebra RPC default');
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});
