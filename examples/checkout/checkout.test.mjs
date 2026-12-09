import test from 'node:test';
import assert from 'node:assert/strict';
import { accountFromMnemonic, accountFromUfvk, dev, isWatchOnly } from '@zcash-app/sdk';
import { CheckoutService, REQUIRED_CONFS } from './checkout-service.mjs';
import { decodeUnifiedAddress, extractOrchardReceiver, recipientsMatch } from './ua.mjs';

const NETWORK = 'regtest';
const MERCHANT_MNEMONIC = dev.fixtures.mnemonics[1];
const MERCHANT_UFVK = accountFromMnemonic(MERCHANT_MNEMONIC, 0, NETWORK).getUnifiedFullViewingKey();

// Live Orchard-only UA observed on regtest for MERCHANT_MNEMONIC account 0, diversifier 1
const LIVE_REGTEST_DIV1_NOTE_RECIPIENT =
  'uregtest1wd66l4hh82ymhtc4afq23mfnn0kgl83kes7uvqnp7v7np0r4fs9nz80vd62tap750shutkssqvw3x5hwd7mayfdtsxmz6z3zjyugcctf';

test('watch-only enforcement: CheckoutService uses watch-only UFVK account with no spend key and rejects mnemonics/spend accounts', async () => {
  const fullAcct = accountFromMnemonic(MERCHANT_MNEMONIC, 0, NETWORK);
  assert.equal(typeof fullAcct.spendHandle, 'number');
  assert.equal(isWatchOnly(fullAcct), false);

  assert.throws(() => new CheckoutService(MERCHANT_MNEMONIC, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: [], spentNullifiers: new Set() }),
    getBlockHeight: async () => 110,
  }), /prohibited|watch-only/i);

  assert.throws(() => new CheckoutService(fullAcct, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: [], spentNullifiers: new Set() }),
    getBlockHeight: async () => 110,
  }), /watch-only|spendHandle/i);

  const watchAcct = accountFromUfvk(MERCHANT_UFVK, NETWORK);
  const service = new CheckoutService(watchAcct, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: [], spentNullifiers: new Set() }),
    getBlockHeight: async () => 110,
  });
  try {
    assert.equal(service.account.isWatchOnly, true);
    assert.equal(isWatchOnly(service.account), true);
    assert.equal('spendHandle' in service.account, false);
    assert.equal('spendingKeyBytes' in service.account, false);
  } finally {
    await service.close();
  }
});

test('ZIP 316 receiver matching aligns Orchard-only note.recipient with multi-receiver order UA and rejects other diversifiers', () => {
  const watchAcct = accountFromUfvk(MERCHANT_UFVK, NETWORK);
  const addr1 = watchAcct.getUnifiedAddress(1);
  const addr2 = watchAcct.getUnifiedAddress(2);

  // Real regtest fact: note.recipient is an Orchard-only UA string, not string-equal to addr1
  assert.notEqual(LIVE_REGTEST_DIV1_NOTE_RECIPIENT, addr1);
  assert.equal(recipientsMatch(LIVE_REGTEST_DIV1_NOTE_RECIPIENT, addr1), true);
  assert.equal(recipientsMatch(LIVE_REGTEST_DIV1_NOTE_RECIPIENT, addr2), false);

  const recv1 = extractOrchardReceiver(addr1);
  const recvNote = extractOrchardReceiver(LIVE_REGTEST_DIV1_NOTE_RECIPIENT);
  assert.ok(recv1 && recvNote);
  assert.equal(recv1.orchardReceiverHex, recvNote.orchardReceiverHex);
  assert.equal(decodeUnifiedAddress(addr1).receivers.size, 3);
  assert.equal(decodeUnifiedAddress(LIVE_REGTEST_DIV1_NOTE_RECIPIENT).receivers.size, 1);
});

