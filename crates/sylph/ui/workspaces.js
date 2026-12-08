"use strict";

// Workspaces: the switcher in the sidebar, the editor for name, icon and
// colour, and the accent colour of the active workspace. Loaded after tabs.js
// (for the menu helpers) and before shell.js, which calls renderWorkspaces().

const WORKSPACE_ICONS = ["home", "briefcase", "code", "book", "star", "leaf", "music", "game"];
const WORKSPACE_ACCENTS = ["#5A5BE0", "#0E8A5F", "#D9480F", "#C2255C", "#1971C2", "#0C8599"];

const activeWorkspace = () => state.workspaces.find((w) => w.id === state.workspace);

// A light tint of the accent on white, for selected backgrounds.
function tint(hex, amount) {
  const n = parseInt(hex.slice(1), 16);
  const mix = (c) => Math.round(255 - (255 - c) * amount);
  return `rgb(${mix(n >> 16)}, ${mix((n >> 8) & 255)}, ${mix(n & 255)})`;
}

function applyAccent() {
  const ws = activeWorkspace();
  if (!ws) return;
  const root = document.documentElement.style;
  root.setProperty("--accent", ws.accent);
  root.setProperty("--accent-soft", tint(ws.accent, 0.1));
}

function workspaceButton(ws, index) {
  const button = el("button", "ws", svg(ws.icon in ICONS ? ws.icon : "home"));
  button.dataset.workspace = ws.id;
  button.style.setProperty("--ws", ws.accent);
  button.style.setProperty("--ws-soft", tint(ws.accent, 0.14));
  button.classList.toggle("active", ws.id === state.workspace);
  const key = index < 8 ? index + 1 : index === state.workspaces.length - 1 ? 9 : null;
  button.title = key ? `${ws.name} (Alt+${key})` : ws.name;
  button.setAttribute("aria-label", ws.name);
  button.addEventListener("click", () => send("switch-workspace", { id: ws.id }));
  return button;
}

function renderWorkspaces() {
  applyAccent();
  const ws = activeWorkspace();
  for (const label of document.querySelectorAll(".tabs .section-label")) {
    label.textContent = ws ? ws.name : "Tabs";
  }
  for (const node of document.querySelectorAll(".workspaces")) {
    const add = iconButton("plus", "New workspace", () => send("new-workspace"));
    add.classList.add("ws-add");
    node.replaceChildren(...state.workspaces.map(workspaceButton), add);
  }
}

function workspaceEditor(ws) {
  const panel = el("div", "menu ws-editor");
  const name = el("input", "ws-name");
  name.value = ws.name;
  name.spellcheck = false;
  name.setAttribute("aria-label", "Workspace name");
  const rename = () => {
    if (name.value.trim() && name.value.trim() !== ws.name) {
      send("rename-workspace", { id: ws.id, name: name.value });
    }
  };
  name.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      rename();
      closeMenu();
    }
    event.stopPropagation();
  });
  name.addEventListener("change", rename);

  const icons = el("div", "ws-icons");
  for (const icon of WORKSPACE_ICONS) {
    const pick = el("button", "ws-pick", svg(icon));
    pick.title = icon;
    pick.classList.toggle("active", icon === ws.icon);
    pick.addEventListener("click", () => send("workspace-icon", { id: ws.id, icon }));
    icons.append(pick);
  }

  const colours = el("div", "ws-colours");
  for (const accent of WORKSPACE_ACCENTS) {
    const pick = el("button", "ws-swatch");
    pick.style.background = accent;
    pick.style.color = accent;
    pick.title = accent;
    pick.classList.toggle("active", accent.toLowerCase() === ws.accent.toLowerCase());
    pick.addEventListener("click", () => send("workspace-accent", { id: ws.id, accent }));
    colours.append(pick);
  }

  panel.append(name, icons, colours);
  if (state.workspaces.length > 1) {
    const remove = el("button", "menu-item danger");
    remove.textContent = "Delete workspace";
    remove.title = "Its tabs move to the neighbouring workspace";
    remove.addEventListener("click", () => {
      closeMenu();
      send("remove-workspace", { id: ws.id });
    });
    panel.append(remove);
  }
  return panel;
}

// The editor stays open while its choices update the state, so it is rebuilt
// in place after each update.
let editing = null;

function openWorkspaceEditor(ws, x, y) {
  closeMenu();
  editing = { id: ws.id, x, y };
  menu = workspaceEditor(ws);
  document.body.append(menu);
  placeMenu(x, y);
  const input = menu.querySelector(".ws-name");
  input.focus();
  input.select();
}

function refreshWorkspaceEditor() {
  if (!editing || !menu || !menu.classList.contains("ws-editor")) {
    editing = null;
    return;
  }
  const ws = state.workspaces.find((w) => w.id === editing.id);
  if (!ws) {
    closeMenu();
    return;
  }
  const typing = document.activeElement === menu.querySelector(".ws-name");
  const next = workspaceEditor(ws);
  if (typing) next.querySelector(".ws-name").value = menu.querySelector(".ws-name").value;
  menu.replaceWith(next);
  menu = next;
  placeMenu(editing.x, editing.y);
  if (typing) next.querySelector(".ws-name").focus();
}

document.addEventListener("contextmenu", (event) => {
  const button = event.target.closest("[data-workspace]");
  if (!button) return;
  const ws = state.workspaces.find((w) => w.id === Number(button.dataset.workspace));
  if (ws) openWorkspaceEditor(ws, event.clientX, event.clientY);
});
