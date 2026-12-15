import { describe, it } from 'node:test';
import assert from 'node:assert';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
import ts from 'typescript';

const require = createRequire(import.meta.url);
const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const projectRoot = path.resolve(__dirname, '../../..');

function loadTs(relativePath) {
  const resolvedPath = path.join(projectRoot, relativePath);
  const code = fs.readFileSync(resolvedPath, 'utf8');
  const transpiled = ts.transpileModule(code, {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
      esModuleInterop: true,
    },
  }).outputText;
  const mod = { exports: {} };
  const customRequire = (id) => require(id);
  const fn = new Function('exports', 'require', 'module', '__filename', '__dirname', transpiled);
  fn(mod.exports, customRequire, mod, resolvedPath, path.dirname(resolvedPath));
  return mod.exports;
}

const { parseLegacyWalletDbError, LEGACY_WALLET_DB_PREFIX } = loadTs(
  'packages/dashboard/src/app/legacy-wallet-db.ts'
);

const RAW_MESSAGE =
  '[LEGACY_WALLET_DB] Wallet database at "/home/dev/.zcash-app/dashboard/regtest_acct_1234.db" uses the pre-0.1.0-alpha.8 custom SQLite schema (schema_version=3) and cannot be migrated in place. Your existing database file has not been modified or deleted. Back up or remove "/home/dev/.zcash-app/dashboard/regtest_acct_1234.db" (along with "/home/dev/.zcash-app/dashboard/regtest_acct_1234.db-wal" and "/home/dev/.zcash-app/dashboard/regtest_acct_1234.db-shm" if present) and restart sync to rebuild wallet state from your seed/UFVK and birthday height (on regtest, run: npx zcash-dev regtest wipe --yes).';

describe('Dashboard legacy wallet DB error mapping', () => {
  it('maps a LEGACY_WALLET_DB error to an actionable notice with the exact DB path', () => {
    const notice = parseLegacyWalletDbError(RAW_MESSAGE);
    assert.ok(notice);
    assert.strictEqual(notice.dbPath, '/home/dev/.zcash-app/dashboard/regtest_acct_1234.db');
    assert.match(notice.message, /older alpha release \(before 0\.1\.0-alpha\.8\)/);
    assert.ok(notice.message.includes('/home/dev/.zcash-app/dashboard/regtest_acct_1234.db'));
    assert.ok(notice.message.includes('/home/dev/.zcash-app/dashboard/regtest_acct_1234.db-wal'));
    assert.ok(notice.message.includes('/home/dev/.zcash-app/dashboard/regtest_acct_1234.db-shm'));
    assert.match(notice.message, /back up or delete/i);
    assert.match(notice.message, /No file was deleted automatically/);
    assert.strictEqual(LEGACY_WALLET_DB_PREFIX, '[LEGACY_WALLET_DB]');
  });

  it('does not recommend zcash-dev regtest wipe for the dashboard database', () => {
    const notice = parseLegacyWalletDbError(RAW_MESSAGE);
    assert.ok(notice);
    assert.doesNotMatch(notice.message, /regtest wipe/i);
  });

  it('returns null for unrelated errors, empty values, and non-string input', () => {
    assert.strictEqual(parseLegacyWalletDbError('fetch failed'), null);
    assert.strictEqual(parseLegacyWalletDbError('Failed to retrieve wallet transactions'), null);
    assert.strictEqual(parseLegacyWalletDbError(''), null);
    assert.strictEqual(parseLegacyWalletDbError(null), null);
    assert.strictEqual(parseLegacyWalletDbError(undefined), null);
  });

  it('still returns a notice when the path is missing from a LEGACY_WALLET_DB error', () => {
    const notice = parseLegacyWalletDbError('[LEGACY_WALLET_DB] legacy schema rejected');
    assert.ok(notice);
    assert.strictEqual(notice.dbPath, '<path not reported in error>');
    assert.match(notice.message, /Legacy|older alpha release/i);
  });
});
