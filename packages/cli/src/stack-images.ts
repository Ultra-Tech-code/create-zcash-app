// Shared image pins for generated docker-compose.yml files.
// zebra, lightwalletd and zallet are extracted from packages/dev/docker/stacks/*/docker-compose.yml.
export const STACK_IMAGES = {
  "zebra": "zfnd/zebra:8.0.0@sha256:f067b780eb416e7cfd0b0e36f9c84a690e396e6c6a9959431a2f479ef4564571",
  "zebraFull": "zfnd/zebra:7.3.0@sha256:c1c46dc115a080ac9c760da3d279038e5f108b58929c5c97c70c4a3a3ffc4d9e",
  "lightwalletd": "electriccoinco/lightwalletd:v0.7.0@sha256:7b85f1503cccbe3f20715f13252b540fe7e411f359c590f84ee93e7047edbbfe",
  "zallet": "zodlinc/zallet@sha256:682ba6f9a9931ac25f6a2eb2218f39e0bf5295c3cbe4d8dfa3fc275c34559506",
  "zainoStack": "zingodevops/zainod:latest",
  "zainoTestnet": "zingodevops/zainod:0.10.0-no-tls"
} as const;
