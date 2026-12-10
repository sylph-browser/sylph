"use strict";

// Themes: applies the custom theme's CSS variables and the accent colour,
// and the customizer for making and switching themes. Loaded after
// workspaces.js and before shell.js, which calls applyTheme().

const DEFAULT_ACCENT = "#5a5be0";

const THEME_PRESETS = [
  { name: "Lavender", base: "light", accent: "#7a5af8", background: "#f4f1ff", surface: "#ffffff", text: "#1e1b3a", radius: 16 },
  { name: "Ocean", base: "light", accent: "#0b7fab", background: "#eef6fa", surface: "#ffffff", text: "#0d2533", radius: 12 },
  { name: "Rose", base: "light", accent: "#c2255c", background: "#fff1f4", surface: "#ffffff", text: "#3a1220", radius: 14 },
  { name: "Mono", base: "light", accent: "#1f1f1f", background: "#f2f2f2", surface: "#ffffff", text: "#111111", radius: 4 },
  { name: "Forest", base: "dark", accent: "#3ccb94", background: "#0f1a16", surface: "#16241f", text: "#e3efe9", radius: 10 },
  { name: "Midnight", base: "dark", accent: "#8a8cff", background: "#0b0e1a", surface: "#151a2b", text: "#e7eaf3", radius: 12 },
];

const ACCENT_SWATCHES = ["#5a5be0", "#7a5af8", "#0e8a5f", "#0b7fab", "#c2255c", "#d9480f", "#a16207", "#1f1f1f"];
const RADII = [["Square", 2], ["Soft", 8], ["Default", 12], ["Round", 18]];
const COLOR_FIELDS = [["accent", "Accent"], ["background", "Background"], ["surface", "Panels"], ["text", "Text"]];

const isHex = (v) => /^#[0-9a-f]{6}$/i.test(v);
const rgba = (hex, a) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${n >> 16}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

let appliedVars = [];

// Sets the custom theme's variables, or clears them for light and dark.
function applyTheme() {
  const root = document.documentElement.style;
  for (const name of appliedVars) root.removeProperty(name);
  appliedVars = [];
  for (const [name, value] of Object.entries(state.themeVars || {})) {
    root.setProperty(name, value);
    appliedVars.push(name);
  }
  applyAccent();
}

// The accent: the active workspace's own colour, unless it kept the default,
// in which case the theme's.
function accentColour(ws = activeWorkspace()) {
  if (ws && ws.accent.toLowerCase() !== DEFAULT_ACCENT) return ws.accent;
  const themed = state.themeVars && state.themeVars["--accent"];
  return themed || (state.dark ? "#8a8cff" : DEFAULT_ACCENT);
}

function applyAccent() {
  const root = document.documentElement.style;
  const accent = accentColour();
  root.setProperty("--accent", accent);
  root.setProperty("--accent-soft", rgba(accent, state.dark ? 0.22 : 0.12));
}

// The customizer.

let customizer = null;

function uniqueName(base) {
  const taken = new Set((state.themes || []).map((t) => t.name));
  if (!taken.has(base)) return base;
  for (let i = 2; ; i++) if (!taken.has(`${base} ${i}`)) return `${base} ${i}`;
}

function startingDraft() {
  const current = (state.themes || []).find((t) => t.name === state.theme);
  if (current) return { ...current };
  const from = state.dark ? THEME_PRESETS[5] : { base: "light", accent: DEFAULT_ACCENT, background: "#eef2f8", surface: "#ffffff", text: "#0f172a", radius: 12 };
  return { ...from, name: uniqueName("My theme") };
}

function openCustomizer() {
  closeCustomizer();
  const node = el("div", "customizer");
  node.setAttribute("role", "dialog");
  node.setAttribute("aria-label", "Customize theme");
  document.body.appendChild(node);
  customizer = { node, draft: startingDraft() };
  node.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closeCustomizer(true);
    }
  });
  renderCustomizer();
  placeCustomizer();
  reportCustomizer();
  const name = node.querySelector(".cz-name");
  if (name) name.focus();
}

function closeCustomizer(toPage) {
  if (!customizer) return;
  customizer.node.remove();
  customizer = null;
  send("overlay");
  if (toPage && !state.setup) send("focus-page");
}

