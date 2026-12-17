import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { STACK_IMAGES } from '../../cli/dist/index.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const cliBinPath = path.resolve(__dirname, '../../cli/dist/index.js');
const stacksDir = path.resolve(__dirname, '../docker/stacks');

function extractDevImage(stack, service, imageName) {
  const compose = fs.readFileSync(path.join(stacksDir, stack, 'docker-compose.yml'), 'utf8');
  const lines = compose.split('\n');
  let inService = false;
  let image = null;
  let digest = null;
  for (const line of lines) {
    if (/^  [a-zA-Z0-9_-]+:\s*$/.test(line)) {
      inService = line.trim() === `${service}:`;
      continue;
    }
    if (!inService) continue;
    const img = line.match(/image:\s*\$\{[A-Z_]+:-([^}]+)\}/);
    if (img) image = img[1];
    const d = line.match(/#\s*([^\s(]+)\s*\(digest (sha256:[0-9a-f]+)\)/);
    if (d && d[1].startsWith(imageName)) digest = d[2];
  }
  assert.ok(image, `Could not read ${service} image from ${stack} dev stack`);
  if (!image.includes('@') && digest) image = `${image}@${digest}`;
  return image;
}

function composeImages(compose) {
  return [...compose.matchAll(/^\s*image:\s*(\S+)\s*$/gm)].map((m) => m[1]);
}

describe('Scaffolded docker-compose image pins match dev stacks', () => {
  it('uses the same zebra and lightwalletd tag+digest as packages/dev/docker/stacks', () => {
    const expectedZebra = extractDevImage('lightwalletd', 'zebra', 'zfnd/zebra:8.0.0');
    const expectedZebraFull = extractDevImage('full', 'zebra', 'zfnd/zebra:7.3.0');
    const expectedLightwalletd = extractDevImage('lightwalletd', 'lightwalletd', 'electriccoinco/lightwalletd');
    assert.strictEqual(STACK_IMAGES.zebra, expectedZebra, 'shared zebra constant matches dev stack');
    assert.strictEqual(STACK_IMAGES.zebraFull, expectedZebraFull, 'shared full-stack zebra constant matches dev stack');
    assert.strictEqual(STACK_IMAGES.lightwalletd, expectedLightwalletd, 'shared lightwalletd constant matches dev stack');
    assert.match(STACK_IMAGES.zebra, /@sha256:[0-9a-f]{64}$/, 'zebra pin includes a digest');
    assert.match(STACK_IMAGES.zebraFull, /@sha256:[0-9a-f]{64}$/, 'zebraFull pin includes a digest');
    assert.match(STACK_IMAGES.lightwalletd, /@sha256:[0-9a-f]{64}$/, 'lightwalletd pin includes a digest');

    const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'stack-image-test-'));
    try {
      for (const stack of ['lightwalletd', 'zaino', 'full']) {
        const name = `app-${stack}`;
        const run = spawnSync(
          process.execPath,
          [cliBinPath, name, '--network', 'regtest', '--regtest-stack', stack, '--key-source', 'generate', '--docker-compose'],
          { cwd: tempDir, encoding: 'utf8' }
        );
        assert.strictEqual(run.status, 0, `scaffold ${stack} failed: ${run.stderr}`);
        const compose = fs.readFileSync(path.join(tempDir, name, 'docker-compose.yml'), 'utf8');
        const images = composeImages(compose);
        const wantZebra = stack === 'full' ? expectedZebraFull : expectedZebra;
        assert.ok(images.includes(wantZebra), `${stack} compose uses dev zebra pin ${wantZebra}, got ${images.join(', ')}`);
        if (stack !== 'zaino') {
          assert.ok(
            images.includes(expectedLightwalletd),
            `${stack} compose uses dev lightwalletd pin ${expectedLightwalletd}, got ${images.join(', ')}`
          );
        }
        if (stack === 'full') {
          const expectedZallet = extractDevImage('full', 'zallet', 'zodlinc/zallet');
          assert.ok(images.includes(expectedZallet), `full compose uses dev zallet pin ${expectedZallet}`);
        }
      }
    } finally {
      fs.rmSync(tempDir, { recursive: true, force: true });
    }
  });
});
