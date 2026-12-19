// Shared image pins for generated docker-compose.yml files.
// zebra, lightwalletd and zallet are extracted from packages/dev/docker/stacks/*/docker-compose.yml.
export const STACK_IMAGES = {
  "zebra": "zfnd/zebra:8.0.0@sha256:f067b780eb416e7cfd0b0e36f9c84a690e396e6c6a9959431a2f479ef4564571",
  "lightwalletd": "electriccoinco/lightwalletd:v0.7.0@sha256:7b85f1503cccbe3f20715f13252b540fe7e411f359c590f84ee93e7047edbbfe",
  "zallet": "zodlinc/zallet:v0.1.0-beta.5@sha256:ce428eca88150be8f658c03c94614a4f6ce73fe60607ba438bbcdaecba11bb5f",
  "zainoStack": "zingodevops/zainod:latest",
  "zainoTestnet": "zingodevops/zainod:0.10.0-no-tls"
} as const;

function extractTag(imageRef: string): string {
  const withoutDigest = imageRef.split('@')[0];
  const colonIdx = withoutDigest.lastIndexOf(':');
  return colonIdx >= 0 ? withoutDigest.slice(colonIdx + 1) : 'latest';
}

export const STACK_VERSIONS = {
  zebra: extractTag(STACK_IMAGES.zebra),
  lightwalletd: extractTag(STACK_IMAGES.lightwalletd),
  zallet: extractTag(STACK_IMAGES.zallet),
} as const;

export const NETWORK_CHOICES = [
  {
    title: '🟢 regtest (Default - NU8 standalone chain, instant mining & faucet)',
    value: 'regtest',
  },
  {
    title: '🔵 testnet (Public staging with testnet ZEC/TAZ)',
    value: 'testnet',
  },
  {
    title: '🟠 mainnet (⚠️ Experimental - production with real ZEC)',
    value: 'mainnet',
  },
] as const;

export const REGTEST_STACK_CHOICES = [
  {
    title: `⚡ Lightwalletd (Default — Zebra ${STACK_VERSIONS.zebra} + lightwalletd ${STACK_VERSIONS.lightwalletd}, NU8 0x42e13092 @ 5)`,
    value: 'lightwalletd',
  },
  {
    title: `🧪 Zaino (Experimental RPC — Zebra ${STACK_VERSIONS.zebra} + Zaino, NU7-only 0x77190ad9; gRPC :38137, regtest-only)`,
    value: 'zaino',
  },
  {
    title: `🏛️  Full (Zebra ${STACK_VERSIONS.zebra} + Zallet ${STACK_VERSIONS.zallet} + lightwalletd ${STACK_VERSIONS.lightwalletd}, NU8 0x42e13092 @ 5)`,
    value: 'full',
  },
] as const;
