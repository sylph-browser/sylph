<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/lockup-white.svg">
    <img alt="sylph" src="assets/brand/lockup.svg" height="88">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/sylph-browser/sylph/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/sylph-browser/sylph/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="Licence: MPL-2.0" src="https://img.shields.io/badge/licence-MPL--2.0-blue"></a>
</p>

sylph is an open-source desktop web browser written in Rust and built to run on the [Servo](https://servo.org) engine. The interface is light and stays out of the way: tabs live in a sidebar or in a top bar, and compact mode hands the whole window to the page.

## What it does today

sylph opens one window with tabs. Each tab is its own Servo webview; background tabs are hidden, so Servo stops animating them, and a tab that crashes shows a crash page with a reload button while the other tabs keep running. Links that open a new window open as a new tab, next to the tab that opened them. The browser interface around it is HTML and CSS, drawn by a second Servo webview and served from an internal `sylph://` scheme, so it can be restyled like a web page.

In the sidebar, tabs can be pinned to the essentials grid at the top or grouped into folders, which open and close and can be renamed. Drag a tab onto the grid, onto a folder or between other tabs to move it; right-click a tab or a folder for the same actions. In a top tab strip, pinned tabs show as icons at the front.

Toolbars sit on any edge of the window and can be combined. Six presets set them up:

| Preset | Arrangement |
| --- | --- |
| Breeze | Tabs on the side, address on top (default) |
| Drift | Everything in the sidebar |
| Classic | Tabs and address across the top |
| Calm | Just the address bar |
| Mirror | Sidebar on the right |
| Layers | Tabs on the left, address on top, extensions and downloads at the bottom |

The address field takes a URL, a bare host such as `servo.org`, or a search, which goes to DuckDuckGo. The first command-line argument is the start page.

| Shortcut | Action |
| --- | --- |
| `Ctrl+L` | Focus the address field (`Esc` goes back to the page) |
| `Ctrl+R`, `F5` | Reload |
| `Alt+Left`, `Alt+Right` | Back, forward |
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close the tab (closing the last one closes the window) |
| `Ctrl+Tab`, `Ctrl+Shift+Tab` | Next, previous tab (also `Ctrl+PageDown`, `Ctrl+PageUp`) |
| `Ctrl+1` to `Ctrl+8`, `Ctrl+9` | Go to that tab, or to the last tab |
| `Ctrl+Shift+L` | Switch to the next preset |
| `Ctrl+Alt+S` | Compact mode: only the bar with the address field stays |
| `Ctrl+Alt+T` | Switch to the next theme |

## Internal pages

| Address | Page |
| --- | --- |
| `sylph://newtab` | New tab: search and recently visited sites |
| `sylph://history` | History, with search and removal of single pages or all of it |
| `sylph://about` (or `about:sylph`) | Version, engine and where settings are kept |

When a page fails to load, sylph shows its own error page and works out whether the computer is offline, the site does not exist or it did not answer.

## Settings

sylph keeps `settings.toml` and `history.json` in `%APPDATA%\sylph` on Windows, `~/Library/Application Support/sylph` on macOS and `$XDG_CONFIG_HOME/sylph` (or `~/.config/sylph`) elsewhere. Set `SYLPH_CONFIG_DIR` to use another folder.

```toml
version = 1
layout = "breeze"   # breeze, drift, classic, calm, mirror or layers
compact = false
theme = "system"    # system, light, dark or the name of a custom theme
search = "https://duckduckgo.com/?q={query}"
setup_done = true     # false shows the first-run setup again

[[themes]]
name = "Forest"
base = "dark"         # light or dark: shadows, and what pages see as prefers-color-scheme
accent = "#3ccb94"
background = "#0f1a16"
surface = "#16241f"
text = "#e3efe9"
radius = 10           # corner radius of panels in pixels, 0 to 24
```

Custom themes are easiest to make in the theme customizer (command bar, "Customize theme"). A theme with a value sylph cannot read is skipped. A workspace with its own colour keeps it as the accent.

A file sylph cannot read is renamed to `settings.toml.bad` and the defaults are used.

The [project board](https://github.com/orgs/sylph-browser/projects/1) tracks what is being worked on.

## Building from source

You need the stable Rust toolchain ([rustup](https://rustup.rs)). CI builds and tests on Windows.

```sh
git clone https://github.com/sylph-browser/sylph
cd sylph
cargo run -p sylph
```

Run the tests and lints the same way CI does:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/sylph` | The browser binary: window, Servo webviews, input routing and the `sylph://` scheme |
| `crates/sylph/ui/pages` | Internal and error pages |
| `crates/sylph/resources/servo` | Servo resource files, copied from servo-default-resources 0.8 so sylph can supply its own error pages |
| `crates/sylph/ui` | The browser interface in HTML, CSS and JavaScript |
| `crates/sylph-layout` | Toolbars, presets and window layout, with unit tests |
| `crates/sylph-settings` | Settings and history files, with unit tests |
| `crates/sylph-tabs` | Tab order: essentials, folders and loose tabs, with unit tests |
| `assets/brand` | Logo, icon and wordmark in SVG, plus PNG and ICO exports |

## Contributing

Read the [contributing guide](https://github.com/sylph-browser/.github/blob/main/CONTRIBUTING.md) and the [code of conduct](https://github.com/sylph-browser/.github/blob/main/CODE_OF_CONDUCT.md) first. To report a security problem, see [SECURITY.md](SECURITY.md).

## Licence

sylph is licensed under the [Mozilla Public License 2.0](LICENSE).
