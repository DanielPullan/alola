// Keys, sizes, stillness, then a minute of processor time and memory.
import { execFileSync } from 'node:child_process';
import { open } from '../shoot.mjs';
const page = process.argv[2];
const b = await open(1920, 1080, 2);
await b.go(page);
const spots = () => b.run(`[...document.querySelectorAll('#boats > i')].map(i => i.style.transform).join('|')`);
const moves = async () => { const a = await spots(); await b.wait(0.6); return a !== (await spots()); };
console.log('boats', await b.run(`document.querySelectorAll('#boats > i').length`), 'moving', await moves());
await b.key(' ', 'Space'); console.log('after Space, moving', await moves());
await b.key(' ', 'Space'); console.log('after Space again, moving', await moves());
await b.key('i'); console.log('key I shows words', await b.run(`!document.getElementById('about').hidden`)); await b.key('i');
console.log('pointer hides', await b.run(`new Promise(d => setTimeout(() => d(getComputedStyle(document.body).cursor), 2100))`));
await b.send('Runtime.evaluate', { expression: `document.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', bubbles: true }))`, userGesture: true }); await b.wait(0.5);
console.log('F fills the screen', await b.run(`!!document.fullscreenElement`)); await b.run(`document.exitFullscreen()`);
await b.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] }); console.log('reduced motion, moving', await moves());
await b.send('Emulation.setEmulatedMedia', { features: [] });
for (const [w, h] of [[2560, 1440], [3440, 1440], [1024, 768], [820, 1180], [320, 568], [3840, 1080]]) {
  await b.send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: false }); await b.wait(0.8);
  console.log(w, h, 'boats', await b.run(`document.querySelectorAll('#boats > i').length`)); await b.picture(`shots/size-${w}x${h}.png`);
}
await b.send('Emulation.setDeviceMetricsOverride', { width: 1920, height: 1080, deviceScaleFactor: 2, mobile: false }); await b.wait(3);
const seconds = async () => (await b.root('SystemInfo.getProcessInfo')).processInfo?.reduce((s, p) => ({ ...s, [p.type]: (s[p.type] ?? 0) + p.cpuTime }), {});
const heap = async () => { await b.send('HeapProfiler.collectGarbage'); return b.run('performance.memory.usedJSHeapSize'); };
const rss = () => execFileSync('ps', ['-axo', 'ppid=,pid=,rss=']).toString().trim().split('\n').map((l) => l.trim().split(/\s+/).map(Number)).filter(([pp, p]) => pp === b.pid || p === b.pid).reduce((s, l) => s + l[2], 0) / 1024;
const from = [await seconds(), await heap(), rss()];
await b.wait(60);
const to = [await seconds(), await heap(), rss()];
for (const type of Object.keys(to[0] ?? {})) console.log(type, (to[0][type] - from[0][type]).toFixed(2), 's of processor in 60 s');
console.log('script memory', from[1], '->', to[1], '; all processes', from[2].toFixed(0), '->', to[2].toFixed(0), 'MB');
console.log('errors', b.events.filter((e) => e.method === 'Runtime.exceptionThrown').length, 'requests', b.events.filter((e) => e.method === 'Network.requestWillBeSent').map((e) => e.params.request.url.slice(0, 5)));
await b.close();
