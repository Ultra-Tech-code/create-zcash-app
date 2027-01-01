import fs from 'fs';
import path from 'path';
import { createClient, dev, getBalance, detectIncoming, accountFromUfvk, accountFromMnemonic } from '@zcash-app/sdk';
import { NETWORK_PRESETS, Network, PresetId, resolveAllowedEndpoint } from '../../endpoints';
import { getSession, getSessionIdFromRequest } from '../../session';
import { resolveRegtestAccountSelection } from './account-selection';

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const presetParam = searchParams.get('preset') as PresetId | null;
  const preset = presetParam && NETWORK_PRESETS[presetParam] ? NETWORK_PRESETS[presetParam] : null;

  const network: Network = preset ? preset.network : ((searchParams.get('network') || 'regtest') as Network);
  const queryEndpoint = searchParams.get('endpoint');
  const customEndpoint = searchParams.get('customEndpoint');

  const endpoint = resolveAllowedEndpoint({
    presetParam,
    network,
    queryEndpoint,
    customEndpoint,
  });

  const fixtureIndex = parseInt(searchParams.get('index') || '0', 10);

  try {
    const sessionId = getSessionIdFromRequest(request);
    const sessionData = sessionId ? getSession(sessionId) : undefined;
    const sessionUfvk = sessionData && sessionData.network === network ? sessionData.ufvk : null;

    // Safety guard: Fixture mnemonic derivation is only permitted on regtest.
    // On mainnet and testnet, public test mnemonics are strictly prohibited; accounts are watch-only.
    if (network === 'mainnet' || network === 'testnet') {
      if (sessionUfvk) {
        const watchAcct = accountFromUfvk(sessionUfvk, network);
        const ua = watchAcct.getUnifiedAddress();
        const transparentAddress = watchAcct.getTransparentAddress ? watchAcct.getTransparentAddress() : null;
        return Response.json({
          success: true,
          status: 'ready',
          message: `Watch-only account active on ${network}`,
          accountIndex: fixtureIndex,
          preset: presetParam || undefined,
          network,
          endpoint,
          unifiedAddress: ua,
          transparentAddress: transparentAddress || null,
          ufvk: sessionUfvk,
          isWatchOnly: true,
          hasImportedKey: true,
          birthday: sessionData?.birthday,
          balances: null,
          notes: [],
        });
      }

      return Response.json({
        success: true,
        status: 'ready',
        message: `${network === 'mainnet' ? 'Mainnet' : 'Testnet'} is watch-only in this dashboard. Public fixture mnemonics are refused. Import a Unified Full Viewing Key (UFVK) to view account history.`,
        accountIndex: fixtureIndex,
        preset: presetParam || undefined,
        network,
        endpoint,
        unifiedAddress: null,
        transparentAddress: null,
        ufvk: null,
        isWatchOnly: true,
        hasImportedKey: false,
        balances: null,
        notes: [],
      });
    }

    let projectNetwork = (process.env.ZCASH_NETWORK || 'regtest').trim().toLowerCase();
    try {
      const rootDir = process.env.ZCASH_PROJECT_DIR || process.cwd();
      const cfgPath = path.resolve(rootDir, 'zcash.config.json');
      if (fs.existsSync(cfgPath)) {
        const cfg = JSON.parse(fs.readFileSync(cfgPath, 'utf8'));
        if (typeof cfg?.network === 'string' && cfg.network.trim()) {
          projectNetwork = cfg.network.trim().toLowerCase();
        }
      }
    } catch {}

    const projectMnemonic = projectNetwork === 'regtest' ? (process.env.ZCASH_MNEMONIC || '').trim() : '';
    const projectAccountIndex = parseInt(process.env.ZCASH_ACCOUNT_INDEX || '0', 10) || 0;
    const requestedSource = searchParams.get('source');
    const selection = resolveRegtestAccountSelection({
      requestedSource,
      requestedIndex: fixtureIndex,
      hasProjectMnemonic: Boolean(projectMnemonic),
      projectAccountIndex,
      projectNetwork,
    });

    const acct =
      selection.source === 'project'
        ? accountFromMnemonic(projectMnemonic, selection.index, 'regtest')
        : dev.fixtures.account(selection.index, network as any);
    const ua = acct.getUnifiedAddress();
    const ufvk = acct.getUnifiedFullViewingKey();
    const transparentAddress = acct.getTransparentAddress ? acct.getTransparentAddress() : undefined;

    let balances: any = null;
    let incomingNotes: any[] = [];
    let status: 'ready' | 'syncing' | 'error' = 'ready';
    let message = 'Account ready and synchronized';

    // Balance and note scanning for regtest
    if (network === 'regtest') {
      try {
        const client = createClient({ endpoint, network });
        const rawBalances = await getBalance(client, acct);
        balances = {
          orchard: rawBalances.orchard.toString(),
          ironwood: rawBalances.ironwood.toString(),
          sapling: rawBalances.sapling.toString(),
          transparent: rawBalances.transparent.toString(),
          total: rawBalances.total.toString(),
          confirmed: {
            orchard: rawBalances.confirmed.orchard.toString(),
            ironwood: rawBalances.confirmed.ironwood.toString(),
            sapling: rawBalances.confirmed.sapling.toString(),
            transparent: rawBalances.confirmed.transparent.toString(),
            total: rawBalances.confirmed.total.toString(),
          },
          pending: {
            orchard: rawBalances.pending.orchard.toString(),
            ironwood: rawBalances.pending.ironwood.toString(),
            sapling: rawBalances.pending.sapling.toString(),
            transparent: rawBalances.pending.transparent.toString(),
            total: rawBalances.pending.total.toString(),
          },
        };
        const { notes } = await detectIncoming(client, acct);
        incomingNotes = notes.map((n) => ({
          ...n,
          value: n.value.toString(),
        }));
        await client.close();
      } catch (e: any) {
        const errMsg = e?.message || String(e);
        if (errMsg.toLowerCase().includes('syncing') || errMsg.toLowerCase().includes('catching up')) {
          status = 'syncing';
          message = `Node is syncing: ${errMsg}`;
        } else {
          status = 'error';
          message = `Failed to query node on ${endpoint}: ${errMsg}`;
        }
        // Do NOT swallow errors into silent zeros; keep balances as null
        balances = null;
        incomingNotes = [];
      }
    }

    return Response.json({
      success: status !== 'error',
      status,
      message,
      accountIndex: selection.index,
      accountSource: selection.source,
      accountLabel: selection.label,
      hasProjectAccount: selection.hasProjectAccount,
      availableAccounts: selection.availableAccounts,
      preset: presetParam || undefined,
      network,
      endpoint,
      unifiedAddress: ua,
      transparentAddress,
      ufvk,
      isWatchOnly: false,
      balances,
      notes: incomingNotes,
    });
  } catch (err: any) {
    return Response.json(
      {
        success: false,
        status: 'error',
        message: err.message || 'Account derivation failed',
        error: err.message || 'Account derivation failed',
      },
      { status: 400 }
    );
  }
}
