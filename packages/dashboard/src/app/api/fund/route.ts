import { NextResponse } from 'next/server';
import { quoteFee } from '@zcash-app/sdk';
import { verifySameOrigin } from '../../security';
import { fundOnStack } from './funding';

export async function POST(request: Request) {
  const originError = verifySameOrigin(request);
  if (originError) return originError;

  try {
    const body = await request.json();
    const { address, amount = '1.0', endpoint, preset } = body;

    if (!address) {
      return NextResponse.json({ success: false, error: 'Address is required' }, { status: 400 });
    }

    const amountStr = String(amount).trim();
    if (!/^\d+(\.\d+)?$/.test(amountStr)) {
      return NextResponse.json(
        { success: false, error: `Invalid amount "${amount}". Use a positive decimal ZEC value.` },
        { status: 400 }
      );
    }
    const [wholeStr, fracStr = ''] = amountStr.split('.');
    const paddedFrac = fracStr.padEnd(8, '0').slice(0, 8);
    const zatoshis = BigInt(wholeStr) * BigInt(100000000) + BigInt(paddedFrac);

    const result = await fundOnStack({ address, zatoshis, endpoint, preset });

    return NextResponse.json({
      success: true,
      txid: result.txid,
      fee: result.fee !== null ? result.fee.toString() : quoteFee(2, 'regtest').toString(),
      amount,
      stack: result.stack,
      via: result.via,
    });
  } catch (err: any) {
    return NextResponse.json(
      { success: false, error: err.message || 'Funding failed' },
      { status: 500 }
    );
  }
}
