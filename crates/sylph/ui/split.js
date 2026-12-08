"use strict";

// Split view in the shell: a frame behind each page on screen and the dividers
// between them. Loaded before shell.js, which calls renderPanes().

const MIN_PANE = 0.1;

let dividerDrag = null;

function placeBox(node, r) {
  Object.assign(node.style, { left: r.x + "px", top: r.y + "px", width: r.w + "px", height: r.h + "px" });
}

function renderPanes() {
  const frame = document.getElementById("page-frame");
  const host = document.getElementById("panes");
  const panes = state.panes.length ? state.panes : [{ id: state.active, ...state.content }];
  const split = state.split && panes.length > 1;
  const active = panes.find((p) => p.id === state.active) || panes[0];
  placeBox(frame, active);
  frame.classList.toggle("split-active", split);
  document.body.classList.toggle("dragging-divider", dividerDrag !== null);

  host.replaceChildren();
  if (!split) return;
  for (const pane of panes) {
    if (pane === active) continue;
    const node = el("div", "pane");
    placeBox(node, pane);
    host.append(node);
  }
  for (let i = 0; i + 1 < panes.length; i++) {
    const left = panes[i];
    const right = panes[i + 1];
    const divider = el("div", "divider");
    divider.append(el("span", "grip"));
    placeBox(divider, { x: left.x + left.w, y: left.y, w: right.x - (left.x + left.w), h: left.h });
    divider.title = "Drag to resize, double-click to even out";
    divider.addEventListener("mousedown", (event) => startDividerDrag(event, i, panes));
    divider.addEventListener("dblclick", () => {
      const even = state.split.sizes.map(() => 1);
      send("resize-split", { id: state.split.id, sizes: even.join(",") });
    });
    host.append(divider);
  }
}

function startDividerDrag(event, index, panes) {
  if (event.button !== 0) return;
  event.preventDefault();
  dividerDrag = {
    id: state.split.id,
    index,
    startX: event.clientX,
    sizes: state.split.sizes.slice(),
    width: panes.reduce((sum, p) => sum + p.w, 0),
    pending: null,
  };
  document.body.classList.add("dragging-divider");
}

function dragDivider(event) {
  const drag = dividerDrag;
  if (!drag) return;
  const { index, sizes } = drag;
  const pair = sizes[index] + sizes[index + 1];
  let left = sizes[index] + (event.clientX - drag.startX) / Math.max(drag.width, 1);
  left = Math.min(Math.max(left, MIN_PANE), pair - MIN_PANE);
  const next = sizes.slice();
  next[index] = left;
  next[index + 1] = pair - left;
  // About one resize per frame is plenty; the browser lays out and sends the new panes back.
  if (drag.pending === null) drag.timer = setTimeout(() => flushDividerDrag(drag), 16);
  drag.pending = next;
}

function flushDividerDrag(drag) {
  clearTimeout(drag.timer);
  if (drag.pending) send("resize-split", { id: drag.id, sizes: drag.pending.map((s) => s.toFixed(4)).join(",") });
  drag.pending = null;
}

function endDividerDrag() {
  if (!dividerDrag) return;
  flushDividerDrag(dividerDrag);
  dividerDrag = null;
  document.body.classList.remove("dragging-divider");
}

// The shell keeps the pointer while a button is held, so moves over the pages
// still arrive here during a drag.
document.addEventListener("mousemove", dragDivider);
document.addEventListener("mouseup", endDividerDrag);

function splitMenu(id) {
  const tab = state.tabs.find((t) => t.id === id);
  if (!tab) return [];
  const entries = [];
  const current = state.split;
  const inCurrent = current && state.panes.some((p) => p.id === id);
  if (id !== state.active && !inCurrent && (!current || current.sizes.length < 4)) {
    entries.push(["Split with current tab", () => send("split", { id: state.active, with: id })]);
  }
  if (tab.split !== null) entries.push(["Remove from split", () => send("unsplit", { id })]);
  return entries;
}
