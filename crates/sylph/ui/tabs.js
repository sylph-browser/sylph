"use strict";

// Pages that stand for an empty tab: the address field stays empty for them.
const isBlank = (url) => !url || url === "about:blank" || url === "sylph://newtab/";

// Tabs in the shell: the essentials grid, folders, loose tabs, the context menu
// and drag and drop. Loaded before shell.js, which calls renderTabs().

const folderId = (place) => place.slice("folder-".length);

function tabLabel(tab) {
  const blank = isBlank(tab.url);
  const host = blank ? "" : hostOf(tab.url);
  return { blank, host, title: tab.title || host || "New tab" };
}

function favicon(tab, label) {
  const node = el("div", "favicon");
  const letter = () => {
    node.classList.remove("image");
    node.textContent = (label.host.replace(/^www\./, "")[0] || "s").toUpperCase();
  };
  if (tab.crashed) node.innerHTML = svg("crash");
  else if (label.blank) node.classList.add("blank");
  else if (tab.favicon) {
    const img = el("img");
    img.alt = "";
    img.draggable = false;
    img.addEventListener("error", letter);
    img.src = tab.favicon;
    node.classList.add("image");
    node.append(img);
  } else letter();
  return node;
}

function markTab(node, tab) {
  node.dataset.tab = tab.id;
  node.dataset.place = tab.place;
  node.classList.toggle("active", tab.id === state.active);
  node.classList.toggle("loading", tab.loading);
  node.classList.toggle("crashed", tab.crashed);
  node.classList.toggle("split", tab.split !== null);
  node.classList.toggle("on-screen", tab.id !== state.active && state.panes.length > 1 && state.panes.some((p) => p.id === tab.id));
  node.addEventListener("auxclick", (event) => {
    if (event.button === 1) send("close-tab", { id: tab.id });
  });
}

function tabRow(tab, iconOnly) {
  const label = tabLabel(tab);
  const node = el("div", iconOnly ? "tab icon-only" : "tab");
  node.title = tab.title || tab.url;
  node.append(favicon(tab, label));
  if (!iconOnly) {
    const text = el("div", "text");
    const title = el("span", "title");
    title.textContent = label.title;
    const host = el("span", "host");
    host.textContent = label.host;
    text.append(title, host);
    const close = iconButton("close", "Close tab (Ctrl+W)", (event) => {
      event.stopPropagation();
      send("close-tab", { id: tab.id });
    });
    close.classList.add("close");
    node.append(text, close);
  }
  markTab(node, tab);
  return node;
}

// Tab rows, with the tabs of one split side by side in a shared row.
function tabRows(tabs) {
  const nodes = [];
  for (let i = 0; i < tabs.length; ) {
    const split = tabs[i].split;
    let end = i + 1;
    while (split !== null && end < tabs.length && tabs[end].split === split) end++;
    if (end - i > 1) {
      const row = el("div", "split-row");
      row.title = "Split view";
      const members = tabs.slice(i, end);
      row.classList.toggle("active", members.some((t) => t.id === state.active));
      row.append(...members.map((t) => tabRow(t)));
      nodes.push(row);
    } else {
      nodes.push(tabRow(tabs[i]));
    }
    i = end;
  }
  return nodes;
}

function essentialTile(tab) {
  const node = el("div", "essential");
  node.title = tab.title || tab.url;
  node.append(favicon(tab, tabLabel(tab)));
  markTab(node, tab);
  return node;
}

function folderGroup(folder, tabs) {
  const group = el("div", "folder");
  group.classList.toggle("open", folder.open);
  const header = el("div", "folder-header");
  header.dataset.folder = folder.id;
  const chevron = el("span", "chevron", svg("forward"));
  const name = el("span", "name");
  name.textContent = folder.name;
  const count = el("span", "count");
  count.textContent = tabs.length;
  header.append(chevron, name, count);
  name.addEventListener("dblclick", (event) => {
    event.stopPropagation();
    renameFolder(folder, name);
  });
  const body = el("div", "folder-tabs");
  body.dataset.place = folder.id;
  if (folder.open) body.append(...tabRows(tabs));
  group.append(header, body);
  return group;
}

