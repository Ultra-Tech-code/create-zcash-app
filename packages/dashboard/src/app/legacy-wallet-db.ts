export const LEGACY_WALLET_DB_PREFIX = '[LEGACY_WALLET_DB]';

export interface LegacyWalletDbNotice {
  dbPath: string;
  message: string;
}

/**
 * Maps a raw `[LEGACY_WALLET_DB]` error string from a dashboard API route into one
 * short, actionable notice for the UI. Returns null for any other error.
 */
export function parseLegacyWalletDbError(
  rawError: string | null | undefined
): LegacyWalletDbNotice | null {
  if (!rawError || !rawError.includes(LEGACY_WALLET_DB_PREFIX)) {
    return null;
  }
  const match = rawError.match(/Wallet database at "([^"]+)"/);
  const dbPath = match ? match[1] : '<path not reported in error>';
  const message =
    `This wallet database was created by an older alpha release (before 0.1.0-alpha.8) and cannot be opened in place. ` +
    `To fix it, back up or delete the file ${dbPath} together with ${dbPath}-wal and ${dbPath}-shm if they exist, ` +
    `then restart the dashboard to rebuild it from your viewing key and birthday height. ` +
    `No file was deleted automatically.`;
  return { dbPath, message };
}
