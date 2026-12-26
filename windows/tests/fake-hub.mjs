// Stands in for the hub of the Antigravity app: answers with the share written in a file, and only to whoever knows its token.
import { createServer } from 'node:http';
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [home, share] = process.argv.slice(2);
const token = 'only-a-test';
const server = createServer((request, response) => {
  const isAsked = request.method === 'POST' && request.url.endsWith('/RetrieveUserQuotaSummary') && request.headers['x-codeium-csrf-token'] === token;
  if (isAsked) appendFileSync(join(home, 'asked.txt'), '.');
  const resetTime = new Date(Date.now() + 5 * 86_400_000).toISOString();
  const buckets = [{ window: 'weekly', remainingFraction: Number(readFileSync(share, 'utf8')), resetTime }];
  response.writeHead(isAsked ? 200 : 403, { 'content-type': 'application/json' });
  response.end(JSON.stringify({ response: { groups: [{ displayName: 'Gemini Models', buckets }] } }));
});
server.listen(0, '127.0.0.1', () => {
  const folder = join(home, '.gemini', 'antigravity', 'daemon');
  const hub = { pid: process.pid, subclientType: 'hub', httpPort: server.address().port, csrfToken: token };
  mkdirSync(folder, { recursive: true });
  // One that is gone left its file behind, with a number that belongs to another program now.
  writeFileSync(join(folder, 'hub_old.json'), JSON.stringify({ ...hub, pid: process.ppid, httpPort: 9 }));
  writeFileSync(join(folder, 'hub_now.json'), JSON.stringify(hub));
});
