// Runs the program for the browser, as the page does, but on real folders:
//
//     node web/test/run-engine.mjs FILE.wasm SITE OUT REPORT-FOLDER [more arguments]
//
// SITE is only as safe as Node's WASI, so don't give it a site you don't trust.
import { readFile } from 'node:fs/promises'
import { resolve } from 'node:path'
import { WASI } from 'node:wasi'

const [program, site, out, reports, ...more] = process.argv.slice(2)
const wasi = new WASI({
  version: 'preview1',
  args: ['alola', 'build', '--root', '/site', '--out', '/out', '--report', '/report/report.json', ...more],
  preopens: { '/site': resolve(site), '/out': resolve(out), '/report': resolve(reports) },
  returnOnExit: true,
})
const imports = wasi.getImportObject()
if (process.env.CHANGING_TIMES) {
  // A file system in memory may have no times, or new ones for each question.
  let now = 1n
  for (const [name, at] of [['path_filestat_get', 4], ['fd_filestat_get', 1]]) {
    const ask = imports.wasi_snapshot_preview1[name]
    imports.wasi_snapshot_preview1[name] = (...given) => {
      const failed = ask(...given)
      const view = new DataView(instance.exports.memory.buffer)
      if (!failed) for (const time of [40, 48, 56]) view.setBigUint64(given[at] + time, now++ * 1000000000n, true)
      return failed
    }
  }
}
const module = await WebAssembly.compile(await readFile(program))
const instance = await WebAssembly.instantiate(module, imports)
const start = performance.now()
process.exitCode = wasi.start(instance)
if (process.env.TIMES) console.log(`${Math.round(performance.now() - start)} ms`)
