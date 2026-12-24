/* Ending the program from its page. What isn't saved is kept first, and nothing is cut short that readers would notice. */
import { $, h, put, rich } from './dom.js';
import { W } from './words.js';
import { S, flushSettings, settingsWait } from './state.js';
import { post, watch } from './api.js';
import { button, cancel, closeDialog, dialog, h1, leaveToast, tried } from './parts.js';
import { closeWriting, current, keepSafe } from './write.js';

const w = W.quit;
export const quit = tried(async stop => {
  if (current()) await keepSafe();
  if (settingsWait()) await flushSettings();
  try { await post('quit', { stop: stop === true }); }
  catch (e) { if (e.code !== 'publishing') { closeDialog(); throw e; } return dialog([h('h2', w.busy), h('p', w.busyText), h('div.acts', button(w.stop, () => quit(true), 'b save'), cancel(w.wait))]); }
  over(w.title, h('p.big-soft.gap-s', rich(w.text)), h('p.soft.gap-s', w.close));
});
/* The last thing that this page shows */
export function over(title, ...kids) {
  S.ended = true; S.run = null; watch.lost = watch.back = () => {}; // nobody answers any more, as it should be
  closeWriting(); closeDialog(); leaveToast(); put($('#stopped')); put($('#toast')); document.title = W.app.name;
  put($('#app'), h('main#main.page', h('div.wrap', h1(title), kids)));
  $('h1').focus();
}
