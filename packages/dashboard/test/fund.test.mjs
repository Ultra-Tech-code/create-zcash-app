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

let sdkMock = { createClient: () => ({}), dev: {} };

function loadFundingModule() {
  const resolvedPath = path.join(projectRoot, 'packages/dashboard/src/app/api/fund/funding.ts');
  const code = fs.readFileSync(resolvedPath, 'utf8');
  const transpiled = ts.transpileModule(code, {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
      esModuleInterop: true,
    },
  }).outputText;
  const mod = { exports: {} };
  const customRequire = (id) => {
    if (id === '@zcash-app/sdk') return sdkMock;
    return require(id);
  };
  const fn = new Function('exports', 'require', 'module', '__filename', '__dirname', transpiled);
  fn(mod.exports, customRequire, mod, resolvedPath, path.dirname(resolvedPath));
  return mod.exports;
}

const funding = loadFundingModule();
const { resolveFundStack, defaultEndpointForStack, fundOnStack, isConnectionFailure } = funding;

function makeClient() {
  return { closed: false, async close() { this.closed = true; } };
}

describe('Dashboard Fund stack resolution', () => {
  it('maps presets to stacks', () => {
    assert.strictEqual(resolveFundStack('regtest-lightwalletd', '127.0.0.1:39067'), 'lightwalletd');
    assert.strictEqual(resolveFundStack('regtest-zaino', '127.0.0.1:38137'), 'zaino');
    assert.strictEqual(resolveFundStack('regtest-full', '127.0.0.1:39067'), 'full');
  });

  it('falls back to endpoint detection when no preset is given', () => {
    assert.strictEqual(resolveFundStack(undefined, '127.0.0.1:38137'), 'zaino');
    assert.strictEqual(resolveFundStack(null, '127.0.0.1:39067'), 'lightwalletd');
    assert.strictEqual(resolveFundStack(null, undefined), 'lightwalletd');
  });

  it('returns default endpoints per stack', () => {
    assert.strictEqual(defaultEndpointForStack('zaino'), '127.0.0.1:38137');
    assert.strictEqual(defaultEndpointForStack('lightwalletd'), '127.0.0.1:39067');
    assert.strictEqual(defaultEndpointForStack('full'), '127.0.0.1:39067');
  });
});

