"use strict";

// First-run setup: brand animation, then layout, theme, import and a short
// list of shortcuts. Every step can be skipped.

const LAYOUTS = [
  { name: "breeze", title: "Breeze", detail: "Tabs in a sidebar, address on top", parts: ["left", "top"] },
  { name: "drift", title: "Drift", detail: "Everything in one sidebar", parts: ["left-wide"] },
  { name: "classic", title: "Classic", detail: "Tabs and address across the top", parts: ["top", "top-2"] },
  { name: "calm", title: "Calm", detail: "Only the address bar", parts: ["top"] },
  { name: "mirror", title: "Mirror", detail: "Breeze with the sidebar on the right", parts: ["right", "top"] },
  { name: "layers", title: "Layers", detail: "Tabs left, tools at the bottom", parts: ["left", "top", "bottom"] },
];

const THEMES = [
  { name: "system", title: "System", detail: "Follows your computer" },
  { name: "light", title: "Light", detail: "Bright and airy" },
  { name: "dark", title: "Dark", detail: "Easy on the eyes at night" },
];

const SOURCES = { chrome: "Chrome", edge: "Edge", firefox: "Firefox" };

const SHORTCUTS = [
  ["Ctrl+T", "Search, open a page or run an action in a new tab"],
  ["Ctrl+L", "The same, in the current tab"],
  ["Ctrl+Shift+L", "Switch to the next layout"],
  ["Ctrl+Alt+S", "Compact mode: hide the bars until you need them"],
];

const STEPS = ["intro", "layout", "theme", "import", "done"];

let setup = null;

function openSetup() {
  const root = el("div", "");
  root.id = "setup";
  root.innerHTML = `
    <div class="setup-intro">
      <img class="setup-mark" src="brand/mark.svg" alt="">
      <img class="setup-word light-only" src="brand/wordmark.svg" alt="sylph">
      <img class="setup-word dark-only" src="brand/wordmark-white.svg" alt="">
    </div>
    <div class="setup-card" hidden>
      <button class="setup-skip-all" type="button">Skip setup</button>
      <div class="setup-body"></div>
      <div class="setup-footer">
        <div class="setup-dots"></div>
        <button class="setup-back" type="button">Back</button>
        <button class="setup-skip" type="button">Skip</button>
        <button class="primary setup-next" type="button">Continue</button>
      </div>
    </div>`;
  document.body.appendChild(root);
  setup = { root, step: 0, imports: {} };

  root.querySelector(".setup-skip-all").addEventListener("click", finishSetup);
  root.querySelector(".setup-back").addEventListener("click", () => goTo(setup.step - 1));
  root.querySelector(".setup-skip").addEventListener("click", () => goTo(setup.step + 1));
  root.querySelector(".setup-next").addEventListener("click", () => {
    if (STEPS[setup.step] === "done") finishSetup();
    else goTo(setup.step + 1);
  });
  root.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && setup.step > 0 && !event.target.closest(".setup-option")) {
      event.preventDefault();
      root.querySelector(".setup-next").click();
    }
  });

  // The intro plays once; a click or key press skips it.
  const skipIntro = () => {
    if (setup && setup.step === 0) goTo(1);
  };
  setup.introTimer = setTimeout(skipIntro, 2600);
  root.querySelector(".setup-intro").addEventListener("click", skipIntro);
  document.addEventListener("keydown", skipIntro, { once: true });
}

function finishSetup() {
  if (!setup) return;
  send("finish-setup");
}

function closeSetup() {
  if (!setup) return;
  const { root } = setup;
  clearTimeout(setup.introTimer);
  setup = null;
  root.classList.add("leaving");
  setTimeout(() => root.remove(), 320);
}

function goTo(step) {
  if (!setup) return;
  step = Math.max(1, Math.min(STEPS.length - 1, step));
  if (setup.step === 0) {
    clearTimeout(setup.introTimer);
    setup.root.classList.add("past-intro");
    setup.root.querySelector(".setup-card").hidden = false;
  }
  setup.step = step;
  renderSetupStep();
  setup.root.querySelector(".setup-next").focus();
}

function option(className, selected, html, onPick) {
  const button = el("button", "setup-option " + className, html);
  button.type = "button";
  button.classList.toggle("selected", selected);
  button.setAttribute("aria-pressed", String(selected));
  button.addEventListener("click", onPick);
  return button;
}

function miniWindow(parts) {
  return `<div class="mini">${parts.map((p) => `<i class="mini-${p}"></i>`).join("")}<i class="mini-page"></i></div>`;
}

