/**
 * Importable Checkout Service module.
 *
 * Extracted from checkout.mjs with injectable `detect` and `getBlockHeight` hooks
 * so callers and tests can feed notes deterministically.
 */

import {
  createClient,
  accountFromUfvk,
  accountFromMnemonic,
  detectIncoming,
} from '@zcash-app/sdk';

const DEFAULT_ENDPOINT = process.env.ZCASH_ENDPOINT || '127.0.0.1:39067';
const DEFAULT_NETWORK = process.env.ZCASH_NETWORK || 'regtest';

/**
 * @typedef {Object} Order
 * @property {string} id
 * @property {number} diversifierIndex
 * @property {string} paymentAddress
 * @property {bigint} amountZatoshis
 * @property {'PENDING' | 'DETECTED' | 'PAID'} status
 * @property {string} [txid]
 * @property {number} [confirmations]
 * @property {number} [detectedHeight]
 */

export class CheckoutService {
  constructor(
    ufvkOrMnemonic,
    network = DEFAULT_NETWORK,
    endpoint = DEFAULT_ENDPOINT,
    { detect = null, getBlockHeight = null, client = null } = {}
  ) {
    this.network = network;
    this.endpoint = endpoint;
    this.client = client ?? (detect && getBlockHeight ? null : createClient({ endpoint, network }));

    if (typeof ufvkOrMnemonic === 'object' && ufvkOrMnemonic !== null) {
      this.account = ufvkOrMnemonic;
    } else if (ufvkOrMnemonic.startsWith('uview')) {
      this.account = accountFromUfvk(ufvkOrMnemonic, network);
    } else {
      this.account = accountFromMnemonic(ufvkOrMnemonic, 0, network);
    }

    this._detect = detect ?? ((opts) => detectIncoming(this.client, this.account, opts));
    this._getBlockHeight =
      getBlockHeight ??
      (async () => {
        const info = await this.client.getInfo();
        return Number(info.blockHeight);
      });

    this.orders = new Map();
    this.nextDiversifier = 1;
  }

  createOrder(orderId, amountZatoshis) {
    const diversifierIndex = this.nextDiversifier++;
    const paymentAddress = this.account.getUnifiedAddress(diversifierIndex);

    const order = {
      id: orderId,
      diversifierIndex,
      paymentAddress,
      amountZatoshis: BigInt(amountZatoshis),
      status: 'PENDING',
    };

    this.orders.set(orderId, order);
    return order;
  }

  async checkOrder(orderId, requiredConfs = 1) {
    const order = this.orders.get(orderId);
    if (!order) throw new Error(`Order ${orderId} not found`);
    if (order.status === 'PAID') return order;

    const currentHeight = await this._getBlockHeight();
    const { notes } = await this._detect();

    for (const note of notes) {
      if (note.value >= order.amountZatoshis) {
        const confs = currentHeight >= note.height ? currentHeight - note.height + 1 : 0;
        order.txid = note.txid;
        order.detectedHeight = note.height;
        order.confirmations = confs;

        if (confs >= requiredConfs) {
          order.status = 'PAID';
        } else {
          order.status = 'DETECTED';
        }
        break;
      }
    }

    return order;
  }

  async close() {
    if (this.client && typeof this.client.close === 'function') {
      await this.client.close();
    }
  }
}
