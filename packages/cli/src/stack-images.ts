// Shared image pins for generated docker-compose.yml files.
// zebra, lightwalletd and zallet are extracted from packages/dev/docker/stacks/*/docker-compose.yml.
export const STACK_IMAGES = {
  "zebra": "zfnd/zebra:8.0.0@sha256:f067b780eb416e7cfd0b0e36f9c84a690e396e6c6a9959431a2f479ef4564571",
  "lightwalletd": "electriccoinco/lightwalletd:v0.7.0@sha256:7b85f1503cccbe3f20715f13252b540fe7e411f359c590f84ee93e7047edbbfe",
  "zallet": "zodlinc/zallet@sha256:ce428eca88150be8f658c03c94614a4f6ce73fe60607ba438bbcdaecba11bb5f",
  "zainoStack": "zingodevops/zainod:latest",
  "zainoTestnet": "zingodevops/zainod:0.10.0-no-tls"
} as const;
