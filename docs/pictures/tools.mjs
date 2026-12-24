// What the scripts for the pictures have in common.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const FOUND = [process.env.CHROME, '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(file => file && fs.existsSync(file));

/* A headless Chrome with more settings than that of the tests. The preview is a process of its own, which only follows what
   Chrome is started with, so the scale has to be given here. */
export async function browserIn(home, ...settings) {
  if (!FOUND) throw new Error('No Chrome found. Set CHROME.');
  process.env.CHROME = path.join(home, 'chrome');
  const all = [...settings, '--hide-scrollbars'].map(x => `'${x}'`).join(' ');
  fs.writeFileSync(process.env.CHROME, `#!/bin/sh\nexec "${FOUND}" "$@" ${all}\n`, { mode: 0o755 });
  /* That file looks for Chrome when it is loaded, so each one is loaded anew */
  return (await import(`../../admin/ui-test/chrome.mjs?${encodeURIComponent(home)}`)).chrome();
}

/* Starts a program and waits until it says what is expected */
export async function run(program, args, env, expected) {
  const proc = spawn(path.resolve(program), args, { env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
  const it = { said: '', stop: () => new Promise(ok => { if (proc.exitCode !== null) ok(); proc.once('exit', ok); proc.kill(); }) };
  it.until = async what => {
    for (let i = 0; !what.test(it.said); i++) {
      if (i > 200 || proc.exitCode !== null) throw new Error(`${path.basename(program)} doesn’t say ${what}:\n${it.said}`);
      await new Promise(ok => setTimeout(ok, 50));
    }
    return it.said.match(what);
  };
  for (const from of [proc.stdout, proc.stderr]) from.on('data', part => { it.said += part; });
  await it.until(expected);
  return it;
}

export const kB = file => `${path.basename(file)}: ${Math.round(fs.statSync(file).size / 1024)} kB`;
