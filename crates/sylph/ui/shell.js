"use strict";

const ICONS = {
  back: '<path d="M15 5l-7 7 7 7"/>',
  forward: '<path d="M9 5l7 7-7 7"/>',
  reload: '<path d="M20 12a8 8 0 1 1-2.34-5.66"/><path d="M20 4v5h-5"/>',
  sidebar: '<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><path d="M9.5 4.5v15"/>',
  extensions: '<path d="M10 4h4v3a2 2 0 1 0 4 0h2v13H4V7h6z"/>',
  downloads: '<path d="M12 4v11m-5-5 5 5 5-5M5 20h14"/>',
  lock: '<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>',
  globe: '<circle cx="12" cy="12" r="8"/><path d="M4 12h16M12 4c2.5 2.5 2.5 13.5 0 16M12 4c-2.5 2.5-2.5 13.5 0 16"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  close: '<path d="M7 7l10 10M17 7L7 17"/>',
  crash: '<path d="M12 3l9.5 17h-19z"/><path d="M12 10v4M12 17.5v.01"/>',
};

const svg = (name) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${ICONS[name]}</svg>`;

const el = (tag, className, html) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (html !== undefined) node.innerHTML = html;
  return node;
};

const send = (path, params) => {
  const url = new URL("sylph://cmd/" + path);
  for (const [key, value] of Object.entries(params || {})) url.searchParams.set(key, value);
  fetch(url.href, { mode: "no-cors" }).catch(() => {});
};

const iconButton = (name, label, onClick) => {
  const button = el("button", "icon", svg(name));
  button.title = label;
  button.setAttribute("aria-label", label);
  if (onClick) button.addEventListener("click", onClick);
  else button.disabled = true;
  return button;
};

let state = null;
let layoutKey = "";

function hostOf(url) {
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
}

function build(item, vertical) {
  switch (item) {
    case "navigation": {
      const nav = el("div", "nav");
      nav.append(
        iconButton("back", "Back (Alt+Left)", () => send("back")),
        iconButton("forward", "Forward (Alt+Right)", () => send("forward")),
        iconButton("reload", "Reload (Ctrl+R)", () => send("reload")),
      );
      return nav;
    }
    case "address": {
      const form = el("form", "address");
      const lock = el("span", "lock", svg("globe"));
      const input = el("input");
      input.spellcheck = false;
      input.setAttribute("aria-label", "Address");
      input.placeholder = "Search or enter address";
      input.addEventListener("focus", () => input.select());
      input.addEventListener("keydown", (event) => {
        if (event.key === "Escape") {
          input.value = state ? state.url : "";
          input.blur();
          send("focus-page");
        }
      });
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        if (!input.value.trim()) return;
        send("navigate", { to: input.value });
        input.blur();
        send("focus-page");
      });
      form.append(lock, input);
      return form;
    }
    case "tabs": {
      const tabs = el("div", "tabs");
      if (vertical) tabs.append(el("div", "section-label", "Tabs"));
      tabs.append(el("div", "tab-list"));
      const add = el("button", "new-tab", svg("plus") + (vertical ? "<span>New tab</span>" : ""));
      add.title = "New tab (Ctrl+T)";
      add.setAttribute("aria-label", "New tab");
      add.addEventListener("click", () => send("new-tab"));
      tabs.append(add);
      return tabs;
    }
    case "workspaces": {
      const ws = el("div", "workspaces");
      ws.append(el("span", "workspace", "Home"));
      return ws;
    }
    case "sidebar-toggle":
      return iconButton("sidebar", "Compact mode (Ctrl+Alt+S)", () => send("compact"));
    case "extensions":
      return iconButton("extensions", "Extensions");
    case "downloads":
      return iconButton("downloads", "Downloads");
    case "spacer":
      return el("div", "spacer");
    default:
      return null;
  }
}

function rebuild() {
  const frame = document.getElementById("page-frame");
  const c = state.content;
  Object.assign(frame.style, { left: c.x + "px", top: c.y + "px", width: c.w + "px", height: c.h + "px" });

  const root = document.getElementById("bars");
  const focused = document.activeElement && document.activeElement.closest(".address") ? document.activeElement.value : null;
  root.replaceChildren();
  for (const bar of state.bars) {
    const vertical = bar.edge === "left" || bar.edge === "right";
    const node = el("div", `bar ${bar.edge} ${vertical ? "vertical" : "horizontal"}`);
    Object.assign(node.style, { left: bar.x + "px", top: bar.y + "px", width: bar.w + "px", height: bar.h + "px" });
    const host = vertical ? el("div", "island") : node;
    for (const item of bar.items) {
      const part = build(item, vertical);
      if (part) host.append(part);
    }
    if (vertical) node.append(host);
    if (bar.items.includes("address")) node.append(el("div", "loading-line"));
    root.append(node);
  }
  if (focused !== null) {
    const input = root.querySelector(".address input");
    if (input) {
      input.value = focused;
      input.focus();
    }
  }
}

function tabNode(tab) {
  const blank = !tab.url || tab.url === "about:blank";
  const host = blank ? "" : hostOf(tab.url);
  const node = el("div", "tab");
  node.classList.toggle("active", tab.id === state.active);
  node.classList.toggle("loading", tab.loading);
  node.classList.toggle("crashed", tab.crashed);
  node.title = tab.title || tab.url;

  const favicon = el("div", "favicon");
  if (tab.crashed) favicon.innerHTML = svg("crash");
  else if (blank) favicon.classList.add("blank");
  else favicon.textContent = (host.replace(/^www\./, "")[0] || "s").toUpperCase();
  const text = el("div", "text");
  const title = el("span", "title");
  title.textContent = tab.title || host || "New tab";
  const hostLine = el("span", "host");
  hostLine.textContent = host;
  text.append(title, hostLine);

  const close = iconButton("close", "Close tab (Ctrl+W)", (event) => {
    event.stopPropagation();
    send("close-tab", { id: tab.id });
  });
  close.classList.add("close");

  node.append(favicon, text, close);
  node.addEventListener("click", () => send("select-tab", { id: tab.id }));
  node.addEventListener("auxclick", (event) => {
    if (event.button === 1) send("close-tab", { id: tab.id });
  });
  return node;
}

function renderTabs(list) {
  list.replaceChildren(...state.tabs.map(tabNode));
}

function renderCrash() {
  const panel = document.getElementById("crash");
  panel.hidden = state.crashed === null;
  if (state.crashed !== null) {
    panel.querySelector(".where").textContent = hostOf(state.url) || state.url;
    panel.querySelector(".reason").textContent = state.crashed;
  }
}

function refresh() {
  document.body.classList.toggle("loading", state.loading);
  const secure = state.url.startsWith("https:") || state.url.startsWith("sylph:");
  for (const input of document.querySelectorAll(".address input")) {
    if (document.activeElement !== input) input.value = state.url === "about:blank" ? "" : state.url;
  }
  for (const lock of document.querySelectorAll(".address .lock")) {
    lock.classList.toggle("secure", secure);
    lock.innerHTML = svg(secure ? "lock" : "globe");
  }
  for (const list of document.querySelectorAll(".tab-list")) renderTabs(list);
  renderCrash();
  for (const button of document.querySelectorAll('.nav button[title^="Back"]')) button.disabled = !state.canBack;
  for (const button of document.querySelectorAll('.nav button[title^="Forward"]')) button.disabled = !state.canForward;
}

window.sylph = {
  update(next) {
    state = next;
    const key = JSON.stringify([next.bars, next.content]);
    if (key !== layoutKey) {
      layoutKey = key;
      rebuild();
    }
    refresh();
  },
  focusAddress() {
    const input = document.querySelector(".address input");
    if (input) {
      input.focus();
      input.select();
    }
  },
  blur() {
    if (document.activeElement) document.activeElement.blur();
  },
};

document.querySelector("#crash .mark").innerHTML = svg("crash");
document.querySelector("#crash .primary").addEventListener("click", () => send("reload"));

send("ready");
