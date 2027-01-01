export interface SendReceiptData {
  txid: string;
  amount: string;
  fee?: string | number | bigint | null;
  to: string;
  confirmed?: boolean;
  minedHeight?: number | null;
  reason?: string | null;
}

export function formatSendReceiptText(receipt: SendReceiptData): {
  heading: string;
  feeText: string;
} {
  let heading = '⏳ Submitted to the mempool: mine a block to confirm';
  if (receipt.confirmed && receipt.minedHeight) {
    heading = `✓ Confirmed in block ${receipt.minedHeight}`;
  } else if (receipt.minedHeight && !receipt.confirmed) {
    heading = `⏳ ${receipt.reason || `Mined block ${receipt.minedHeight}, but the indexer has not caught up yet; retry in a few seconds`}`;
  }

  const hasKnownFee =
    receipt.fee !== null &&
    receipt.fee !== undefined &&
    String(receipt.fee).trim() !== '' &&
    String(receipt.fee).trim().toLowerCase() !== 'null';
  const feeText = hasKnownFee ? `${receipt.fee} zatoshis` : 'unknown (not reported by node)';

  return { heading, feeText };
}
