/**
 * ZIP 316 Unified Address (Bech32m + F4Jumble + TLV receiver) decoder.
 *
 * Why receiver decoding is required:
 * `account.getUnifiedAddress(i)` derives a UA containing all receivers available
 * in the UFVK (e.g., transparent P2PKH + Sapling + Orchard/Ironwood), whereas
 * compact-block note decryption (`detectIncoming` / `tryDecryptAction`) formats
 * `note.recipient` as an Orchard-only UA containing just the 43-byte Orchard
 * receiver (typecode 0x03). String equality between the two always returns false,
 * so deposit matching compares the decoded network HRP and Orchard receiver bytes.
 */

const BECH32M_CONST = 0x2bc830a3;
const CHARSET = 'qpzry9x8gf2tvdw0s3jn54khce6mua7l';
const GEN = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];

export const TYPECODE_P2PKH = 0x00;
export const TYPECODE_P2SH = 0x01;
export const TYPECODE_SAPLING = 0x02;
export const TYPECODE_ORCHARD = 0x03;

const IV = [
  0x6a09e667f3bcc908n,
  0xbb67ae8584caa73bn,
  0x3c6ef372fe94f82bn,
  0xa54ff53a5f1d36f1n,
  0x510e527fade682d1n,
  0x9b05688c2b3e6c1fn,
  0x1f83d9abfb41bd6bn,
  0x5be0cd19137e2179n,
];

