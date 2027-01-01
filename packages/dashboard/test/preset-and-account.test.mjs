import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { resolveInitialPreset, DEFAULT_PRESET } from '../src/app/preset-resolution.ts';
import { resolveRegtestAccountSelection } from '../src/app/api/account/account-selection.ts';
import { formatSendReceiptText } from '../src/app/components/receipt-format.ts';

describe('Dashboard preset resolution order', () => {
  it('prefers URL > localStorage > project default > regtest-lightwalletd', () => {
    assert.strictEqual(
      resolveInitialPreset({
        urlPreset: 'regtest-full',
        storagePreset: 'regtest-zaino',
        projectPreset: 'testnet',
      }),
      'regtest-full'
    );

    assert.strictEqual(
      resolveInitialPreset({
        urlPreset: null,
        storagePreset: 'regtest-zaino',
        projectPreset: 'regtest-full',
      }),
      'regtest-zaino'
    );

    assert.strictEqual(
      resolveInitialPreset({
        urlPreset: 'invalid-preset',
        storagePreset: 'also-invalid',
        projectPreset: 'regtest-full',
      }),
      'regtest-full'
    );

    assert.strictEqual(
      resolveInitialPreset({
        urlPreset: null,
        storagePreset: null,
        projectPreset: null,
      }),
      DEFAULT_PRESET
    );
  });
});

describe('Dashboard regtest account selection', () => {
  it('defaults to project account when ZCASH_MNEMONIC is present and labels fixtures clearly', () => {
    const sel = resolveRegtestAccountSelection({
      requestedSource: 'auto',
      requestedIndex: 0,
      hasProjectMnemonic: true,
      projectAccountIndex: 0,
    });
    assert.strictEqual(sel.source, 'project');
    assert.strictEqual(sel.label, 'App account (.env.local)');
    assert.strictEqual(sel.hasProjectAccount, true);
    assert.strictEqual(sel.availableAccounts.length, 4);
    assert.strictEqual(sel.availableAccounts[0].label, 'App account (.env.local)');
    assert.strictEqual(sel.availableAccounts[1].label, 'Fixture account 0 (public test key)');
  });

  it('allows selecting a fixture account even when project account exists', () => {
    const sel = resolveRegtestAccountSelection({
      requestedSource: 'fixture',
      requestedIndex: 1,
      hasProjectMnemonic: true,
    });
    assert.strictEqual(sel.source, 'fixture');
    assert.strictEqual(sel.index, 1);
    assert.strictEqual(sel.label, 'Fixture account 1 (public test key)');
  });

  it('falls back to fixture account 0 when no project mnemonic is present', () => {
    const sel = resolveRegtestAccountSelection({
      requestedSource: 'auto',
      requestedIndex: 0,
      hasProjectMnemonic: false,
      projectNetwork: 'regtest',
    });
    assert.strictEqual(sel.source, 'fixture');
    assert.strictEqual(sel.index, 0);
    assert.strictEqual(sel.hasProjectAccount, false);
    assert.strictEqual(sel.availableAccounts.length, 3);
  });

  it('never offers or uses project mnemonic for mainnet or testnet projects', () => {
    for (const projectNetwork of ['mainnet', 'testnet']) {
      const sel = resolveRegtestAccountSelection({
        requestedSource: 'project',
        requestedIndex: 0,
        hasProjectMnemonic: true,
        projectNetwork,
      });
      assert.strictEqual(sel.source, 'fixture', `${projectNetwork} must not use project account`);
      assert.strictEqual(sel.hasProjectAccount, false, `${projectNetwork} hasProjectAccount must be false`);
      assert.strictEqual(sel.availableAccounts.length, 3, `${projectNetwork} must only list fixture accounts`);
    }
  });
});

describe('Dashboard SendTab receipt formatting', () => {
  it('formats fee known/unknown and mined/not-mined states without ever printing "null"', () => {
    const knownMined = formatSendReceiptText({
      txid: 'aa'.repeat(32),
      amount: '1.0',
      fee: '5000',
      to: 'uregtest1...',
      confirmed: true,
      minedHeight: 112,
    });
    assert.strictEqual(knownMined.heading, '✓ Confirmed in block 112');
    assert.strictEqual(knownMined.feeText, '5000 zatoshis');

    const unknownMined = formatSendReceiptText({
      txid: 'bb'.repeat(32),
      amount: '1.0',
      fee: null,
      to: 'uregtest1...',
      confirmed: true,
      minedHeight: 113,
    });
    assert.strictEqual(unknownMined.heading, '✓ Confirmed in block 113');
    assert.strictEqual(unknownMined.feeText, 'unknown (not reported by node)');
    assert.ok(!unknownMined.feeText.includes('null'));

    const knownUnmined = formatSendReceiptText({
      txid: 'cc'.repeat(32),
      amount: '0.5',
      fee: '2000',
      to: 'uregtest1...',
      confirmed: false,
      minedHeight: null,
    });
    assert.strictEqual(knownUnmined.heading, '⏳ Submitted to the mempool: mine a block to confirm');
    assert.strictEqual(knownUnmined.feeText, '2000 zatoshis');

    const unknownUnmined = formatSendReceiptText({
      txid: 'dd'.repeat(32),
      amount: '0.5',
      fee: 'null',
      to: 'uregtest1...',
      confirmed: false,
      minedHeight: null,
    });
    assert.strictEqual(unknownUnmined.heading, '⏳ Submitted to the mempool: mine a block to confirm');
    assert.strictEqual(unknownUnmined.feeText, 'unknown (not reported by node)');
    assert.ok(!unknownUnmined.feeText.includes('null'));
  });
});
