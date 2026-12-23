// Runs Alola itself, as WebAssembly, on files in memory.

import WASI from '../vendor/browser_wasi_shim/wasi.js';
import { ConsoleStdout, OpenFile, File } from '../vendor/browser_wasi_shim/fs_mem.js';
import { Failure } from './failure.js';
import { filesIn, makeFileSystem } from './file-system.js';

const KEPT_LINES = 200;
/// How many pictures can end the program before there is no site.
const CRASHES = 5;
const REPORT_IT = 'Please report it with the details below, so that it can be mended.';

const MISSING_THEME = /setting "theme": there is no folder [^\n]*?themes\/([^\n:]+)/;
const OR_AT_HOME = 'or run Alola on your computer, where it has no limit.';
/// Why there is no site: what the engine says, then what happened and what to
/// do in plain words. The last is for all the rest.
const ENDS = [
  [MISSING_THEME, 'The theme “{theme}” isn’t in the folder “themes”.', 'Put the theme there, or write the name of another in the settings. Then drop the site again.'],
  [/the export is too large/, 'The finished site would be too big for a browser tab.', `It would have more than 1 GB. Leave out large files such as videos, ${OR_AT_HOME}`],
  [/the pages take too long to make/, 'The pages take too long to make.', `It stopped after 10 minutes, at the page below. Look whether something in that page or its template is very long, ${OR_AT_HOME}`],
  [/Alola makes pages with a made-up address/, 'One of the files is in the way of how Alola makes pages.', 'It is named below. Most likely a large picture is written into its text. Save the picture as a file in “assets”, link to it, and drop the site again.'],
  [/none of the theme's files can be read/, 'The files of the theme can’t be read.', 'Look whether you may open them, then drop the site again.'],
  [/none of the site's files can be read|can't be read any more/, 'Files of the site can’t be read.', 'Look whether you may open them, then drop the site again.'],
  [/(?:)/, 'Alola couldn’t make the site.', 'Put right what it says below, then drop the site again.'],
];

/// Makes the static site. Gives the engine's report and the files, as
/// path → bytes, or throws a Failure. Anything unexpected is a Failure too:
/// half a site must never look like a whole one.
export async function build(module, site) {
  // If a picture ends the program, this file of the engine's names it, and the
  // next run leaves it as it is.
  let trying;
  for (let crashes = 0; ; crashes++) {
    const { root, top } = makeFileSystem(site.files, site.folders);
    if (trying) root.contents.set('trying', trying);
    const before = trying?.data.length ?? 0;
    try {
      return await run(module, root, top, site.address);
    } catch (error) {
      trying = root.contents.get('trying');
      if (!error.isCrash || !(trying?.data.length > before) || crashes === CRASHES) throw error;
    }
  }
}

async function run(module, root, top, address) {
  const lines = [];
  const say = ConsoleStdout.lineBuffered((line) => {
    if (lines.length < KEPT_LINES) lines.push(line.replaceAll('/site/', ''));
  });
  const args = ['alola', 'build', '--root', '/site', '--out', '/out', '--report', '/report.json'];
  // The browser writes it in ASCII, which the shim needs: it counts
  // characters where it should count bytes.
  if (address) args.push('--address', new URL(address).href);
  const wasi = new WASI(args, [], [new OpenFile(new File([])), say, say, top], { debug: false });

  let code;
  try {
    const instance = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi.wasiImport });
    code = wasi.start(instance);
  } catch (error) {
    const failure = new Failure('Alola stopped in the middle of the work, so there is no site.', REPORT_IT, [...lines, String(error)].join('\n'));
    failure.isCrash = true;
    throw failure;
  }

  const report = readReport(root);
  const details = lines.join('\n');
  const reason = report?.error || (code === 0 ? '' : details);
  if (code !== 0 || reason) {
    const [, what, next] = ENDS.find(([pattern]) => pattern.test(reason)) ?? ENDS.at(-1);
    const [, name = ''] = MISSING_THEME.exec(reason) ?? [];
    throw new Failure(what.replace('{theme}', name), next, reason || `It ended with the code ${code} and gave no reason.`);
  }
  if (!report) throw new Failure('Alola ended without its report, so the site can’t be trusted.', REPORT_IT, details);

  const made = filesIn(root.contents.get('out'));
  if (report.pages.length === 0) {
    throw new Failure(
      'No pages could be made.',
      'The reasons are below. Put them right, then drop the site again.',
      report.skipped.map((item) => [item.file, item.text].filter(Boolean).join(': ')).join('\n') || details,
    );
  }
  const missing = report.pages.filter((page) => !made.has(page.file));
  if (missing.length > 0) {
    throw new Failure('Some pages are in Alola’s report but weren’t made.', REPORT_IT, missing.map((page) => page.file).join('\n'));
  }
  return { report, files: made };
}

/// The report with every part in its place, or null if there is none.
export function readReport(root) {
  const file = root.contents.get('report.json');
  if (!file?.data) return null;
  let report;
  try {
    report = JSON.parse(new TextDecoder().decode(file.data));
  } catch {
    return null;
  }
  if (!report || !Array.isArray(report.pages)) return null;
  const text = (value) => (typeof value === 'string' ? value : '');
  const place = (item) => ({
    file: text(item?.file).replace(/^\/?site\//, ''),
    line: Number.isInteger(item?.line) ? item.line : null,
    text: text(item?.text),
  });
  const list = (value) => (Array.isArray(value) ? value : []);
  return {
    version: text(report.alola),
    title: text(report.title),
    theme: text(report.theme),
    pages: report.pages.map((page) => ({ url: text(page?.url), file: text(page?.file) })),
    assets: Number.isInteger(report.assets) ? report.assets : 0,
    made: list(report.made).map(text),
    skipped: list(report.skipped).map((item) => ({ ...place(item), what: text(item?.what), why: text(item?.why) })),
    notes: list(report.notes).map((item) => ({ ...place(item), kind: text(item?.kind) })),
    error: text(report.error),
  };
}
