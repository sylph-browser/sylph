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

On `main`, sylph is the window shell. It opens a native window with [winit](https://github.com/rust-windowing/winit) and draws the browser chrome in software around a plain white page area. The shell has three layouts:

- sidebar on the left, with vertical tabs like Zen or Arc
- sidebar on the right
- a tab strip and toolbar across the top, like Chrome

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+L` | Switch to the next layout |
| `Ctrl+Alt+S` | Toggle compact mode, which hides the sidebar so the page gets the whole window |

Embedding Servo in the page area is in progress on the [`engine-servo`](https://github.com/sylph-browser/sylph/tree/engine-servo) branch. The [project board](https://github.com/orgs/sylph-browser/projects/1) tracks what is being worked on.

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
| `crates/sylph` | The browser binary: window, input and drawing |
| `crates/sylph-layout` | Pure layout code that places the sidebar, toolbar and page for each layout, with unit tests |
| `assets/brand` | Logo, icon and wordmark in SVG, plus PNG and ICO exports |

## Contributing

Read the [contributing guide](https://github.com/sylph-browser/.github/blob/main/CONTRIBUTING.md) and the [code of conduct](https://github.com/sylph-browser/.github/blob/main/CODE_OF_CONDUCT.md) first. To report a security problem, see [SECURITY.md](SECURITY.md).

## Licence

sylph is licensed under the [Mozilla Public License 2.0](LICENSE).