function renderTabs() {
  const pinned = state.tabs.filter((t) => t.place === "essentials");
  const grids = document.querySelectorAll(".essentials");
  for (const grid of grids) {
    grid.dataset.place = "essentials";
    grid.replaceChildren(...pinned.map(essentialTile));
    grid.classList.toggle("empty", pinned.length === 0);
  }
  for (const list of document.querySelectorAll(".tab-list")) {
    const vertical = !!list.closest(".vertical");
    const nodes = [];
    if (!vertical || grids.length === 0) {
      // Without an essentials grid, pinned tabs lead the list as icons.
      nodes.push(...pinned.map((t) => tabRow(t, true)));
    }
    if (vertical) {
      for (const folder of state.folders) {
        const inside = state.tabs.filter((t) => t.place === folder.id);
        nodes.push(folderGroup(folder, inside));
      }
      const loose = el("div", "loose");
      loose.dataset.place = "loose";
      loose.append(...tabRows(state.tabs.filter((t) => t.place === "loose")));
      nodes.push(loose);
    } else {
      list.dataset.place = "loose";
      nodes.push(...tabRows(state.tabs.filter((t) => t.place !== "essentials")));
    }
    list.replaceChildren(...nodes);
  }
}

function renameFolder(folder, name) {
  const input = el("input", "rename");
  input.value = folder.name;
  input.spellcheck = false;
  name.replaceWith(input);
  input.focus();
  input.select();
  let done = false;
  const finish = (save) => {
    if (done) return;
    done = true;
    if (save && input.value.trim() && input.value !== folder.name) {
      send("rename-folder", { id: folderId(folder.id), name: input.value });
    }
    input.replaceWith(name);
  };
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") finish(true);
    if (event.key === "Escape") finish(false);
    event.stopPropagation();
  });
  input.addEventListener("blur", () => finish(true));
  input.addEventListener("click", (event) => event.stopPropagation());
}

// Context menu

let menu = null;

function closeMenu() {
  if (menu) menu.remove();
  menu = null;
}

function openMenu(x, y, entries) {
  closeMenu();
  menu = el("div", "menu");
  menu.setAttribute("role", "menu");
  for (const [label, action] of entries) {
    const item = el("button", "menu-item");
    item.textContent = label;
    item.setAttribute("role", "menuitem");
    item.addEventListener("click", () => {
      closeMenu();
      action();
    });
    menu.append(item);
  }
  document.body.append(menu);
  placeMenu(x, y);
}

function placeMenu(x, y) {
  const box = menu.getBoundingClientRect();
  // Over the page in compact mode only the bar itself is drawn, so the menu stays inside it.
  const peek = document.querySelector(".bar.peek");
  const area = peek ? peek.getBoundingClientRect() : { left: 0, top: 0, right: innerWidth, bottom: innerHeight };
  menu.style.left = Math.max(area.left + 6, Math.min(x, area.right - box.width - 6)) + "px";
  menu.style.top = Math.max(area.top + 6, Math.min(y, area.bottom - box.height - 6)) + "px";
}

function tabMenu(id, place) {
  const entries = [];
  if (place === "essentials") entries.push(["Unpin", () => send("unpin-tab", { id })]);
  else entries.push(["Pin to essentials", () => send("pin-tab", { id })]);
  entries.push(["Add to new folder", () => send("new-folder", { tab: id })]);
  if (place.startsWith("folder-")) {
    entries.push(["Remove from folder", () => send("move-tab", { id, to: "loose" })]);
  }
  if (place !== "essentials") {
    for (const ws of state.workspaces) {
      if (ws.id !== state.workspace) {
        entries.push([`Move to ${ws.name}`, () => send("move-to-workspace", { id, workspace: ws.id })]);
      }
    }
  }
  entries.push(...splitMenu(id));
  entries.push(["Close tab", () => send("close-tab", { id })]);
  return entries;
}

function folderMenu(folder, header) {
  return [
    ["Rename folder", () => renameFolder(folder, header.querySelector(".name"))],
    ["Ungroup tabs", () => send("remove-folder", { id: folderId(folder.id) })],
  ];
}