test('payment to Order A does not mark Order B PAID', async () => {
  let height = 110;
  let feed = [];
  const service = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: feed, spentNullifiers: new Set() }),
    getBlockHeight: async () => height,
  });

  try {
    const orderA = service.createOrder('ORD-A', 100_000n);
    const orderB = service.createOrder('ORD-B', 100_000n);

    feed = [
      {
        pool: 'ironwood',
        value: 100_000n,
        txid: 'a'.repeat(64),
        height: 110,
        recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT, // Orchard-only UA for diversifier 1 (ORD-A)
        nullifier: '01'.repeat(32),
        cmx: '11'.repeat(32),
        treePosition: 10,
      },
    ];

    const resB = await service.checkOrder(orderB.id);
    assert.equal(resB.status, 'PENDING');
    assert.equal(resB.receivedZatoshis, 0n);

    const resA = await service.checkOrder(orderA.id);
    assert.equal(resA.status, 'PAID');
    assert.equal(resA.receivedZatoshis, 100_000n);
    assert.equal(resA.overpaidBy, 0n);
  } finally {
    await service.close();
  }
});

test('same payment detected twice (and rescan from birthday) is credited only once', async () => {
  let height = 110;
  let detectCalls = 0;
  const noteA = {
    pool: 'ironwood',
    value: 100_000n,
    txid: 'b'.repeat(64),
    height: 110,
    recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
    nullifier: '02'.repeat(32),
    cmx: '12'.repeat(32),
    treePosition: 11,
    memo: 'Payment for ORD-1',
  };

  const service = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    // Simulates detectIncoming returning full historical scan from birthday on every poll
    detect: async () => {
      detectCalls++;
      return { notes: [noteA, noteA], spentNullifiers: new Set() };
    },
    getBlockHeight: async () => height,
  });

  try {
    const order1 = service.createOrder('ORD-1', 100_000n, { expectedMemo: 'Payment for ORD-1' });
    const first = await service.checkOrder(order1.id);
    assert.equal(first.status, 'PAID');
    assert.equal(first.receivedZatoshis, 100_000n);
    assert.equal(first.overpaidBy, 0n);
    assert.equal(first.creditedNoteIds.length, 1);

    // Rescan from birthday on later height: same note returned again changes nothing
    height = 115;
    const second = await service.checkOrder(order1.id);
    assert.equal(second.status, 'PAID');
    assert.equal(second.receivedZatoshis, 100_000n);
    assert.equal(second.overpaidBy, 0n);
    assert.equal(second.creditedNoteIds.length, 1);
    assert.equal(detectCalls, 2);
  } finally {
    await service.close();
  }
});

test('same amount + memo arriving twice (two distinct notes) does not credit already PAID order or another order', async () => {
  let height = 110;
  const note1 = {
    pool: 'ironwood',
    value: 100_000n,
    txid: 'c1'.repeat(32),
    height: 110,
    recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
    nullifier: '03'.repeat(32),
    cmx: '13'.repeat(32),
    treePosition: 12,
    memo: 'Payment for ORD-1',
  };
  const note2 = {
    pool: 'ironwood',
    value: 100_000n,
    txid: 'c2'.repeat(32),
    height: 111,
    recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
    nullifier: '04'.repeat(32),
    cmx: '14'.repeat(32),
    treePosition: 13,
    memo: 'Payment for ORD-1',
  };

  let feed = [note1];
  const service = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: feed, spentNullifiers: new Set() }),
    getBlockHeight: async () => height,
  });

  try {
    const order1 = service.createOrder('ORD-1', 100_000n, { expectedMemo: 'Payment for ORD-1' });
    const order2 = service.createOrder('ORD-2', 100_000n);

    const paid1 = await service.checkOrder(order1.id);
    assert.equal(paid1.status, 'PAID');
    assert.equal(paid1.overpaidBy, 0n);

    // Second identical-amount/memo distinct note to Order 1's address arrives
    height = 111;
    feed = [note1, note2];

    const recheck1 = await service.checkOrder(order1.id);
    assert.equal(recheck1.status, 'PAID');
    assert.equal(recheck1.receivedZatoshis, 100_000n);
    assert.equal(recheck1.overpaidBy, 0n);
    assert.deepEqual(recheck1.creditedNoteIds, ['nf:' + '03'.repeat(32)]);

    const check2 = await service.checkOrder(order2.id);
    assert.equal(check2.status, 'PENDING');
    assert.equal(check2.receivedZatoshis, 0n);
  } finally {
    await service.close();
  }
});

