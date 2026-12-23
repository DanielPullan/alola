// The search of PicoSearch for a site of plain files, made by Alola. It ranks pages
// as `alola serve` does (src/stand_ins/search.rs). What a visitor looks for stays in
// the browser: this only asks the site itself for the list of its pages.
(() => {
  const script = document.currentScript;

  // On the page for what isn't there: an old address such as search/words.
  if (script.dataset.search !== undefined) {
    const root = new URL('.', script.src).pathname;
    if (!location.pathname.startsWith(root)) return;
    const names = location.pathname.slice(root.length).split('/').filter(Boolean);
    // In search/search, the second one is the word.
    const at = names.slice(0, -1).lastIndexOf('search');
    const page = names.slice(0, at + 1).join('/');
    if (at < 0 || !script.dataset.search.split(' ').includes(page)) return;
    location.replace(`${root}${page}/?q=${names[at + 1].replaceAll('&', '%26')}`);
    return;
  }

  const words = (new URLSearchParams(location.search).getAll('q').pop() ?? '')
    .replace(/^\p{White_Space}+/u, '')
    .replace(/\p{White_Space}+$/u, '');
  const box = document.getElementById('alola-search');
  if (!words || !box) return;
  for (const field of document.querySelectorAll('input[name="q"]')) field.value ||= words;

  // Screen readers say what is put into it, so it is filled once, at the end.
  let status = box.querySelector('[role="status"]');
  if (!status) {
    status = document.createElement('p');
    status.className = 'search-status';
    status.setAttribute('role', 'status');
  }
  box.replaceChildren(status);

  if (location.protocol === 'file:') {
    status.textContent = 'The search needs a web server. It can’t work with files that are opened from a disk.';
    return;
  }

  const list = new URL('alola-search.json', location.href);
  fetch(list)
    .then((answer) => {
      if (!answer.ok) throw new Error(`${list} gave ${answer.status}`);
      return answer.json();
    })
    .then(({ low, pages }) => {
      const wanted = wordsOf(low);
      const found = pages
        .map(([url, title, text]) => ({ url, title, rank: rank(title.toLowerCase(), text, wanted) }))
        .filter((page) => page.rank > 0)
        .sort((a, b) => b.rank - a.rank);
      if (found.length > 0) box.append(listOf(found));
      const pagesFound = found.length === 1 ? '1 page' : `${found.length || 'No'} pages`;
      status.textContent = `${pagesFound} found for “${words}”.`;
    })
    .catch((error) => {
      status.textContent = 'The search doesn’t work just now, as its list of pages can’t be loaded.';
      console.error(error);
    });

  function listOf(found) {
    const all = document.createElement('ol');
    all.className = 'search-results';
    for (const { url, title } of found) {
      const link = document.createElement('a');
      link.href = new URL(url, list).href;
      link.textContent = title || url.replace(/^(\.\.\/)+/, '');
      const item = document.createElement('li');
      item.append(link);
      all.append(item);
    }
    return all;
  }

  /// The words to look for, each with what it is worth, and all of them as one text.
  /// As on the server, only the first 200 letters and the first 10 words count, and
  /// each word once.
  function wordsOf(low) {
    const terms = [...words].slice(0, 200).join('').toLowerCase();
    const all = [...new Set(terms.split(/\p{White_Space}+/u).filter(Boolean))].slice(0, 10);
    const others = all.filter((word) => !low.includes(word));
    const single = (others.length > 0 ? others : all).map((word) => ({ word, value: low.includes(word) ? 0.2 : 1 }));
    return { terms, single };
  }

  /// How well a page fits. 0 if it doesn't.
  function rank(title, text, { terms, single }) {
    if (rankIn(title, terms) >= 1) return 5;
    return single
      .map(({ word, value }) => (rankIn(title, word) + rankIn(text, word) * 0.2) * value)
      .reduce((sum, one) => sum + one, 0);
  }

  /// Whole words count most, then the starts of words, and then what is inside.
  /// More than three don't count.
  function rankIn(text, word) {
    let [whole, starts, inside] = [0, 0, 0];
    for (let at = text.indexOf(word); at >= 0 && whole < 3; at = text.indexOf(word, at + word.length)) {
      const isStart = isEdge(text, at);
      const isEnd = isEdge(text, at + word.length);
      if (isStart && isEnd) whole++;
      else if (isStart) starts++;
      else if (!isEnd) inside++;
    }
    if (whole > 0) return whole;
    return starts > 0 ? Math.min(starts, 3) * 0.5 : Math.min(inside, 3) * 0.05;
  }

  function isEdge(text, at) {
    // A sign can be two characters long.
    const before = text.codePointAt(at - 2) > 0xffff ? at - 2 : at - 1;
    return isWord(text.codePointAt(before)) !== isWord(text.codePointAt(at));
  }

  function isWord(code) {
    return code !== undefined && /[\p{Alphabetic}\p{N}_]/u.test(String.fromCodePoint(code));
  }
})();
