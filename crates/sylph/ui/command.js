"use strict";

// The command bar: one field for addresses, searches, open tabs, pages visited
// this session and browser actions. Loaded before shell.js, which hands it
// sylph.openCommandBar().

const COMMAND_LIMIT = 8;

let commandBar = null;

const activeTab = () => state.tabs.find((t) => t.id === state.active);

function looksLikeAddress(text) {
  return /^[a-z][a-z0-9+.-]*:/i.test(text) || (!/\s/.test(text) && (text.includes(".") || text.startsWith("localhost")));
}

function browserActions() {
  const tab = activeTab();
  const actions = [
    { title: "New tab", hint: "Ctrl+T", run: () => send("new-tab") },
    { title: "New workspace", run: () => send("new-workspace") },
    { title: "Reload page", hint: "Ctrl+R", run: () => send("reload") },
    { title: "Toggle compact mode", hint: "Ctrl+Alt+S", run: () => send("compact") },
    { title: "Next toolbar layout", hint: "Ctrl+Shift+L", run: () => send("preset") },
    { title: "Customize theme", run: () => setTimeout(openCustomizer) },
    { title: "Next theme", hint: "Ctrl+Alt+T", run: () => send("next-theme") },
  ];
  const themes = [["system", "System"], ["light", "Light"], ["dark", "Dark"], ...(state.themes || []).map((t) => [t.name, t.name])];
  for (const [name, label] of themes) {
    if (name !== state.theme) actions.push({ title: `Theme: ${label}`, run: () => send("theme", { name }) });
  }
  if (state.canBack) actions.push({ title: "Go back", hint: "Alt+Left", run: () => send("back") });
  if (state.canForward) actions.push({ title: "Go forward", hint: "Alt+Right", run: () => send("forward") });
  if (tab) {
    const id = tab.id;
    actions.push({ title: "Close tab", hint: "Ctrl+W", run: () => send("close-tab", { id }) });
    if (tab.place === "essentials") actions.push({ title: "Unpin tab", run: () => send("unpin-tab", { id }) });
    else actions.push({ title: "Pin tab to essentials", run: () => send("pin-tab", { id }) });
    if (tab.split !== null) actions.push({ title: "Remove tab from split", run: () => send("unsplit", { id }) });
  }
  const full = state.split && state.split.sizes.length >= 4;
  for (const other of state.tabs) {
    const shown = state.panes.some((p) => p.id === other.id);
    if (!tab || full || shown) continue;
    const name = tabLabel(other).title;
    actions.push({ title: `Split with ${name}`, run: () => send("split", { id: tab.id, with: other.id }) });
  }
  for (const ws of state.workspaces) {
    if (ws.id !== state.workspace) {
      actions.push({ title: `Switch to ${ws.name}`, run: () => send("switch-workspace", { id: ws.id }) });
    }
  }
  return actions.map((a) => ({ kind: "action", icon: "spark", detail: a.hint || "", ...a }));
}

// How well `words` match `text`: 0 for no match, higher for better ones.
function score(text, words) {
  const hay = text.toLowerCase();
  let total = 0;
  for (const word of words) {
    const at = hay.indexOf(word);
    if (at < 0) return 0;
    total += at === 0 ? 3 : /[\s/.:-]/.test(hay[at - 1]) ? 2 : 1;
  }
  return total;
}

function commandItems(text) {
  const query = text.trim();
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const bar = commandBar;
  const items = [];
  if (query) {
    const address = looksLikeAddress(query);
    items.push({
      kind: "go",
      icon: address ? "globe" : "search",
      title: address ? query : `Search for “${query}”`,
      detail: bar.newTab ? "New tab" : "",
      run: () => send(bar.newTab ? "open" : "navigate", { to: query }),
    });
  }
  const tabs = state.tabs
    .filter((t) => t.id !== state.active)
    .map((t) => ({ t, s: words.length ? score(`${t.title} ${t.url}`, words) : 1 }))
    .filter((x) => x.s > 0)
    .sort((a, b) => b.s - a.s)
    .map(({ t }) => ({
      kind: "tab",
      tab: t,
      title: tabLabel(t).title,
      detail: "Switch to tab",
      run: () => send("select-tab", { id: t.id }),
    }));
  const open = new Set(state.tabs.map((t) => t.url));
  const visited = bar.history
    .filter((h) => !open.has(h.url))
    .map((h) => ({ h, s: words.length ? score(`${h.title} ${h.url}`, words) : 1 }))
    .filter((x) => x.s > 0)
    .sort((a, b) => b.s - a.s)
    .map(({ h }) => ({
      kind: "history",
      icon: "clock",
      title: h.title || hostOf(h.url),
      detail: hostOf(h.url),
      run: () => send(bar.newTab ? "open" : "navigate", { to: h.url }),
    }));
  const actions = words.length
    ? browserActions()
        .map((a) => ({ a, s: score(a.title, words) }))
        .filter((x) => x.s > 0)
        .sort((a, b) => b.s - a.s)
        .map((x) => x.a)
    : [];
  items.push(...tabs.slice(0, query ? 3 : 5), ...actions.slice(0, 3), ...visited.slice(0, query ? 3 : 3));
  return items.slice(0, COMMAND_LIMIT);
}

