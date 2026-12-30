import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const root = new URL('../', import.meta.url);

test('both apps carry the current festival drawings', () => {
  execFileSync(process.execPath, [new URL('docs/art/build.js', root).pathname.replace(/^\/([A-Z]:)/, '$1'), '--check']);
});

test('every drawing is one the apps can read', () => {
  const lines = readFileSync(new URL('windows/src/drawings.txt', root), 'utf8').trim().split(/\r?\n/);
  assert.equal(lines.filter(line => line.startsWith('@')).length, 14);
  for (const line of lines.filter(line => !/^[@-]/.test(line))) assert.match(line, /^[0-9a-f]{6} [\d.]+ [MO]( [MLCZO]| -?[\d.]+)*$/);
});