function placeCustomizer() {
  if (!customizer) return;
  const width = Math.min(720, window.innerWidth - 32);
  Object.assign(customizer.node.style, {
    width: width + "px",
    left: (window.innerWidth - width) / 2 + "px",
    top: Math.max(16, (window.innerHeight - customizer.node.offsetHeight) / 2) + "px",
  });
}

function reportCustomizer() {
  if (!customizer) return;
  const r = customizer.node.getBoundingClientRect();
  send("overlay", { x: r.left.toFixed(1), y: r.top.toFixed(1), w: r.width.toFixed(1), h: r.height.toFixed(1) });
}

function draftValid(d) {
  const name = d.name.trim();
  return name.length > 0 && name.length <= 32 && !["system", "light", "dark"].includes(name)
    && COLOR_FIELDS.every(([key]) => isHex(d[key]));
}

function previewStyle(d) {
  const ok = (v, fallback) => (isHex(v) ? v : fallback);
  return [
    `--p-bg: ${ok(d.background, "#eef2f8")}`,
    `--p-surface: ${ok(d.surface, "#ffffff")}`,
    `--p-text: ${ok(d.text, "#0f172a")}`,
    `--p-accent: ${ok(d.accent, DEFAULT_ACCENT)}`,
    `--p-round: ${d.radius / 12}`,
  ].join(";");
}

