import fs from 'node:fs';
import path from 'node:path';

// The running app answers in milliseconds, so every refresh asks it. This only keeps refreshes at the same moment from asking twice.
export const desktopPause = 5_000;

/** The apps that say they are running, newest first. One that crashed leaves its file behind, and its number may be another program's by now. */
function activeHubs(directory) {
  if (!fs.existsSync(directory)) return [];
  const hubs = [];
  for (const entry of fs.readdirSync(directory, {withFileTypes:true})) {
    if (!entry.isFile() || !/^hub_.*\.json$/.test(entry.name)) continue;
    try {
      const file = path.join(directory, entry.name);
      const stat = fs.statSync(file);
      if (stat.size > 16384 || stat.uid !== process.getuid() || (stat.mode & 0o077)) continue;
      const {subclientType, pid, httpPort, csrfToken} = JSON.parse(fs.readFileSync(file,'utf8'));
      if (subclientType !== 'hub' || !Number.isInteger(pid) || pid <= 0 ||
          !Number.isInteger(httpPort) || httpPort < 1 || httpPort > 65535 ||
          typeof csrfToken !== 'string' || !csrfToken) continue;
      process.kill(pid, 0);
      hubs.push({port:httpPort, csrfToken, at:stat.mtimeMs});
    } catch {}
  }
  return hubs.sort((a, b) => b.at - a.at).slice(0, 3);
}

export async function desktopQuota(directory, markAttempt) {
  const hubs = activeHubs(directory);
  if (!hubs.length || !markAttempt()) return;
  const http = await import('node:http');
  for (const hub of hubs) {
    const answer = await ask(http, hub).catch(() => {});
    if (answer) return answer;
  }
}

function ask(http, hub) {
  return new Promise((resolve, reject) => {
    const request = http.request({
      hostname:'127.0.0.1', port:hub.port, method:'POST', agent:false,
      path:'/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary',
      signal:AbortSignal.timeout(3000),
      headers:{'Content-Type':'application/json', 'Connect-Protocol-Version':'1', 'x-codeium-csrf-token':hub.csrfToken},
    }, response => {
      if (response.statusCode !== 200) {
        response.destroy();
        resolve();
        return;
      }
      const chunks = [];
      let size = 0;
      response.on('error', reject);
      response.on('data', part => {
        size += part.length;
        if (size > 1024 * 1024) response.destroy(Error('Quota response too large'));
        else chunks.push(part);
      });
      response.on('end', () => {
        try { resolve(JSON.parse(Buffer.concat(chunks).toString())); } catch { resolve(); }
      });
    });
    request.on('error', reject);
    request.end('{}');
  });
}