test('memo policy: right memo + wrong amount is UNDERPAID, wrong memo + right amount is ignored', async () => {
  let height = 110;
  let feed = [];
  const service = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: feed, spentNullifiers: new Set() }),
    getBlockHeight: async () => height,
  });

  try {
    const order1 = service.createOrder('ORD-UNDER', 100_000n, { expectedMemo: 'INV-100' });
    const order2 = service.createOrder('ORD-MEMO', 100_000n, { expectedMemo: 'INV-200' });

    feed = [
      // Right address + right memo for ORD-UNDER, but insufficient amount (40,000 < 100,000)
      {
        pool: 'ironwood',
        value: 40_000n,
        txid: 'd1'.repeat(32),
        height: 110,
        recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
        nullifier: '05'.repeat(32),
        memo: 'INV-100',
      },
      // Right address (ORD-MEMO UA) + sufficient amount, wrong memo
      {
        pool: 'ironwood',
        value: 100_000n,
        txid: 'd2'.repeat(32),
        height: 110,
        recipient: order2.paymentAddress,
        nullifier: '06'.repeat(32),
        memo: 'WRONG-MEMO',
      },
    ];

    const r1 = await service.checkOrder(order1.id);
    assert.equal(r1.status, 'UNDERPAID');
    assert.equal(r1.receivedZatoshis, 40_000n);
    assert.equal(r1.overpaidBy, 0n);

    const r2 = await service.checkOrder(order2.id);
    assert.equal(r2.status, 'PENDING');
    assert.equal(r2.receivedZatoshis, 0n);

    // Second distinct partial note (60,000) arrives for ORD-UNDER -> sum = 100,000 -> PAID
    feed.push({
      pool: 'ironwood',
      value: 60_000n,
      txid: 'd3'.repeat(32),
      height: 110,
      recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
      nullifier: '07'.repeat(32),
      memo: 'INV-100',
    });

    const r1Done = await service.checkOrder(order1.id);
    assert.equal(r1Done.status, 'PAID');
    assert.equal(r1Done.receivedZatoshis, 100_000n);
    assert.equal(r1Done.overpaidBy, 0n);
  } finally {
    await service.close();
  }
});

test('overpay records exact overpaidBy and confirmation depth respects REQUIRED_CONFS parameter', async () => {
  assert.equal(REQUIRED_CONFS, 1);
  let height = 110;
  const service = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({
      notes: [
        {
          pool: 'ironwood',
          value: 150_000n,
          txid: 'e1'.repeat(32),
          height: 110,
          recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
          nullifier: '08'.repeat(32),
        },
      ],
      spentNullifiers: new Set(),
    }),
    getBlockHeight: async () => height,
  });

  try {
    const order = service.createOrder('ORD-OVER', 100_000n);

    // Requiring 3 confs while note has 1 conf (110 - 110 + 1 = 1) -> DETECTED
    const pendingConf = await service.checkOrder(order.id, 3);
    assert.equal(pendingConf.status, 'DETECTED');
    assert.equal(pendingConf.confirmations, 1);

    // Advance height to 112 (3 confs) -> PAID with overpaidBy = 50_000n
    height = 112;
    const paid = await service.checkOrder(order.id, 3);
    assert.equal(paid.status, 'PAID');
    assert.equal(paid.confirmations, 3);
    assert.equal(paid.receivedZatoshis, 150_000n);
    assert.equal(paid.overpaidBy, 50_000n);
  } finally {
    await service.close();
  }
});

