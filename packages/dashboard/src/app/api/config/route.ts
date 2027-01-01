import { NextResponse } from 'next/server';
import fs from 'fs';
import path from 'path';
import { NETWORK_PRESETS, PresetId } from '../../endpoints';

function derivePresetFromConfig(data: { network?: string; regtestStack?: string; endpoint?: string; preset?: string }): PresetId {
  if (process.env.ZCASH_PRESET && NETWORK_PRESETS[process.env.ZCASH_PRESET as PresetId]) {
    return process.env.ZCASH_PRESET as PresetId;
  }
  if (data.preset && NETWORK_PRESETS[data.preset as PresetId]) {
    return data.preset as PresetId;
  }
  const network = data.network || process.env.ZCASH_NETWORK || 'regtest';
  const endpoint = data.endpoint || process.env.ZCASH_ENDPOINT || '';
  const regtestStack = (data.regtestStack || process.env.ZCASH_REGTEST_STACK || '').trim().toLowerCase();
  if (network === 'testnet') {
    return endpoint.includes('39167') ? 'testnet-local' : 'testnet';
  }
  if (network === 'mainnet') {
    return 'mainnet';
  }
  if (regtestStack === 'zaino' || endpoint.includes('38137')) return 'regtest-zaino';
  if (regtestStack === 'full') return 'regtest-full';
  return 'regtest-lightwalletd';
}

export async function GET() {
  const rootDir = process.env.ZCASH_PROJECT_DIR || process.cwd();
  const configPath = path.resolve(rootDir, 'zcash.config.json');

  if (fs.existsSync(configPath)) {
    try {
      const data = JSON.parse(fs.readFileSync(configPath, 'utf8'));
      const preset = derivePresetFromConfig(data);
      const projectNetwork = (data.network || process.env.ZCASH_NETWORK || 'regtest').trim().toLowerCase();
      const hasProjectMnemonic = projectNetwork === 'regtest' && Boolean(process.env.ZCASH_MNEMONIC?.trim());
      return NextResponse.json({
        success: true,
        config: { ...data, preset, hasProjectMnemonic },
      });
    } catch (e) {}
  }

  const network = process.env.ZCASH_NETWORK || 'regtest';
  const endpoint =
    process.env.ZCASH_ENDPOINT ||
    (network === 'regtest' ? '127.0.0.1:39067' : 'testnet.zec.rocks:443');
  const preset = derivePresetFromConfig({ network, endpoint });
  const hasProjectMnemonic = network.trim().toLowerCase() === 'regtest' && Boolean(process.env.ZCASH_MNEMONIC?.trim());

  return NextResponse.json({
    success: true,
    config: {
      network,
      endpoint,
      connectionMode: process.env.ZCASH_CONNECTION_MODE || 'local',
      preset,
      hasProjectMnemonic,
    },
  });
}
