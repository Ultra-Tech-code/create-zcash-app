import { NextResponse } from 'next/server';
import { dev } from '@zcash-app/sdk';
import { verifySameOrigin } from '../../security';
import { defaultEndpointForStack, fundOnStack } from './funding';

export async function POST(request: Request) {
  const originError = verifySameOrigin(request);
  if (originError) return originError;

  try {
    const body = await request.json();
    const { address, amount = '1.0', endpoint, preset, automine } = body;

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
    const shouldAutomine = automine !== false && dev.isRegtestAutomineEnabled();
    let confirmed = false;
    let minedHeight: number | null = null;
    let reason: string | undefined = undefined;

    if (shouldAutomine) {
      const effectiveEndpoint = endpoint || defaultEndpointForStack(result.stack);
      const mined = await dev.automineRegtest({
        endpoint: effectiveEndpoint,
        stack: result.stack,
      });
      confirmed = mined.confirmed;
      minedHeight = mined.minedHeight;
      reason = mined.reason;
    }

    return NextResponse.json({
      success: true,
      txid: result.txid,
      fee: result.fee !== null ? result.fee.toString() : null,
      amount,
      stack: result.stack,
      via: result.via,
      confirmed,
      minedHeight,
      ...(reason ? { reason } : {}),
    });
  } catch (err: any) {
    return NextResponse.json(
      { success: false, error: err.message || 'Funding failed' },
      { status: 500 }
    );
  }
}