function renderCustomizer() {
  if (!customizer) return;
  const { node, draft } = customizer;
  const focused = document.activeElement && node.contains(document.activeElement) ? document.activeElement.dataset.key : null;
  node.innerHTML = "";

  const head = el("div", "cz-head");
  head.appendChild(el("h2", "", "Customize theme"));
  const close = el("button", "cz-close", svg("close"));
  close.type = "button";
  close.title = "Close (Esc)";
  close.addEventListener("click", () => closeCustomizer(true));
  head.appendChild(close);
  node.appendChild(head);

  const body = el("div", "cz-body");
  const preview = el("div", "cz-preview");
  preview.setAttribute("style", previewStyle(draft));
  preview.innerHTML = `
    <div class="cz-p-side"><i class="on"></i><i></i><i></i></div>
    <div class="cz-p-main"><div class="cz-p-bar"></div><div class="cz-p-page"><b></b><i></i><i></i><span></span></div></div>`;
  body.appendChild(preview);

  const form = el("div", "cz-form");

  const nameRow = el("label", "cz-row");
  nameRow.appendChild(el("span", "", "Name"));
  const name = el("input", "cz-name cz-text");
  name.value = draft.name;
  name.maxLength = 32;
  name.dataset.key = "name";
  name.addEventListener("input", () => { draft.name = name.value; refreshCustomizer(); });
  nameRow.appendChild(name);
  form.appendChild(nameRow);

  const baseRow = el("div", "cz-row");
  baseRow.appendChild(el("span", "", "Base"));
  const bases = el("div", "cz-segments");
  for (const base of ["light", "dark"]) {
    const b = el("button", draft.base === base ? "on" : "", base === "light" ? "Light" : "Dark");
    b.type = "button";
    b.addEventListener("click", () => { draft.base = base; renderCustomizer(); });
    bases.appendChild(b);
  }
  baseRow.appendChild(bases);
  form.appendChild(baseRow);

  for (const [key, label] of COLOR_FIELDS) {
    const row = el("label", "cz-row");
    row.appendChild(el("span", "", label));
    const field = el("div", "cz-colour");
    const chip = el("i", "cz-chip");
    if (isHex(draft[key])) chip.style.background = draft[key];
    const input = el("input", "cz-text");
    input.value = draft[key];
    input.maxLength = 7;
    input.spellcheck = false;
    input.dataset.key = key;
    input.classList.toggle("invalid", !isHex(draft[key]));
    input.addEventListener("input", () => {
      draft[key] = input.value.trim();
      input.classList.toggle("invalid", !isHex(draft[key]));
      if (isHex(draft[key])) chip.style.background = draft[key];
      refreshCustomizer();
    });
    field.append(chip, input);
    if (key === "accent") {
      const swatches = el("div", "cz-swatches");
      for (const colour of ACCENT_SWATCHES) {
        const s = el("button", draft.accent.toLowerCase() === colour ? "on" : "");
        s.type = "button";
        s.style.background = colour;
        s.title = colour;
        s.addEventListener("click", (event) => { event.preventDefault(); draft.accent = colour; renderCustomizer(); });
        swatches.appendChild(s);
      }
      field.appendChild(swatches);
    }
    row.appendChild(field);
    form.appendChild(row);
  }

  const radiusRow = el("div", "cz-row");
  radiusRow.appendChild(el("span", "", "Corners"));
  const radii = el("div", "cz-segments");
  for (const [label, value] of RADII) {
    const b = el("button", draft.radius === value ? "on" : "", label);
    b.type = "button";
    b.addEventListener("click", () => { draft.radius = value; renderCustomizer(); });
    radii.appendChild(b);
  }
  radiusRow.appendChild(radii);
  form.appendChild(radiusRow);
  body.appendChild(form);
  node.appendChild(body);

  const presets = el("div", "cz-strip");
  presets.appendChild(el("span", "cz-label", "Start from"));
  for (const preset of THEME_PRESETS) {
    const b = el("button", "cz-preset");
    b.type = "button";
    b.innerHTML = `<i style="background:${preset.background}"><b style="background:${preset.accent}"></b></i>`;
    b.appendChild(document.createTextNode(preset.name));
    b.addEventListener("click", () => {
      customizer.draft = { ...preset, name: uniqueName(preset.name) };
      renderCustomizer();
    });
    presets.appendChild(b);
  }
  node.appendChild(presets);

  const saved = state.themes || [];
  if (saved.length) {
    const strip = el("div", "cz-strip");
    strip.appendChild(el("span", "cz-label", "Your themes"));
    for (const theme of saved) {
      const chip = el("span", "cz-saved" + (theme.name === state.theme ? " on" : ""));
      const use = el("button", "");
      use.type = "button";
      use.innerHTML = `<i style="background:${theme.background}"><b style="background:${theme.accent}"></b></i>`;
      use.appendChild(document.createTextNode(theme.name));
      use.title = "Use and edit " + theme.name;
      use.addEventListener("click", () => {
        send("theme", { name: theme.name });
        customizer.draft = { ...theme };
        renderCustomizer();
      });
      const del = el("button", "cz-delete", svg("close"));
      del.type = "button";
      del.title = "Delete " + theme.name;
      del.addEventListener("click", () => send("delete-theme", { name: theme.name }));
      chip.append(use, del);
      strip.appendChild(chip);
    }
    node.appendChild(strip);
  }

  const foot = el("div", "cz-foot");
  foot.appendChild(el("span", "cz-hint", "Ctrl+Alt+T switches between themes."));
  const cancel = el("button", "cz-cancel", "Cancel");
  cancel.type = "button";
  cancel.addEventListener("click", () => closeCustomizer(true));
  const save = el("button", "cz-save", "Save and use");
  save.type = "button";
  save.addEventListener("click", () => {
    if (!draftValid(customizer.draft)) return;
    const d = customizer.draft;
    send("save-theme", { name: d.name.trim(), base: d.base, accent: d.accent, background: d.background, surface: d.surface, text: d.text, radius: d.radius });
    closeCustomizer(true);
  });
  foot.append(cancel, save);
  node.appendChild(foot);
  refreshCustomizer();

  if (focused) {
    const again = node.querySelector(`[data-key="${focused}"]`);
    if (again) again.focus();
  }
  placeCustomizer();
  reportCustomizer();
}

// Updates the preview and the save button without rebuilding the form.
function refreshCustomizer() {
  if (!customizer) return;
  const { node, draft } = customizer;
  node.querySelector(".cz-preview").setAttribute("style", previewStyle(draft));
  node.querySelector(".cz-save").disabled = !draftValid(draft);
}

// Called on every state update, for the saved themes list.
function refreshCustomizerState() {
  if (!customizer) return;
  const key = JSON.stringify([state.themes, state.theme]);
  if (key !== customizer.key) {
    customizer.key = key;
    renderCustomizer();
  }
}