describe('Dashboard Fund strategies', () => {
  const address = 'uregtest1cjtspqcvw97evv27s0qfq55e347hwwp02s0hsvvgdfh05j5cydf7q2x6e09vd72776c5354h2v72zsw649w30cqq6jffwsv9h679f6m25p';

  it('uses the miner path on lightwalletd and zaino without calling Zallet', async () => {
    for (const [preset, endpoint] of [
      ['regtest-lightwalletd', '127.0.0.1:39067'],
      ['regtest-zaino', '127.0.0.1:38137'],
    ]) {
      let minerCalled = 0;
      let zalletCalled = 0;
      let fetchCalled = 0;
      const client = makeClient();
      const res = await fundOnStack(
        { address, zatoshis: 100000000n, endpoint, preset },
        {
          createClient: () => client,
          fundViaMiner: async (c, to, value) => {
            minerCalled++;
            assert.strictEqual(c, client);
            assert.strictEqual(to, address);
            assert.strictEqual(value, 100000000n);
            return { txid: `miner-${preset}`, fee: 10000n };
          },
          fundViaZallet: async () => {
            zalletCalled++;
            return { txid: 'zallet', fee: 10000n };
          },
          fetchFn: async () => {
            fetchCalled++;
            return { ok: true };
          },
        }
      );
      assert.strictEqual(minerCalled, 1);
      assert.strictEqual(zalletCalled, 0);
      assert.strictEqual(fetchCalled, 0);
      assert.strictEqual(res.via, 'miner');
      assert.strictEqual(res.txid, `miner-${preset}`);
      assert.strictEqual(res.stack, preset === 'regtest-zaino' ? 'zaino' : 'lightwalletd');
      assert.strictEqual(client.closed, true);
    }
  });

  it('keeps the Zallet path on full stack when Zallet is reachable', async () => {
    let minerCalled = 0;
    let zalletCalled = 0;
    const client = makeClient();
    const res = await fundOnStack(
      { address, zatoshis: 100000000n, endpoint: '127.0.0.1:39067', preset: 'regtest-full' },
      {
        createClient: () => client,
        fundViaMiner: async () => {
          minerCalled++;
          return { txid: 'miner', fee: 10000n };
        },
        fundViaZallet: async (c, to, value) => {
          zalletCalled++;
          assert.strictEqual(c, client);
          assert.strictEqual(to, address);
          assert.strictEqual(value, 100000000n);
          return { txid: 'zallet-txid', fee: 15000n };
        },
        fetchFn: async () => ({ ok: true }),
        zalletRpcUrl: 'http://127.0.0.1:8182',
      }
    );
    assert.strictEqual(zalletCalled, 1);
    assert.strictEqual(minerCalled, 0);
    assert.strictEqual(res.via, 'zallet');
    assert.strictEqual(res.txid, 'zallet-txid');
    assert.strictEqual(res.fee, 15000n);
    assert.strictEqual(client.closed, true);
  });

  it('falls back to the miner path on full stack when Zallet is unreachable', async () => {
    let minerCalled = 0;
    const client = makeClient();
    const res = await fundOnStack(
      { address, zatoshis: 100000000n, endpoint: '127.0.0.1:39067', preset: 'regtest-full' },
      {
        createClient: () => client,
        fundViaMiner: async () => {
          minerCalled++;
          return { txid: 'miner-fallback', fee: 10000n };
        },
        fundViaZallet: async () => {
          throw new Error('should not be called');
        },
        fetchFn: async () => {
          throw new Error('fetch failed');
        },
        zalletRpcUrl: 'http://127.0.0.1:8182',
      }
    );
    assert.strictEqual(minerCalled, 1);
    assert.strictEqual(res.via, 'miner');
    assert.strictEqual(res.txid, 'miner-fallback');
  });

  it('names the unreachable indexer and stack instead of returning fetch failed', async () => {
    const client = makeClient();
    await assert.rejects(
      () =>
        fundOnStack(
          { address, zatoshis: 100000000n, endpoint: '127.0.0.1:39067', preset: 'regtest-lightwalletd' },
          {
            createClient: () => client,
            fundViaMiner: async () => {
              throw new Error('connect ECONNREFUSED 127.0.0.1:39067');
            },
          }
        ),
      (err) => {
        assert.match(err.message, /Could not connect to lightwalletd indexer at 127\.0\.0\.1:39067/);
        assert.match(err.message, /ECONNREFUSED/);
        assert.match(err.message, /zcash-dev regtest up --stack lightwalletd/);
        return true;
      }
    );
    assert.strictEqual(client.closed, true);
  });

  it('names Zallet and the full indexer when both are unreachable on full stack', async () => {
    const client = makeClient();
    await assert.rejects(
      () =>
        fundOnStack(
          { address, zatoshis: 100000000n, endpoint: '127.0.0.1:39067', preset: 'regtest-full' },
          {
            createClient: () => client,
            fundViaMiner: async () => {
              throw new Error('fetch failed');
            },
            fetchFn: async () => {
              throw new Error('fetch failed');
            },
            zalletRpcUrl: 'http://127.0.0.1:8182',
          }
        ),
      (err) => {
        assert.match(err.message, /Could not connect to full indexer at 127\.0\.0\.1:39067/);
        assert.match(err.message, /Zallet at http:\/\/127\.0\.0\.1:8182 is not reachable/);
        return true;
      }
    );
  });

  it('reports a Zallet connection failure on full stack with the Zallet URL', async () => {
    const client = makeClient();
    await assert.rejects(
      () =>
        fundOnStack(
          { address, zatoshis: 100000000n, endpoint: '127.0.0.1:39067', preset: 'regtest-full' },
          {
            createClient: () => client,
            fundViaZallet: async () => {
              throw new Error('fetch failed');
            },
            fetchFn: async () => ({ ok: true }),
            zalletRpcUrl: 'http://127.0.0.1:8182',
          }
        ),
      (err) => {
        assert.match(err.message, /Could not connect to Zallet at http:\/\/127\.0\.0\.1:8182 on the full stack/);
        return true;
      }
    );
  });

  it('detects connection failure strings', () => {
    assert.strictEqual(isConnectionFailure('fetch failed'), true);
    assert.strictEqual(isConnectionFailure('connect ECONNREFUSED 127.0.0.1:8182'), true);
    assert.strictEqual(isConnectionFailure('14 UNAVAILABLE: No connection established'), true);
    assert.strictEqual(isConnectionFailure('Invalid address'), false);
  });
});