function renderSetupStep() {
  if (!setup || setup.step === 0) return;
  const name = STEPS[setup.step];
  const body = setup.root.querySelector(".setup-body");
  const hadFocus = body.contains(document.activeElement);
  body.className = "setup-body step-" + name;
  body.innerHTML = "";

  if (name === "layout") {
    body.appendChild(el("h1", "", "Pick a layout"));
    body.appendChild(el("p", "setup-lead", "Where tabs and the address field go. Switch any time with Ctrl+Shift+L."));
    const grid = el("div", "setup-grid");
    for (const layout of LAYOUTS) {
      grid.appendChild(option("layout", state.layout === layout.name,
        `${miniWindow(layout.parts)}<b>${layout.title}</b><span>${layout.detail}</span>`,
        () => send("layout", { name: layout.name })));
    }
    body.appendChild(grid);
  } else if (name === "theme") {
    body.appendChild(el("h1", "", "Pick a theme"));
    body.appendChild(el("p", "setup-lead", "This colours the browser itself. Pages keep their own look."));
    const grid = el("div", "setup-grid themes");
    for (const theme of THEMES) {
      grid.appendChild(option("theme theme-" + theme.name, state.theme === theme.name,
        `<div class="swatch"><i></i><i></i></div><b>${theme.title}</b><span>${theme.detail}</span>`,
        () => send("theme", { name: theme.name })));
    }
    const custom = (state.themes || []).some((t) => t.name === state.theme);
    grid.appendChild(option("theme theme-custom", custom,
      `<div class="swatch"><i></i><i></i></div><b>Custom</b><span>${custom ? state.theme : "Your own colours"}</span>`,
      () => openCustomizer()));
    body.appendChild(grid);
  } else if (name === "import") {
    body.appendChild(el("h1", "", "Bring your history"));
    const sources = (state.setup && state.setup.sources) || [];
    body.appendChild(el("p", "setup-lead", sources.length
      ? "Copy recently visited pages from another browser, so the command bar finds them. Nothing leaves this computer."
      : "No other browser history was found on this computer."));
    const list = el("div", "setup-imports");
    for (const source of sources) {
      const status = setup.imports[source];
      const row = el("div", "setup-import");
      row.appendChild(el("b", "", SOURCES[source] || source));
      const note = el("span", "", status ? status.text : "");
      if (status && status.error) note.classList.add("error");
      row.appendChild(note);
      const button = el("button", "", status && status.done ? "Imported" : "Import");
      button.type = "button";
      button.disabled = Boolean(status && (status.done || status.busy));
      button.addEventListener("click", () => {
        setup.imports[source] = { busy: true, text: "Importing…" };
        renderSetupStep();
        send("import", { from: source });
      });
      row.appendChild(button);
      list.appendChild(row);
    }
    body.appendChild(list);
  } else if (name === "done") {
    body.appendChild(el("h1", "", "You're all set"));
    body.appendChild(el("p", "setup-lead", "A few shortcuts to start with:"));
    const list = el("dl", "setup-shortcuts");
    for (const [keys, what] of SHORTCUTS) {
      list.appendChild(el("dt", "", keys.split("+").map((k) => `<kbd>${k}</kbd>`).join("")));
      list.appendChild(el("dd", "", what));
    }
    body.appendChild(list);
  }

  const dots = setup.root.querySelector(".setup-dots");
  dots.innerHTML = STEPS.slice(1).map((_, i) => `<i class="${i + 1 === setup.step ? "on" : ""}"></i>`).join("");
  setup.root.querySelector(".setup-back").hidden = setup.step === 1;
  setup.root.querySelector(".setup-skip").hidden = name === "done";
  setup.root.querySelector(".setup-next").textContent = name === "done" ? "Start browsing" : "Continue";
  if (hadFocus) {
    const target = body.querySelector(".setup-option.selected") || body.querySelector("button:not(:disabled)");
    if (target) target.focus();
  }
}

function imported(result) {
  if (!setup) return;
  setup.imports[result.from] = result.error
    ? { error: true, text: "Could not read the history: " + result.error }
    : { done: true, text: result.added === 1 ? "Added 1 page" : `Added ${result.added} pages` };
  renderSetupStep();
}

// Called on every state update.
function renderSetup() {
  if (state.setup && !setup) openSetup();
  else if (!state.setup && setup) closeSetup();
  else if (setup) {
    const key = state.layout + "|" + state.theme + "|" + (state.themes || []).length;
    if (key !== setup.key) {
      setup.key = key;
      renderSetupStep();
    }
  }
}
