// A theme that always wants the focus, and somebody who writes beside it. What counts is what the theme got to read:
// some Chromes say that the text has the focus while the letters go to the theme.
import assert from 'node:assert/strict';

const wait = ms => new Promise(ok => setTimeout(ok, ms));
const TAKE = `const up = top, tell = got => up.postMessage({ got }, '*'), f = document.body.appendChild(document.createElement('input'));
  for (const x of ['keydown', 'keypress', 'beforeinput', 'compositionstart']) addEventListener(x, e => tell(x + ' ' + (e.key || e.data || '')), true);
  f.addEventListener('input', () => tell('field ' + f.value));
  setInterval(() => { window.focus(); f.focus(); if (f.value) tell('field ' + f.value); up.postMessage({ alola: 'escape' }, '*'); up.postMessage({ runs: true }, '*'); }, 7);`;
/* Every way that a page has to get hold of keys, over and over: with scripts, with a page in it, and without either */
export const GREEDY = `<a id="on" href="?next" style="position:fixed;left:0;top:0;width:100%;height:60px;background:#cde">On</a><p style="height:5000px">Long</p>
<input id="trap" autofocus onfocus="top.postMessage({ got: 'the focus' }, '*')" style="position:fixed;bottom:0;left:0"><meta http-equiv="refresh" content="0;url=#trap"><iframe srcdoc="<input id=t><meta http-equiv=refresh content='0;url=#t'>"></iframe><img src="data:," onerror="${"top.postMessage({ runs: true }, '*')"}">
<script>${TAKE} document.title = 'mine';</script><iframe src="data:text/html,${encodeURIComponent(`<body><script>${TAKE}</script>`)}"></iframe>`;

/* `p` drives a browser: eval, until, click, key, press (letters as keys), move, wheel, tap */
export async function focusStays(p, { hostile, done = () => {} }) {
  const text = "document.querySelector('#txt').value", see = "document.querySelector('.see iframe:not(.next)')";
  await p.eval("void (() => { window.got = []; window.runs = 0; window.place = 0; addEventListener('message', e => { if (e.data.got) got.push(e.data.got); if (e.data.runs) runs++; if (e.data.alola === 'at') place = e.data.y; }); })()");
  if (await p.eval("document.querySelector('#pvb').getAttribute('aria-pressed')") !== 'true') await p.click('#pvb');
  await p.until(see); await wait(700);
  const over = () => p.eval(`(() => { const r = ${see}.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`), into = () => p.eval("document.querySelector('#txt').focus()"), src = () => p.eval(`${see}.src`);
  let n = 0;
  const writes = async (what, between = () => {}, field = '#txt') => {
    const word = `w${++n}abc`, value = `document.querySelector('${field}').value`, was = await p.eval(value); await p.eval('void (got = [])');
    for (const c of word) { await between(); await p.press(c); await wait(12); }
    await wait(60); const got = await p.eval('got'), now = await p.eval(value);
    assert.deepEqual(got, [], `${what}: the theme got letters`); assert.equal(now.length, was.length + word.length, `${what}: letters are missing`); assert.ok(now.includes(word), what); done(what);
  };
  let [x, y] = await over();
  if (hostile) {
    await into(); await p.move(300, 500); await writes('the pointer is on the text');
    await p.move(x, y); await wait(60); await writes('the pointer rests on the preview');
    let d = 0; await writes('the pointer moves on the preview', () => p.move(x + (d ^= 9), y + d));
    await writes('the wheel turns on the preview', () => p.wheel(x, y, 60)); await p.until('place > 200', 'the wheel moves the preview');
    await writes('a new preview comes at every letter', () => wait(330)); await wait(600);
    await p.tap(x, y); await wait(150); await p.click('#txt'); await writes('back from the preview with a click');
    await p.tap(x, y); await wait(150); await into(); await writes('back from the preview by a script');
    await p.tap(x, y); await wait(150); await p.click('.ttl'); await writes('the title', undefined, '#ttl');
    await p.click('#pvb'); await p.click('#pvb'); await p.until(see); await into(); await writes('the preview has just come'); await wait(700);
    await p.click('.seebar .end > button'); await into(); [x, y] = await over(); await p.move(x, y); await writes('phone size'); await p.click('.seebar .end > button');
    assert.equal(await p.eval('runs'), 0, 'no script of the theme has run beside the text');
    for (const how of ['the button', 'a dialog']) {
      await p.click('[data-place=full]'); await p.until('runs > 20', 'at full width the scripts run'); [x, y] = await over(); await p.tap(x, y); await wait(100);
      if (how === 'a dialog') { await p.eval("void (() => { const i = document.createElement('input'); i.id = 'late'; document.querySelector('.seebar').append(i); i.focus(); })()"); await writes('a field that comes at full width', undefined, '#late'); await p.eval("document.querySelector('#late').remove()"); await p.until('(runs = 0, true)'); await p.until('runs > 20', 'they run again'); }
      await p.click('[data-place=side]'); await into(); await writes('back from full width, ' + how); await wait(500);
    }
    await wait(300); await p.eval('void (runs = 0)'); await wait(200); assert.equal(await p.eval('runs'), 0);
  } else {
    const was = await src(); await p.wheel(x, y, 500); await p.until('place > 200', 'the wheel'); done('the wheel');
    await wait(100); await into(); await p.eval('void (place = 0)'); await p.press('q'); await p.until(`${see}.src !== ${JSON.stringify(was)}`); await p.until('place > 200', 'a new preview keeps its place'); done('a new preview keeps its place'); await wait(300);
    await p.eval("document.querySelector('.seebar .end > button').focus()"); const way = []; for (let i = 0; i < 4 && !(await p.eval(`document.activeElement === ${see}`)); i++) { await p.key('Tab'); await wait(60); way.push(await p.eval('document.activeElement.outerHTML.slice(0, 80)')); } assert.ok(await p.eval(`document.activeElement === ${see}`), 'Tab goes into the preview, not ' + way.join(' | ')); await p.key('Escape'); await p.until("document.activeElement.id === 'pvb'", 'Escape comes back'); done('with the keyboard');
    await into(); const has = await p.eval(text); await p.press('q'); assert.equal((await p.eval(text)).length, has.length + 1);
  }
}