const SIGMA = [
  [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
  [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
  [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
  [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
  [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
  [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
  [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
  [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
  [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
  [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
  [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
  [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];

const MASK64 = (1n << 64n) - 1n;

function rotr64(x, n) {
  return ((x >> BigInt(n)) | (x << BigInt(64 - n))) & MASK64;
}

function blake2b(input, outlen, personal) {
  const h = [...IV];
  const param = new Uint8Array(64);
  param[0] = outlen;
  param[2] = 1;
  param[3] = 1;
  if (personal) {
    param.set(personal, 48);
  }
  const pv = new DataView(param.buffer);
  for (let i = 0; i < 8; i++) {
    h[i] ^= pv.getBigUint64(i * 8, true);
  }

  const paddedLen = Math.max(128, Math.ceil(input.length / 128) * 128);
  const buf = new Uint8Array(paddedLen);
  buf.set(input);

  for (let off = 0; off < buf.length; off += 128) {
    const last = off + 128 >= buf.length;
    const t = BigInt(Math.min(off + 128, input.length));
    const m = [];
    const dv = new DataView(buf.buffer, off, 128);
    for (let i = 0; i < 16; i++) {
      m.push(dv.getBigUint64(i * 8, true));
    }
    const v = [...h, ...IV];
    v[12] ^= t & MASK64;
    v[13] ^= t >> 64n;
    if (last) v[14] ^= MASK64;

    const G = (a, b, c, d, x, y) => {
      v[a] = (v[a] + v[b] + x) & MASK64;
      v[d] = rotr64(v[d] ^ v[a], 32);
      v[c] = (v[c] + v[d]) & MASK64;
      v[b] = rotr64(v[b] ^ v[c], 24);
      v[a] = (v[a] + v[b] + y) & MASK64;
      v[d] = rotr64(v[d] ^ v[a], 16);
      v[c] = (v[c] + v[d]) & MASK64;
      v[b] = rotr64(v[b] ^ v[c], 63);
    };

    for (let r = 0; r < 12; r++) {
      const s = SIGMA[r];
      G(0, 4, 8, 12, m[s[0]], m[s[1]]);
      G(1, 5, 9, 13, m[s[2]], m[s[3]]);
      G(2, 6, 10, 14, m[s[4]], m[s[5]]);
      G(3, 7, 11, 15, m[s[6]], m[s[7]]);
      G(0, 5, 10, 15, m[s[8]], m[s[9]]);
      G(1, 6, 11, 12, m[s[10]], m[s[11]]);
      G(2, 7, 8, 13, m[s[12]], m[s[13]]);
      G(3, 4, 9, 14, m[s[14]], m[s[15]]);
    }

    for (let i = 0; i < 8; i++) {
      h[i] ^= v[i] ^ v[i + 8];
    }
  }

  const out = new Uint8Array(64);
  const odv = new DataView(out.buffer);
  for (let i = 0; i < 8; i++) {
    odv.setBigUint64(i * 8, h[i], true);
  }
  return out.slice(0, outlen);
}

function polymod(values) {
  let chk = 1;
  for (const v of values) {
    const b = chk >>> 25;
    chk = ((chk & 0x1ffffff) << 5) ^ v;
    for (let i = 0; i < 5; i++) {
      if ((b >>> i) & 1) chk ^= GEN[i];
    }
  }
  return chk;
}

function hrpExpand(hrp) {
  const ret = [];
  for (let i = 0; i < hrp.length; i++) ret.push(hrp.charCodeAt(i) >>> 5);
  ret.push(0);
  for (let i = 0; i < hrp.length; i++) ret.push(hrp.charCodeAt(i) & 31);
  return ret;
}

function bech32mDecode(str) {
  if (typeof str !== 'string') throw new Error('Unified Address must be a string');
  const pos = str.lastIndexOf('1');
  if (pos < 1 || pos + 7 > str.length) {
    throw new Error(`Invalid Unified Address bech32m encoding: ${str.slice(0, 24)}`);
  }
  const hrp = str.slice(0, pos).toLowerCase();
  const data = [];
  for (let i = pos + 1; i < str.length; i++) {
    const idx = CHARSET.indexOf(str[i].toLowerCase());
    if (idx === -1) throw new Error('Invalid bech32m character in Unified Address');
    data.push(idx);
  }
  if (polymod([...hrpExpand(hrp), ...data]) !== BECH32M_CONST) {
    throw new Error('Invalid bech32m checksum in Unified Address');
  }
  const words = data.slice(0, -6);
  let acc = 0;
  let bits = 0;
  const out = [];
  for (const v of words) {
    acc = (acc << 5) | v;
    bits += 5;
    while (bits >= 8) {
      bits -= 8;
      out.push((acc >>> bits) & 0xff);
    }
  }
  if (bits >= 5 || ((acc << (8 - bits)) & 0xff) !== 0) {
    throw new Error('Invalid bech32m padding in Unified Address');
  }
  return { hrp, bytes: new Uint8Array(out) };
}

function f4jumbleInv(buf) {
  const m = buf.length;
  if (m < 38 || m > 4194368) {
    throw new Error(`Invalid F4Jumble length: ${m}`);
  }
  const lL = Math.min(64, Math.floor(m / 2));
  const lR = m - lL;
  const x = buf.slice(0, lL);
  const y = buf.slice(lL);

  const hPers = (i) => {
    const p = Buffer.from('UA_F4Jumble_H\x00\x00\x00');
    p[13] = i;
    return p;
  };
  const gPers = (i, j) => {
    const p = Buffer.from('UA_F4Jumble_G\x00\x00\x00');
    p[13] = i;
    p[14] = j & 0xff;
    p[15] = (j >> 8) & 0xff;
    return p;
  };

  const xor = (a, b) => {
    for (let i = 0; i < a.length; i++) a[i] ^= b[i];
  };

  const H = (i, u) => blake2b(u, lL, hPers(i));
  const G = (i, u) => {
    const out = new Uint8Array(lR);
    const ceiled = Math.ceil(lR / 64);
    for (let j = 0; j < ceiled; j++) {
      const chunk = blake2b(u, 64, gPers(i, j));
      out.set(chunk.slice(0, Math.min(64, lR - j * 64)), j * 64);
    }
    return out;
  };

  xor(x, H(1, y));
  xor(y, G(1, x));
  xor(x, H(0, y));
  xor(y, G(0, x));

  const res = new Uint8Array(m);
  res.set(x, 0);
  res.set(y, lL);
  return res;
}

function readCompactSize(buf, state) {
  if (state.off >= buf.length) throw new Error('Unexpected EOF in UA TLV');
  const first = buf[state.off++];
  if (first < 253) return first;
  if (first === 253) {
    if (state.off + 2 > buf.length) throw new Error('Unexpected EOF in CompactSize');
    const val = buf[state.off] | (buf[state.off + 1] << 8);
    state.off += 2;
    return val;
  }
  throw new Error('Unsupported CompactSize in UA TLV');
}

/**
 * Decodes a ZIP 316 Unified Address into `{ hrp, receivers }` where `receivers`
 * maps receiver typecode (e.g. `0x03` for Orchard/Ironwood) to lowercase hex bytes.
 */
export function decodeUnifiedAddress(ua) {
  const { hrp, bytes } = bech32mDecode(ua);
  const unjumbled = f4jumbleInv(bytes);
  if (unjumbled.length < 16) {
    throw new Error('Unified Address shorter than 16-byte HRP padding');
  }

  const raw = unjumbled.slice(0, unjumbled.length - 16);
  const tail = unjumbled.slice(unjumbled.length - 16);
  const expectedTail = new Uint8Array(16);
  const hrpBytes = Buffer.from(hrp, 'ascii');
  if (hrpBytes.length > 16) throw new Error('Invalid UA HRP length');
  expectedTail.set(hrpBytes);
  if (!Buffer.from(tail).equals(Buffer.from(expectedTail))) {
    throw new Error('Unified Address HRP padding mismatch');
  }

  const state = { off: 0 };
  const receivers = new Map();
  while (state.off < raw.length) {
    const typecode = readCompactSize(raw, state);
    const len = readCompactSize(raw, state);
    if (state.off + len > raw.length) {
      throw new Error('Unified Address receiver exceeds payload length');
    }
    const valHex = Buffer.from(raw.slice(state.off, state.off + len)).toString('hex');
    state.off += len;
    receivers.set(typecode, valHex);
  }

  return { hrp, receivers };
}

/**
 * Extracts `{ hrp, orchardReceiverHex }` from a Unified Address string.
 * Returns null if the string cannot be decoded or has no 43-byte Orchard receiver.
 */
export function extractOrchardReceiver(ua) {
  const { hrp, receivers } = decodeUnifiedAddress(ua);
  const orchardHex = receivers.get(TYPECODE_ORCHARD);
  if (!orchardHex || orchardHex.length !== 86) {
    return null;
  }
  return { hrp, orchardReceiverHex: orchardHex };
}

/**
 * Compares two Unified Addresses by decoding their ZIP 316 payloads and comparing
 * network HRP and 43-byte Orchard/Ironwood receiver (`typecode = 0x03`).
 */
export function recipientsMatch(noteRecipientUa, orderPaymentUa) {
  if (!noteRecipientUa || !orderPaymentUa) return false;
  const a = extractOrchardReceiver(noteRecipientUa);
  const b = extractOrchardReceiver(orderPaymentUa);
  if (!a || !b) return false;
  return a.hrp === b.hrp && a.orchardReceiverHex === b.orchardReceiverHex;
}
