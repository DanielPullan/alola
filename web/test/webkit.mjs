// WebKit, the engine of Safari, for browser.mjs. It isn't Safari itself.
//
// Playwright brings a WebKit that can be steered. It is no part of this
// repository: web/README.md says how to get it.

import { execFile, execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { listZip } from '../src/zip-read.js';
import { loadPlaywright, wait } from './helpers.mjs';

/// Playwright can't drop files, so a small program of our own does, with the
/// same WebKit. It needs a Mac with Apple's command line tools. Gives its path,
/// or null.
function buildDropper(folder) {
  const program = join(folder, 'drop-webkit');
  const source = join(dirname(fileURLToPath(import.meta.url)), 'drop-webkit.m');
  try {
    if (process.platform !== 'darwin') throw new Error('this is no Mac');
    execFileSync('clang', ['-fobjc-arc', '-framework', 'Cocoa', '-framework', 'WebKit', source, '-o', program], { stdio: 'pipe' });
    return program;
  } catch (error) {
    console.log(`     nothing is dropped on the page in this run: ${error.message}`);
    return null;
  }
}

/// The same as `startChrome` in chrome.mjs, but for `drop`: only `dropOn` can
/// do that, in a WebKit of its own. There is no `work` either.
export async function startWebKit({ webkit: folder, shots }, log) {
  const { webkit } = await loadPlaywright(folder);
  const temporary = mkdtempSync(join(tmpdir(), 'alola-webkit-'));
  const dropper = buildDropper(temporary);
  const browser = await webkit.launch();
  console.log(`     WebKit ${browser.version()}`);
  let count = 0;

  async function open(url, { width = 1440, height = 900, dark = false, mobile = false, still = true } = {}) {
    const context = await browser.newContext({
      viewport: { width, height },
      isMobile: mobile,
      colorScheme: dark ? 'dark' : 'light',
      reducedMotion: still ? 'reduce' : 'no-preference',
    });
    const page = await context.newPage();
    const id = ++count;
    context.on('request', (request) => log.push({ kind: 'request', url: request.url(), text: `${request.resourceType()} ${request.url()}` }));
    page.on('pageerror', (error) => log.push({ kind: 'fault', tab: id, text: String(error.stack ?? error) }));
    page.on('console', (message) => log.push({ kind: 'complaint', tab: id, text: message.text() }));
    const run = (expression) => page.evaluate(expression);
    const until = async (expression, what, ms = 60000) => {
      for (const end = Date.now() + ms; Date.now() < end; await wait(50)) if (await run(expression)) return;
      throw new Error(`Not in time: ${what}`);
    };
    await page.goto(url);
    await until(`document.readyState === 'complete' && !!document.querySelector('#sea path')`, `the page at ${url}`);
    return {
      id,
      run,
      until,
      choose: (input, files) => page.locator(`#${input}`).setInputFiles(files),
      async save(folder, name) {
        mkdirSync(folder, { recursive: true });
        const [download] = await Promise.all([page.waitForEvent('download'), run(`document.getElementById('download').click()`)]);
        await download.saveAs(join(folder, download.suggestedFilename()));
        return existsSync(join(folder, name)) ? [...listZip(new Uint8Array(readFileSync(join(folder, name)))).files.keys()] : [];
      },
      shot: (name, whole = false, clip = undefined) => page.screenshot({ path: join(shots, `${name}.png`), fullPage: whole, clip }),
      settle: () => until(`!result.hidden || !failure.hidden`, 'a result'),
      enter: () => page.keyboard.press('Enter'),
      size: (width, height) => page.setViewportSize({ width, height }),
      goOffline: () => context.setOffline(true),
      close: () => context.close(),
    };
  }

  // The folder that Playwright.app or the script beside it is in.
  const engine = dirname(webkit.executablePath());

  /// Drops `files` on the page at `url`, and gives what `script` returns: the
  /// body of an async function, run once there is a result.
  const dropOn = (url, files, script) =>
    new Promise((done, stop) => {
      const whole = `while (result.hidden && failure.hidden) await new Promise((done) => setTimeout(done, 50)); return JSON.stringify(await (async () => { ${script} })());`;
      const env = { ...process.env, DYLD_FRAMEWORK_PATH: engine, DYLD_LIBRARY_PATH: engine };
      execFile(dropper, [url, whole, ...files.map((file) => resolve(file))], { env, timeout: 90000 }, (error, out, said) => {
        // Other words on the error stream are the system's, and no failure.
        if (error) stop(new Error(`drop-webkit: ${error.code === 3 ? 'the page takes no files' : `${error.message}\n${said}${out}`}`));
        else done(JSON.parse(out));
      });
    });

  const stop = async () => {
    await browser.close();
    rmSync(temporary, { recursive: true });
  };
  return { open, stop, isWebKit: true, dropOn: dropper && dropOn };
}
