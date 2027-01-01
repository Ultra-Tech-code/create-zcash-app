import type { PresetId } from './endpoints';

export const PRESET_STORAGE_KEY = 'zcash_dashboard_preset';
export const DEFAULT_PRESET: PresetId = 'regtest-lightwalletd';
const VALID_PRESET_IDS = new Set<string>([
  'regtest-lightwalletd',
  'regtest-zaino',
  'regtest-full',
  'testnet',
  'testnet-local',
  'mainnet',
]);

export function isValidPresetId(value: unknown): value is PresetId {
  return typeof value === 'string' && VALID_PRESET_IDS.has(value);
}

/**
 * Resolves the initial dashboard preset in priority order:
 * 1. URL query parameter (?preset=...)
 * 2. localStorage persisted preset
 * 3. Project default (from /api/config -> ZCASH_REGTEST_STACK / zcash.config.json)
 * 4. Default ('regtest-lightwalletd')
 */
export function resolveInitialPreset(opts: {
  urlPreset?: string | null;
  storagePreset?: string | null;
  projectPreset?: string | null;
}): PresetId {
  if (isValidPresetId(opts.urlPreset)) return opts.urlPreset;
  if (isValidPresetId(opts.storagePreset)) return opts.storagePreset;
  if (isValidPresetId(opts.projectPreset)) return opts.projectPreset;
  return DEFAULT_PRESET;
}