function commandRow(item, index) {
  const row = el("div", "command-item");
  row.classList.toggle("selected", index === commandBar.selected);
  if (item.kind === "tab") row.append(favicon(item.tab, tabLabel(item.tab)));
  else row.append(el("span", "command-icon", svg(item.icon)));
  const title = el("span", "command-title");
  title.textContent = item.title;
  const detail = el("span", "command-detail");
  detail.textContent = item.detail;
  row.append(title, detail);
  // Keep the field focused, or its blur would close the bar before the click lands.
  row.addEventListener("mousedown", (event) => event.preventDefault());
  row.addEventListener("mousemove", () => {
    if (commandBar.selected !== index) {
      commandBar.selected = index;
      renderCommandList();
    }
  });
  row.addEventListener("click", () => runCommand(index));
  return row;
}

function renderCommandList() {
  const bar = commandBar;
  bar.list.replaceChildren(...bar.items.map(commandRow));
  bar.list.hidden = bar.items.length === 0;
  reportCommandBar();
}

function reportCommandBar() {
  if (!commandBar) return;
  const r = commandBar.node.getBoundingClientRect();
  send("command-bar", { x: r.left.toFixed(1), y: r.top.toFixed(1), w: r.width.toFixed(1), h: r.height.toFixed(1) });
}

function placeCommandBar() {
  const c = state.content;
  const width = Math.max(240, Math.min(640, c.w - 32));
  Object.assign(commandBar.node.style, {
    left: c.x + (c.w - width) / 2 + "px",
    top: c.y + Math.max(24, c.h * 0.16) + "px",
    width: width + "px",
  });
}

function openCommandBar(data) {
  closeCommandBar(false);
  const node = el("div", "command-bar");
  const field = el("div", "command-field", svg("search"));
  const input = el("input");
  input.spellcheck = false;
  input.placeholder = data.newTab ? "Search or enter address to open in a new tab" : "Search, enter address or type a command";
  input.setAttribute("aria-label", "Command bar");
  field.append(input);
  const list = el("div", "command-list");
  node.append(field, list);
  document.body.append(node);
  commandBar = { ...data, node, input, list, items: [], selected: 0 };
  placeCommandBar();

  const update = () => {
    commandBar.items = commandItems(input.value);
    commandBar.selected = 0;
    renderCommandList();
  };
  input.addEventListener("input", update);
  input.addEventListener("keydown", (event) => {
    const bar = commandBar;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      const n = bar.items.length;
      if (n) bar.selected = (bar.selected + step + n) % n;
      renderCommandList();
    } else if (event.key === "Enter") {
      event.preventDefault();
      runCommand(bar.selected);
    } else if (event.key === "Escape") {
      event.preventDefault();
      closeCommandBar(true);
    }
    event.stopPropagation();
  });
  input.addEventListener("blur", () => closeCommandBar(false));

  const blank = isBlank(data.url);
  if (!data.newTab && !blank) input.value = data.url;
  input.focus();
  input.select();
  update();
}

function runCommand(index) {
  const item = commandBar && commandBar.items[index];
  if (!item) return;
  closeCommandBar(false);
  item.run();
  send("focus-page");
}

// Closing hands the keyboard back to the page when `toPage` is set.
function closeCommandBar(toPage) {
  if (!commandBar) return;
  const bar = commandBar;
  commandBar = null;
  bar.node.remove();
  send("command-bar");
  if (toPage) send("focus-page");
}
