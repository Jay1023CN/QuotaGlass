// Stands in for `codex app-server`, and lingers afterwards, as a stuck tool would.
import readline from 'node:readline';
const say = message => console.log(JSON.stringify(message));
const hour = 3600, now = Date.now() / 1000;
readline.createInterface({ input: process.stdin }).on('line', line => {
  const { id, method } = JSON.parse(line);
  if (method === 'initialize') say({ id, result: {} });
  if (method === 'account/rateLimits/read') say({ id, result: {
    rateLimits: { primary: { usedPercent: 40, windowDurationMins: 10080, resetsAt: now + 60 * hour } },
    rateLimitResetCredits: { availableCount: 1, credits: [{ status: 'available', resetType: 'codexRateLimits', expiresAt: now + 40 * hour }] },
  } });
});
setTimeout(() => {}, 600000);
