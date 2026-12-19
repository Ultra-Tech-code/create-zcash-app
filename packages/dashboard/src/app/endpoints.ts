export type Network = 'regtest' | 'testnet' | 'mainnet';

export type PresetId =
  | 'regtest-lightwalletd'
  | 'regtest-zaino'
  | 'regtest-full'
  | 'testnet'
  | 'testnet-local'
  | 'mainnet';

export interface NetworkPreset {
  id: PresetId;
  label: string;
  network: Network;
  endpoint: string;
  description: string;
  isLocal?: boolean;
  miningRpcUrl?: string;
  supportsZalletFaucet?: boolean;
}

export const NETWORK_PRESETS: Record<PresetId, NetworkPreset> = {
  'regtest-lightwalletd': {
    id: 'regtest-lightwalletd',
    label: 'Regtest - Lightwalletd (Default, 127.0.0.1:39067)',
    network: 'regtest',
    endpoint: '127.0.0.1:39067',
    description: 'Tier 1: Zebra 8.0.0 + Lightwalletd v0.7.0 with NU8 (0x42e13092) active at block 5',
    isLocal: true,
    miningRpcUrl: 'http://127.0.0.1:39232',
    supportsZalletFaucet: false,
  },
  'regtest-zaino': {
    id: 'regtest-zaino',
    label: 'Regtest - Zaino (Experimental RPC, 127.0.0.1:38137)',
    network: 'regtest',
    endpoint: '127.0.0.1:38137',
    description:
      'Tier 2: Zebra 8.0.0 + Zaino (RPC backend, NU7-only 0x77190ad9; cannot parse NU8 yet; unencrypted plain-text gRPC regtest-only)',
    isLocal: true,
    miningRpcUrl: 'http://127.0.0.1:39232',
    supportsZalletFaucet: false,
  },
  'regtest-full': {
    id: 'regtest-full',
    label: 'Regtest - Full Stack (Zallet + Lightwalletd, 127.0.0.1:39067)',
    network: 'regtest',
    endpoint: '127.0.0.1:39067',
    description: 'Tier 3: Zebra 8.0.0 + Zallet v0.1.0-beta.5 (:8182) + Lightwalletd v0.7.0 (:39067), NU8 (0x42e13092) active at block 5',
    isLocal: true,
    miningRpcUrl: 'http://127.0.0.1:39232',
    supportsZalletFaucet: true,
  },
  testnet: {
    id: 'testnet',
    label: 'Testnet (testnet.zec.rocks:443)',
    network: 'testnet',
    endpoint: 'testnet.zec.rocks:443',
    description: 'Public Lightwalletd on Zcash testnet',
    isLocal: false,
    supportsZalletFaucet: false,
  },
  'testnet-local': {
    id: 'testnet-local',
    label: 'Testnet - local lightwalletd (127.0.0.1:39167, if reachable)',
    network: 'testnet',
    endpoint: '127.0.0.1:39167',
    description: 'Local lightwalletd connected to local testnet Zebra node',
    isLocal: true,
    supportsZalletFaucet: false,
  },
  mainnet: {
    id: 'mainnet',
    label: 'Mainnet (zec.rocks:443)',
    network: 'mainnet',
    endpoint: 'zec.rocks:443',
    description: 'Public Lightwalletd on Zcash mainnet (Watch-only)',
    isLocal: false,
    supportsZalletFaucet: false,
  },
};

export const ALLOWED_ENDPOINTS = [
  '127.0.0.1:39067',
  '127.0.0.1:38137',
  '127.0.0.1:39167',
  'testnet.zec.rocks:443',
  'zec.rocks:443',
];

export const NETWORK_ENDPOINTS: Record<Network, string> = {
  regtest: '127.0.0.1:39067',
  testnet: 'testnet.zec.rocks:443',
  mainnet: 'zec.rocks:443',
};

export function isAllowedEndpoint(endpointStr: string): boolean {
  const trimmed = endpointStr.trim();
  if (ALLOWED_ENDPOINTS.includes(trimmed)) return true;
  for (const preset of Object.values(NETWORK_PRESETS)) {
    if (preset.endpoint === trimmed) return true;
  }
  return false;
}

export function resolveAllowedEndpoint(options: {
  presetParam?: PresetId | null;
  network?: Network;
  queryEndpoint?: string | null;
  customEndpoint?: string | null;
}): string {
  const { presetParam, network = 'regtest', queryEndpoint, customEndpoint } = options;

  // 1. Custom endpoint is accepted only if:
  //    (a) it equals a NETWORK_PRESETS or ALLOWED_ENDPOINTS entry, OR
  //    (b) server explicitly opts in via process.env.ZCASH_ALLOW_CUSTOM_ENDPOINT === '1' (dev opt-in).
  // Never accept an arbitrary custom endpoint from requests unless (a) or (b) holds.
  if (customEndpoint && typeof customEndpoint === 'string' && customEndpoint.trim()) {
    const trimmed = customEndpoint.trim();
    const isAllowCustom = process.env.ZCASH_ALLOW_CUSTOM_ENDPOINT === '1';
    if (isAllowedEndpoint(trimmed) || isAllowCustom) {
      return trimmed;
    }
  }

  // 2. Preset endpoint takes precedence if preset is specified
  if (presetParam && NETWORK_PRESETS[presetParam]) {
    return NETWORK_PRESETS[presetParam].endpoint;
  }

  // 3. Accept queryEndpoint only if it is explicitly in ALLOWED_ENDPOINTS (matching a preset endpoint)
  if (queryEndpoint && isAllowedEndpoint(queryEndpoint)) {
    return queryEndpoint.trim();
  }

  // 4. Fall back to network default endpoint
  return NETWORK_ENDPOINTS[network] || '127.0.0.1:39067';
}
