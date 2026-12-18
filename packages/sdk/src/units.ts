/** Number of zatoshis in 1 ZEC (`10^8`). */
export const ZATOSHIS_PER_ZEC = 100_000_000n;

/** Maximum Zcash supply in zatoshis (21,000,000 ZEC). */
export const MAX_MONEY_ZATOSHIS = 21_000_000n * ZATOSHIS_PER_ZEC;

/**
 * Converts an exact decimal ZEC string into zatoshis (`bigint`) without floating-point arithmetic.
 *
 * Accepts unsigned decimal strings with optional 1 to 8 fractional digits (e.g. `"1"`, `"1.5"`, `"0.00000001"`).
 * Leading/trailing whitespace is trimmed. Signs (`+`/`-`), exponents (`1e3`), leading/trailing dots (`".5"`, `"1."`),
 * non-string inputs, more than 8 fractional digits, and values above `MAX_MONEY_ZATOSHIS` (`21,000,000` ZEC) are rejected.
 *
 * Note: `"0"` (or `"0.0"`) returns `0n`; callers such as `send()` and CLI commands enforce `> 0n` separately.
 */
export function zecToZatoshis(zec: string): bigint {
  if (typeof zec !== 'string') {
    throw new TypeError(`Invalid ZEC amount: expected a string, got ${typeof zec}.`);
  }
  const trimmed = zec.trim();
  if (!trimmed || !/^\d+(\.\d{1,8})?$/.test(trimmed)) {
    throw new Error(
      `Invalid ZEC amount: "${zec}". Expected a non-negative decimal string with up to 8 decimal places (e.g. "1.5").`
    );
  }
  const [whole, fraction = ''] = trimmed.split('.');
  const total = BigInt(whole) * ZATOSHIS_PER_ZEC + BigInt(fraction.padEnd(8, '0'));
  if (total > MAX_MONEY_ZATOSHIS) {
    throw new RangeError(
      `ZEC amount "${zec}" (${total} zatoshis) exceeds maximum supply (${MAX_MONEY_ZATOSHIS} zatoshis / 21,000,000 ZEC).`
    );
  }
  return total;
}

/**
 * Formats an exact zatoshi `bigint` into a human-readable ZEC decimal string without floating-point arithmetic,
 * trimming trailing fractional zeros (e.g. `100_000_000n` -> `"1"`, `150_000_000n` -> `"1.5"`, `1n` -> `"0.00000001"`).
 */
export function zatoshisToZec(zatoshis: bigint): string {
  if (typeof zatoshis !== 'bigint') {
    throw new TypeError(`Invalid zatoshi amount: expected a bigint, got ${typeof zatoshis}.`);
  }
  const neg = zatoshis < 0n;
  const abs = neg ? -zatoshis : zatoshis;
  const whole = abs / ZATOSHIS_PER_ZEC;
  const fracRaw = (abs % ZATOSHIS_PER_ZEC).toString().padStart(8, '0');
  const frac = fracRaw.replace(/0+$/, '');
  const sign = neg ? '-' : '';
  return frac.length > 0 ? `${sign}${whole}.${frac}` : `${sign}${whole}`;
}