test('reorg safety: PAID order whose note disappears from detect transitions to NEEDS_REVIEW', async () => {
  let height = 110;
  let feed = [
    {
      pool: 'ironwood',
      value: 100_000n,
      txid: 'f1'.repeat(32),
      height: 110,
      recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
      nullifier: '09'.repeat(32),
    },
  ];

  const service = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: feed, spentNullifiers: new Set() }),
    getBlockHeight: async () => height,
  });

  try {
    const order = service.createOrder('ORD-REORG', 100_000n);
    const paid = await service.checkOrder(order.id);
    assert.equal(paid.status, 'PAID');

    // Simulate reorg: orphaned block removed and note is no longer returned by detect
    height = 109;
    feed = [];
    const afterReorg = await service.checkOrder(order.id);
    assert.equal(afterReorg.status, 'NEEDS_REVIEW');
    assert.match(afterReorg.reviewReason, /reorg|disappeared/i);

    // Remains NEEDS_REVIEW on subsequent polls
    const recheck = await service.checkOrder(order.id);
    assert.equal(recheck.status, 'NEEDS_REVIEW');
  } finally {
    await service.close();
  }
});

test('UNSAFE IN-MEMORY RESTART DEMO: a restarted CheckoutService loses its in-memory ledger unless persisted externally', async () => {
  const historicalNote = {
    pool: 'ironwood',
    value: 100_000n,
    txid: 'f2'.repeat(32),
    height: 110,
    recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
    nullifier: '0a'.repeat(32),
  };

  const firstRun = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: [historicalNote], spentNullifiers: new Set() }),
    getBlockHeight: async () => 115,
  });
  const orderBeforeRestart = firstRun.createOrder('ORD-OLD', 100_000n);
  await firstRun.checkOrder(orderBeforeRestart.id);
  assert.equal(firstRun.creditedNotes.size, 1);
  await firstRun.close();

  // Simulate process restart with fresh CheckoutService instance (in-memory ledger lost)
  const afterRestart = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    detect: async () => ({ notes: [historicalNote], spentNullifiers: new Set() }),
    getBlockHeight: async () => 115,
  });
  try {
    assert.equal(afterRestart.creditedNotes.size, 0);
    // Re-allocating diversifier 1 (same address) without persisted creditedNotes re-credits the old note
    const newOrderReusingIndex1 = afterRestart.createOrder('ORD-NEW', 100_000n);
    assert.equal(newOrderReusingIndex1.paymentAddress, orderBeforeRestart.paymentAddress);
    const creditedAgain = await afterRestart.checkOrder(newOrderReusingIndex1.id);
    assert.equal(creditedAgain.status, 'PAID');
  } finally {
    await afterRestart.close();
  }
});

test('_fetchNoteMemo reverses display txid hex to wire bytes before calling client.getTransaction', async () => {
  const displayTxid = '00112233445566778899aabbccddeeff'.repeat(2);
  let capturedWireHashHex;
  const service = new CheckoutService(MERCHANT_UFVK, NETWORK, '127.0.0.1:39067', {
    client: {
      getInfo: async () => ({ blockHeight: '110' }),
      getTransaction: async (hashBuf) => {
        assert.ok(Buffer.isBuffer(hashBuf));
        capturedWireHashHex = hashBuf.toString('hex');
        return { data: Buffer.alloc(0), height: 110 };
      },
      close: async () => {},
    },
    detect: async () => ({
      notes: [
        {
          pool: 'ironwood',
          value: 100_000n,
          txid: displayTxid,
          height: 110,
          recipient: LIVE_REGTEST_DIV1_NOTE_RECIPIENT,
          nullifier: '0b'.repeat(32),
        },
      ],
      spentNullifiers: new Set(),
    }),
    getBlockHeight: async () => 110,
  });

  try {
    const order = service.createOrder('ORD-WIRE-HEX', 100_000n, { expectedMemo: 'hello' });
    const res = await service.checkOrder(order.id);
    assert.equal(capturedWireHashHex, Buffer.from(displayTxid, 'hex').reverse().toString('hex'));
    assert.equal(res.status, 'PENDING');
  } finally {
    await service.close();
  }
});
