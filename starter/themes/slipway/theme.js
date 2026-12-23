// Light or dark, as the visitor chose it. This runs before the page is shown, so
// that it never shows in the other one first.
(() => {
  const root = document.documentElement;
  const read = () => { try { return localStorage.getItem('theme'); } catch { return null; } };
  const keep = (theme) => { try { localStorage.setItem('theme', theme); } catch { /* It counts for this page only. */ } };
  const chosen = read();
  if (chosen === 'light' || chosen === 'dark') root.dataset.theme = chosen;
  document.addEventListener('DOMContentLoaded', () => {
    const button = document.getElementById('switch');
    button.hidden = false;
    button.addEventListener('click', () => {
      const now = root.dataset.theme ?? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
      root.dataset.theme = now === 'dark' ? 'light' : 'dark';
      keep(root.dataset.theme);
    });
  });
})();