document.addEventListener("contextmenu", (event) => {
  event.preventDefault();
  const tab = event.target.closest("[data-tab]");
  const header = event.target.closest(".folder-header");
  if (tab) {
    openMenu(event.clientX, event.clientY, tabMenu(Number(tab.dataset.tab), tab.dataset.place));
  } else if (header) {
    const folder = state.folders.find((f) => f.id === header.dataset.folder);
    if (folder) openMenu(event.clientX, event.clientY, folderMenu(folder, header));
  } else {
    closeMenu();
  }
});

document.addEventListener("mousedown", (event) => {
  if (menu && !menu.contains(event.target)) closeMenu();
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") closeMenu();
});

// Drag and drop, done with mouse events so it does not depend on HTML drag
// and drop support in the engine.

let press = null;
let drag = null;
let swallowClick = false;

function clearMarks() {
  for (const node of document.querySelectorAll(".drop-before, .drop-after, .drop-into")) {
    node.classList.remove("drop-before", "drop-after", "drop-into");
  }
}

// Where a drop at (x, y) would put the dragged tab: { to, before, mark, how }.
function dropTarget(x, y) {
  const hit = document.elementFromPoint(x, y);
  if (!hit) return null;
  const header = hit.closest(".folder-header");
  if (header) return { to: header.dataset.folder, before: null, mark: header, how: "drop-into" };
  const over = hit.closest("[data-tab]");
  const container = (over || hit).closest("[data-place]:not([data-tab])");
  if (!container) return null;
  const to = container.dataset.place;
  if (over && over.dataset.place === to && Number(over.dataset.tab) !== drag.id) {
    const box = over.getBoundingClientRect();
    const sideways = to === "essentials" || !over.closest(".vertical");
    const after = sideways ? x > box.left + box.width / 2 : y > box.top + box.height / 2;
    let before = Number(over.dataset.tab);
    if (after) {
      const ids = state.tabs.filter((t) => t.place === to || (to === "loose" && t.place !== "essentials" && !over.closest(".vertical"))).map((t) => t.id);
      const next = ids[ids.indexOf(before) + 1];
      before = next === undefined ? null : next;
    }
    return { to, before, mark: over, how: after ? "drop-after" : "drop-before" };
  }
  return { to, before: null, mark: container, how: "drop-into" };
}

document.addEventListener("mousedown", (event) => {
  const tab = event.button === 0 && event.target.closest("[data-tab]");
  if (!tab || event.target.closest("button")) return;
  press = { id: Number(tab.dataset.tab), node: tab, x: event.clientX, y: event.clientY };
});

document.addEventListener("mousemove", (event) => {
  if (!press) return;
  if (!drag) {
    if (Math.hypot(event.clientX - press.x, event.clientY - press.y) < 5) return;
    const box = press.node.getBoundingClientRect();
    const ghost = press.node.cloneNode(true);
    ghost.classList.add("ghost");
    ghost.style.width = box.width + "px";
    document.body.append(ghost);
    press.node.classList.add("dragging");
    document.body.classList.add("dragging-tab");
    drag = { id: press.id, node: press.node, ghost, dx: press.x - box.left, dy: press.y - box.top, target: null };
  }
  drag.ghost.style.left = event.clientX - drag.dx + "px";
  drag.ghost.style.top = event.clientY - drag.dy + "px";
  clearMarks();
  drag.target = dropTarget(event.clientX, event.clientY);
  if (drag.target) drag.target.mark.classList.add(drag.target.how);
});

document.addEventListener("mouseup", () => {
  if (drag) {
    const { id, target } = drag;
    drag.ghost.remove();
    drag.node.classList.remove("dragging");
    document.body.classList.remove("dragging-tab");
    clearMarks();
    if (target) {
      const params = { id, to: target.to };
      if (target.before !== null) params.before = target.before;
      send("move-tab", params);
    }
    swallowClick = true;
    setTimeout(() => (swallowClick = false), 0);
  }
  press = null;
  drag = null;
});

document.addEventListener("click", (event) => {
  if (swallowClick) {
    swallowClick = false;
    return;
  }
  const tab = event.target.closest("[data-tab]");
  if (tab && !event.target.closest("button")) send("select-tab", { id: Number(tab.dataset.tab) });
  const header = event.target.closest(".folder-header");
  if (header && !event.target.closest(".rename")) {
    const open = header.parentElement.classList.contains("open");
    send("open-folder", { id: folderId(header.dataset.folder), open: open ? 0 : 1 });
  }
});
