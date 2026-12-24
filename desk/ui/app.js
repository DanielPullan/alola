import { words } from "./words.js";

const KEY = "alola-desk";
const at = (id) => document.getElementById(id);

// Out of the address at once, so that it is in no history and no screenshot.
if (location.hash.length > 1) {
  sessionStorage.setItem(KEY, location.hash.slice(1));
  history.replaceState(null, "", "/");
}

let site = null;
let page = null;

async function call(method, path, body) {
  const headers = { "X-Alola-Desk": sessionStorage.getItem(KEY) ?? "" };
  if (site) headers["X-Alola-Site"] = site.id;
  const answer = await fetch(path, { method, headers, body: body && JSON.stringify(body) });
  const all = await answer.json();
  if (!answer.ok) throw new Error(`${all.error} ${all.hint}`);
  return all;
}

function say(text) {
  at("said").textContent = text;
}

function when(id, event, work) {
  at(id).addEventListener(event, async (e) => {
    e.preventDefault();
    try {
      await work();
    } catch (error) {
      say(error.message);
    }
  });
}

async function list() {
  say(site.title);
  const { pages } = await call("GET", "/api/pages");
  at("pages").replaceChildren(...pages.map(({ file, title, state }) => {
    const [item, button] = [document.createElement("li"), document.createElement("button")];
    button.textContent = `${title || file} (${state})`;
    button.addEventListener("click", () => edit(file).catch((error) => say(error.message)));
    item.append(button);
    return item;
  }));
}

async function edit(file) {
  page = await call("GET", `/api/page?file=${encodeURIComponent(file)}`);
  at("text").value = page.text;
  at("text").hidden = at("buttons").hidden = false;
}

when("open", "submit", async () => {
  site = await call("POST", "/api/open", { folder: at("folder").value });
  await list();
});

when("save", "click", async () => {
  const { file, seen } = page;
  Object.assign(page, await call("PUT", "/api/page", { file, text: at("text").value, seen }));
  await list();
  say(words.saved);
});

when("preview", "click", async () => {
  const { url, problem } = await call("PUT", "/api/preview", { file: page.file, text: at("text").value });
  at("frame").src = url;
  at("frame").hidden = false;
  say(problem ?? "");
});

at("folder-word").textContent = words.folder;
at("open-word").textContent = words.open;
at("save").textContent = words.save;
at("preview").textContent = words.preview;

try {
  if (!sessionStorage.getItem(KEY)) throw new Error(words.noSecret);
  const start = await call("GET", "/api/start");
  site = start.site;
  say(`${start.name} ${start.version}`);
  if (site) await list();
} catch (error) {
  say(error.message);
}
