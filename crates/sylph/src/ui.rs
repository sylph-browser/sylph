use std::fmt::Write as _;
use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};

use servo::WebViewId;
use servo::protocol_handler::{
    DoneChannel, FetchContext, HttpStatus, NetworkError, ProtocolHandler, Request,
    ResourceFetchTiming, Response, ResponseBody,
};
use sylph_layout::{Edge, Frame, Item, Preset, Rect, Toolbars};
use sylph_settings::import::Source;

use crate::pages::{Reach, Shared};
use sylph_settings::{Base, CustomTheme, Settings, Theme, Visit};
use sylph_tabs::{Folder, MAX_PANES, Place, Split, Workspace};
use url::Url;

pub const SHELL_URL: &str = "sylph://ui/shell.html";

const FILES: &[(&str, &str, &[u8])] = &[
    (
        "/shell.html",
        "text/html; charset=utf-8",
        include_bytes!("../ui/shell.html"),
    ),
    (
        "/shell.css",
        "text/css; charset=utf-8",
        include_bytes!("../ui/shell.css"),
    ),
    (
        "/shell.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../ui/shell.js"),
    ),
    (
        "/tabs.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../ui/tabs.js"),
    ),
    (
        "/workspaces.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../ui/workspaces.js"),
    ),
    (
        "/split.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../ui/split.js"),
    ),
    (
        "/command.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../ui/command.js"),
    ),
    (
        "/themes.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../ui/themes.js"),
    ),
    (
        "/setup.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../ui/setup.js"),
    ),
    (
        "/brand/mark.svg",
        "image/svg+xml",
        include_bytes!("../../../assets/brand/mark.svg"),
    ),
    (
        "/brand/wordmark.svg",
        "image/svg+xml",
        include_bytes!("../../../assets/brand/wordmark-plain.svg"),
    ),
    (
        "/brand/wordmark-white.svg",
        "image/svg+xml",
        include_bytes!("../../../assets/brand/wordmark-plain-white.svg"),
    ),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Ready,
    Navigate(String),
    Back,
    Forward,
    Reload,
    ToggleCompact,
    NextPreset,
    FocusPage,
    NewTab,
    CloseTab(u64),
    SelectTab(u64),
    MoveTab {
        id: u64,
        to: Place,
        before: Option<u64>,
    },
    PinTab(u64),
    UnpinTab(u64),
    NewFolder(u64),
    RenameFolder(u64, String),
    SetFolderOpen(u64, bool),
    RemoveFolder(u64),
    NewWorkspace,
    SwitchWorkspace(u64),
    RenameWorkspace(u64, String),
    SetWorkspaceIcon(u64, String),
    SetWorkspaceAccent(u64, String),
    RemoveWorkspace(u64),
    MoveToWorkspace {
        tab: u64,
        workspace: u64,
    },
    Split {
        tab: u64,
        with: u64,
    },
    Unsplit(u64),
    ResizeSplit(u64, Vec<f32>),
    /// A text field in the shell gained or lost focus.
    TextFocus(bool),
    OpenCommandBar {
        new_tab: bool,
    },
    /// Where the command bar is, in CSS pixels, or `None` once it closed.
    OverlayRect(Option<[f64; 4]>),
    /// Opens what was typed in a new tab.
    Open(String),
    /// Switches to the named layout preset.
    SetLayout(Preset),
    SetTheme(Theme),
    /// Saves a custom theme and switches to it.
    SaveTheme(CustomTheme),
    DeleteTheme(String),
    NextTheme,
    /// Imports history from another browser.
    Import(Source),
    /// Ends the first-run setup.
    FinishSetup,
    /// Removes a page from history.
    Forget(String),
    ClearHistory,
    /// Why the page in a tab could not be reached, once that is known.
    Diagnosed {
        tab: u64,
        url: Url,
        reach: Reach,
    },
}

/// `essentials`, `loose` or `folder-<id>`, as the shell writes places.
fn parse_place(text: &str) -> Option<Place> {
    match text {
        "essentials" => Some(Place::Essentials),
        "loose" => Some(Place::Loose),
        _ => text
            .strip_prefix("folder-")?
            .parse()
            .ok()
            .map(Place::Folder),
    }
}

fn is_icon_name(text: &str) -> bool {
    (1..=24).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

fn is_hex_colour(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Comma-separated pane sizes, as the shell writes them while dragging a divider.
fn parse_sizes(text: &str) -> Option<Vec<f32>> {
    let sizes: Vec<f32> = text
        .split(',')
        .map(|s| s.trim().parse().ok())
        .collect::<Option<_>>()?;
    (2..=MAX_PANES).contains(&sizes.len()).then_some(sizes)
}

fn place_json(place: Place) -> String {
    match place {
        Place::Essentials => "\"essentials\"".to_owned(),
        Place::Loose => "\"loose\"".to_owned(),
        Place::Folder(id) => format!("\"folder-{id}\""),
    }
}

impl Command {
    /// The commands internal pages such as `sylph://history` may send.
    pub fn parse_from_page(url: &Url) -> Option<Command> {
        match Command::parse(url)? {
            command @ (Command::Forget(_) | Command::ClearHistory) => Some(command),
            _ => None,
        }
    }

    pub fn parse(url: &Url) -> Option<Command> {
        if url.scheme() != "sylph" || url.host_str() != Some("cmd") {
            return None;
        }
        let query = |key: &str| {
            url.query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        let id = |key: &str| query(key)?.parse::<u64>().ok();
        Some(match url.path() {
            "/ready" => Command::Ready,
            "/navigate" => Command::Navigate(query("to")?),
            "/back" => Command::Back,
            "/forward" => Command::Forward,
            "/reload" => Command::Reload,
            "/compact" => Command::ToggleCompact,
            "/preset" => Command::NextPreset,
            "/focus-page" => Command::FocusPage,
            "/new-tab" => Command::NewTab,
            "/close-tab" => Command::CloseTab(id("id")?),
            "/select-tab" => Command::SelectTab(id("id")?),
            "/move-tab" => Command::MoveTab {
                id: id("id")?,
                to: parse_place(&query("to")?)?,
                before: id("before"),
            },
            "/pin-tab" => Command::PinTab(id("id")?),
            "/unpin-tab" => Command::UnpinTab(id("id")?),
            "/new-folder" => Command::NewFolder(id("tab")?),
            "/rename-folder" => Command::RenameFolder(id("id")?, query("name")?),
            "/open-folder" => Command::SetFolderOpen(id("id")?, query("open")? == "1"),
            "/remove-folder" => Command::RemoveFolder(id("id")?),
            "/new-workspace" => Command::NewWorkspace,
            "/switch-workspace" => Command::SwitchWorkspace(id("id")?),
            "/rename-workspace" => Command::RenameWorkspace(id("id")?, query("name")?),
            "/workspace-icon" => {
                Command::SetWorkspaceIcon(id("id")?, query("icon").filter(|i| is_icon_name(i))?)
            }
            "/workspace-accent" => Command::SetWorkspaceAccent(
                id("id")?,
                query("accent").filter(|a| is_hex_colour(a))?,
            ),
            "/remove-workspace" => Command::RemoveWorkspace(id("id")?),
            "/move-to-workspace" => Command::MoveToWorkspace {
                tab: id("id")?,
                workspace: id("workspace")?,
            },
            "/split" => Command::Split {
                tab: id("id")?,
                with: id("with")?,
            },
            "/unsplit" => Command::Unsplit(id("id")?),
            "/text-focus" => Command::TextFocus(query("on")? == "1"),
            "/open-command-bar" => Command::OpenCommandBar {
                new_tab: query("mode").as_deref() == Some("tab"),
            },
            "/command-bar" | "/overlay" => {
                let number = |key: &str| query(key)?.parse::<f64>().ok().filter(|v| v.is_finite());
                Command::OverlayRect((|| {
                    Some([number("x")?, number("y")?, number("w")?, number("h")?])
                })())
            }
            "/open" => Command::Open(query("to")?),
            "/layout" => Command::SetLayout(Preset::from_name(&query("name")?)?),
            "/theme" => Command::SetTheme(Theme::from_name(&query("name")?)),
            "/save-theme" => Command::SaveTheme(CustomTheme {
                name: query("name")?,
                base: match query("base")?.as_str() {
                    "light" => Base::Light,
                    "dark" => Base::Dark,
                    _ => return None,
                },
                accent: query("accent")?,
                background: query("background")?,
                surface: query("surface")?,
                text: query("text")?,
                radius: query("radius")?.parse().ok()?,
            }),
            "/delete-theme" => Command::DeleteTheme(query("name")?),
            "/next-theme" => Command::NextTheme,
            "/import" => Command::Import(Source::from_name(&query("from")?)?),
            "/finish-setup" => Command::FinishSetup,
            "/forget" => Command::Forget(query("url")?),
            "/clear-history" => Command::ClearHistory,
            "/resize-split" => Command::ResizeSplit(id("id")?, parse_sizes(&query("sizes")?)?),
            _ => return None,
        })
    }
}

/// Serves the shell's files under `sylph://ui/` and turns `sylph://cmd/` requests
/// from the shell into [`Command`]s for the main thread. Commands are only
/// accepted from the shell's own webview, so web pages cannot drive the browser.
pub struct Handler {
    commands: Mutex<Sender<Command>>,
    wake: Box<dyn Fn() + Send + Sync>,
    shell: Arc<OnceLock<WebViewId>>,
    pages: Arc<Shared>,
}

impl Handler {
    pub fn new(
        commands: Sender<Command>,
        shell: Arc<OnceLock<WebViewId>>,
        pages: Arc<Shared>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Handler {
        Handler {
            commands: Mutex::new(commands),
            wake: Box::new(wake),
            shell,
            pages,
        }
    }

    fn command(&self, request: &Request, url: &Url) -> Option<Command> {
        if self.is_from_shell(request) {
            Command::parse(url)
        } else if self.pages.is_internal(request.target_webview_id.as_ref()) {
            Command::parse_from_page(url)
        } else {
            None
        }
    }

    fn is_from_shell(&self, request: &Request) -> bool {
        self.shell.get().is_some() && request.target_webview_id.as_ref() == self.shell.get()
    }
}

impl ProtocolHandler for Handler {
    fn load<'a>(
        &'a self,
        request: &'a mut Request,
        _done_chan: &mut DoneChannel,
        _context: &FetchContext,
    ) -> Pin<Box<dyn Future<Output = Response> + Send + 'a>> {
        let servo_url = request.current_url();
        let url = servo_url.as_url().clone();
        let body = match url.host_str() {
            Some("ui") => FILES
                .iter()
                .find(|(path, _, _)| *path == url.path())
                .map(|(_, mime, bytes)| (*mime, bytes.to_vec())),
            Some("cmd") => self.command(request, &url).map(|command| {
                if let Ok(sender) = self.commands.lock() {
                    let _ = sender.send(command);
                }
                (self.wake)();
                ("text/plain", Vec::new())
            }),
            Some(host) => self
                .pages
                .render(host)
                .map(|html| ("text/html; charset=utf-8", html)),
            _ => None,
        };
        let response = match body {
            Some((mime, bytes)) => {
                let mut response =
                    Response::new(servo_url, ResourceFetchTiming::new(request.timing_type()));
                *response.body.lock() = ResponseBody::Done(bytes);
                if let Ok(value) = http::HeaderValue::from_str(mime) {
                    response.headers.insert(http::header::CONTENT_TYPE, value);
                }
                response.status = HttpStatus::default();
                response
            }
            None => Response::network_error(NetworkError::ResourceLoadError(format!(
                "no such sylph resource: {url}"
            ))),
        };
        Box::pin(std::future::ready(response))
    }

    fn is_fetchable(&self) -> bool {
        true
    }
}

/// Turns what the user typed into the address field into a URL: a full URL,
/// a bare host like `example.org`, or a web search.
pub fn resolve_input(text: &str, settings: &Settings) -> Option<Url> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.eq_ignore_ascii_case("about:sylph") {
        return Url::parse("sylph://about/").ok();
    }
    if let Ok(url) = Url::parse(text)
        && matches!(
            url.scheme(),
            "http" | "https" | "file" | "sylph" | "about" | "data"
        )
    {
        return Some(url);
    }
    let looks_like_host = !text.contains(char::is_whitespace)
        && (text.contains('.') || text.starts_with("localhost"));
    if looks_like_host && let Ok(url) = Url::parse(&format!("https://{text}")) {
        return Some(url);
    }
    Url::parse(&settings.search_url(text)).ok()
}

pub struct TabInfo {
    pub id: u64,
    pub title: String,
    pub favicon: Option<String>,
    pub url: String,
    pub loading: bool,
    pub crashed: bool,
    pub place: Place,
    /// The split the tab is shown in, if any.
    pub split: Option<u64>,
}

pub struct ShellState<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub compact: bool,
    pub crashed: Option<&'a str>,
    /// In display order.
    pub tabs: &'a [TabInfo],
    /// The active workspace's folders.
    pub folders: &'a [Folder],
    pub workspaces: &'a [Workspace],
    pub workspace: u64,
    pub active: u64,
    pub platform: &'static str,
    pub scale: f64,
    pub frame: &'a Frame,
    pub toolbars: &'a Toolbars,
    /// The active tab's split, if it is in one.
    pub split: Option<&'a Split>,
    /// The tabs on screen and where, left to right.
    pub panes: &'a [(u64, Rect)],
    /// In compact mode, the edge whose bars are shown over the page.
    pub peek: Option<Edge>,
    /// The layout preset in use.
    pub layout: Preset,
    /// The theme setting, the saved custom themes, and whether the shell is
    /// drawn dark.
    pub theme: &'a Theme,
    pub themes: &'a [CustomTheme],
    pub dark: bool,
    /// While the first-run setup is open, the browsers history can be imported from.
    pub setup: Option<&'a [Source]>,
}

impl ShellState<'_> {
    /// JSON for `sylph.update(...)` in the shell. Rects are in CSS pixels.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{");
        let _ = write!(
            out,
            "\"url\":{},\"title\":{},\"loading\":{},\"canBack\":{},\"canForward\":{},\"compact\":{},\"crashed\":{},\"platform\":{},\"active\":{},\"tabs\":[",
            quote(self.url),
            quote(self.title),
            self.loading,
            self.can_back,
            self.can_forward,
            self.compact,
            self.crashed.map_or_else(|| "null".to_owned(), quote),
            quote(self.platform),
            self.active,
        );
        for (i, tab) in self.tabs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "{{\"id\":{},\"title\":{},\"url\":{},\"favicon\":{},\"loading\":{},\"crashed\":{},\"place\":{},\"split\":{}}}",
                tab.id,
                quote(&tab.title),
                quote(&tab.url),
                tab.favicon
                    .as_deref()
                    .map_or_else(|| "null".to_owned(), quote),
                tab.loading,
                tab.crashed,
                place_json(tab.place),
                tab.split
                    .map_or_else(|| "null".to_owned(), |id| id.to_string())
            );
        }
        out.push_str("],\"folders\":[");
        for (i, folder) in self.folders.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "{{\"id\":{},\"name\":{},\"open\":{}}}",
                place_json(Place::Folder(folder.id)),
                quote(&folder.name),
                folder.open
            );
        }
        let _ = write!(out, "],\"workspace\":{},\"workspaces\":[", self.workspace);
        for (i, workspace) in self.workspaces.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "{{\"id\":{},\"name\":{},\"icon\":{},\"accent\":{}}}",
                workspace.id,
                quote(&workspace.name),
                quote(&workspace.icon),
                quote(&workspace.accent)
            );
        }
        out.push_str("],\"bars\":[");
        for (i, placed) in self.frame.bars.iter().enumerate() {
            let Some(bar) = self.toolbars.bars.get(placed.index) else {
                continue;
            };
            if i > 0 {
                out.push(',');
            }
            let items: Vec<String> = bar.items.iter().map(|i| quote(item_name(*i))).collect();
            let _ = write!(
                out,
                "{{\"edge\":{},{},\"items\":[{}]}}",
                quote(edge_name(placed.edge)),
                self.rect(placed.rect),
                items.join(",")
            );
        }
        let _ = write!(
            out,
            "],\"content\":{{{}}},\"peek\":{},\"split\":",
            self.rect(self.frame.content),
            self.peek
                .map_or_else(|| "null".to_owned(), |e| quote(edge_name(e)))
        );
        match self.split {
            Some(split) => {
                let sizes: Vec<String> = split.sizes.iter().map(|s| format!("{s:.4}")).collect();
                let _ = write!(
                    out,
                    "{{\"id\":{},\"sizes\":[{}]}}",
                    split.id,
                    sizes.join(",")
                );
            }
            None => out.push_str("null"),
        }
        out.push_str(",\"panes\":[");
        for (i, (tab, rect)) in self.panes.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"id\":{},{}}}", tab, self.rect(*rect));
        }
        let _ = write!(
            out,
            "],\"layout\":{},\"theme\":{},\"dark\":{},\"themes\":[",
            quote(&self.layout.name().to_ascii_lowercase()),
            quote(self.theme.name()),
            self.dark
        );
        for (i, t) in self.themes.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "{{\"name\":{},\"base\":{},\"accent\":{},\"background\":{},\"surface\":{},\"text\":{},\"radius\":{}}}",
                quote(&t.name),
                quote(if t.base == Base::Dark {
                    "dark"
                } else {
                    "light"
                }),
                quote(&t.accent),
                quote(&t.background),
                quote(&t.surface),
                quote(&t.text),
                t.radius
            );
        }
        out.push_str("],\"themeVars\":");
        let custom = match self.theme {
            Theme::Custom(name) => self.themes.iter().find(|t| &t.name == name),
            _ => None,
        };
        match custom {
            Some(theme) => {
                let vars: Vec<String> = theme
                    .variables()
                    .iter()
                    .map(|(k, v)| format!("{}:{}", quote(k), quote(v)))
                    .collect();
                let _ = write!(out, "{{{}}}", vars.join(","));
            }
            None => out.push_str("null"),
        }
        out.push_str(",\"setup\":");
        match self.setup {
            Some(sources) => {
                let names: Vec<String> = sources.iter().map(|s| quote(s.name())).collect();
                let _ = write!(out, "{{\"sources\":[{}]}}", names.join(","));
            }
            None => out.push_str("null"),
        }
        out.push('}');
        out
    }

    fn rect(&self, r: Rect) -> String {
        let s = |v: u32| (v as f64 / self.scale.max(0.01) * 100.0).round() / 100.0;
        format!(
            "\"x\":{},\"y\":{},\"w\":{},\"h\":{}",
            s(r.x),
            s(r.y),
            s(r.width),
            s(r.height)
        )
    }
}

fn edge_name(edge: Edge) -> &'static str {
    match edge {
        Edge::Left => "left",
        Edge::Right => "right",
        Edge::Top => "top",
        Edge::Bottom => "bottom",
    }
}

fn item_name(item: Item) -> &'static str {
    match item {
        Item::WindowControls => "window-controls",
        Item::SidebarToggle => "sidebar-toggle",
        Item::Navigation => "navigation",
        Item::Address => "address",
        Item::Tabs => "tabs",
        Item::Essentials => "essentials",
        Item::Workspaces => "workspaces",
        Item::Extensions => "extensions",
        Item::Downloads => "downloads",
        Item::Spacer => "spacer",
    }
}

/// What `sylph.openCommandBar(...)` gets: whether Enter opens a new tab, the
/// active tab's URL, and visited pages.
pub fn command_bar_json(new_tab: bool, url: &str, history: &[Visit]) -> String {
    let entries: Vec<String> = history
        .iter()
        .map(|v| {
            format!(
                "{{\"url\":{},\"title\":{}}}",
                quote(&v.url),
                quote(&v.title)
            )
        })
        .collect();
    format!(
        "{{\"newTab\":{},\"url\":{},\"history\":[{}]}}",
        new_tab,
        quote(url),
        entries.join(",")
    )
}

pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // U+2028/2029 end a line in JS source, so they must be escaped too.
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sylph_layout::{Metrics, Platform, Preset, arrange};

    fn cmd(s: &str) -> Option<Command> {
        Command::parse(&Url::parse(s).unwrap())
    }

    #[test]
    fn parses_commands() {
        assert_eq!(cmd("sylph://cmd/back"), Some(Command::Back));
        assert_eq!(
            cmd("sylph://cmd/navigate?to=https%3A%2F%2Fexample.org%2F%3Fa%3D1"),
            Some(Command::Navigate("https://example.org/?a=1".into()))
        );
        assert_eq!(cmd("sylph://cmd/navigate"), None);
        assert_eq!(
            cmd("sylph://cmd/close-tab?id=7"),
            Some(Command::CloseTab(7))
        );
        assert_eq!(cmd("sylph://cmd/select-tab?id=x"), None);
        assert_eq!(
            cmd("sylph://cmd/move-tab?id=4&to=folder-2&before=9"),
            Some(Command::MoveTab {
                id: 4,
                to: Place::Folder(2),
                before: Some(9)
            })
        );
        assert_eq!(
            cmd("sylph://cmd/move-tab?id=4&to=essentials"),
            Some(Command::MoveTab {
                id: 4,
                to: Place::Essentials,
                before: None
            })
        );
        assert_eq!(cmd("sylph://cmd/move-tab?id=4&to=folder-x"), None);
        assert_eq!(
            cmd("sylph://cmd/rename-folder?id=2&name=Work%20stuff"),
            Some(Command::RenameFolder(2, "Work stuff".into()))
        );
        assert_eq!(
            cmd("sylph://cmd/open-folder?id=2&open=0"),
            Some(Command::SetFolderOpen(2, false))
        );
        assert_eq!(
            cmd("sylph://cmd/switch-workspace?id=3"),
            Some(Command::SwitchWorkspace(3))
        );
        assert_eq!(
            cmd("sylph://cmd/workspace-icon?id=3&icon=briefcase"),
            Some(Command::SetWorkspaceIcon(3, "briefcase".into()))
        );
        assert_eq!(cmd("sylph://cmd/workspace-icon?id=3&icon=%3Cb%3E"), None);
        assert_eq!(
            cmd("sylph://cmd/workspace-accent?id=3&accent=%230E8A5F"),
            Some(Command::SetWorkspaceAccent(3, "#0E8A5F".into()))
        );
        assert_eq!(
            cmd("sylph://cmd/workspace-accent?id=3&accent=red;x:y"),
            None
        );
        assert_eq!(
            cmd("sylph://cmd/move-to-workspace?id=5&workspace=2"),
            Some(Command::MoveToWorkspace {
                tab: 5,
                workspace: 2
            })
        );
        assert_eq!(
            cmd("sylph://cmd/split?id=1&with=4"),
            Some(Command::Split { tab: 1, with: 4 })
        );
        assert_eq!(cmd("sylph://cmd/unsplit?id=4"), Some(Command::Unsplit(4)));
        assert_eq!(
            cmd("sylph://cmd/text-focus?on=1"),
            Some(Command::TextFocus(true))
        );
        assert_eq!(
            cmd("sylph://cmd/open-command-bar?mode=tab"),
            Some(Command::OpenCommandBar { new_tab: true })
        );
        assert_eq!(
            cmd("sylph://cmd/open-command-bar"),
            Some(Command::OpenCommandBar { new_tab: false })
        );
        assert_eq!(
            cmd("sylph://cmd/command-bar?x=10&y=20.5&w=600&h=48"),
            Some(Command::OverlayRect(Some([10.0, 20.5, 600.0, 48.0])))
        );
        assert_eq!(
            cmd("sylph://cmd/command-bar"),
            Some(Command::OverlayRect(None))
        );
        assert_eq!(
            cmd("sylph://cmd/command-bar?x=1&y=1&w=inf&h=1"),
            Some(Command::OverlayRect(None))
        );
        assert_eq!(
            cmd("sylph://cmd/layout?name=calm"),
            Some(Command::SetLayout(Preset::Calm))
        );
        assert_eq!(cmd("sylph://cmd/layout?name=nope"), None);
        assert_eq!(
            cmd("sylph://cmd/theme?name=dark"),
            Some(Command::SetTheme(Theme::Dark))
        );
        assert_eq!(
            cmd("sylph://cmd/theme?name=Forest"),
            Some(Command::SetTheme(Theme::Custom("Forest".into())))
        );
        assert_eq!(
            cmd(
                "sylph://cmd/save-theme?name=Forest&base=dark&accent=%233ccb94&background=%230f1a16&surface=%2316241f&text=%23e3efe9&radius=8"
            ),
            Some(Command::SaveTheme(CustomTheme {
                name: "Forest".into(),
                base: Base::Dark,
                accent: "#3ccb94".into(),
                background: "#0f1a16".into(),
                surface: "#16241f".into(),
                text: "#e3efe9".into(),
                radius: 8,
            }))
        );
        assert_eq!(
            cmd(
                "sylph://cmd/save-theme?name=x&base=pink&accent=a&background=b&surface=c&text=d&radius=1"
            ),
            None
        );
        assert_eq!(cmd("sylph://cmd/next-theme"), Some(Command::NextTheme));
        assert_eq!(
            cmd("sylph://cmd/import?from=firefox"),
            Some(Command::Import(Source::Firefox))
        );
        assert_eq!(cmd("sylph://cmd/import?from=opera"), None);
        assert_eq!(cmd("sylph://cmd/finish-setup"), Some(Command::FinishSetup));
        assert_eq!(
            cmd("sylph://cmd/forget?url=https%3A%2F%2Fa.org%2F"),
            Some(Command::Forget("https://a.org/".into()))
        );
        let page = |s: &str| Command::parse_from_page(&Url::parse(s).unwrap());
        assert_eq!(
            page("sylph://cmd/clear-history"),
            Some(Command::ClearHistory)
        );
        assert_eq!(page("sylph://cmd/finish-setup"), None);
        assert_eq!(page("sylph://cmd/close-tab?id=1"), None);
        assert_eq!(
            cmd("sylph://cmd/open?to=servo.org"),
            Some(Command::Open("servo.org".into()))
        );
        assert_eq!(
            cmd("sylph://cmd/resize-split?id=2&sizes=0.25,0.75"),
            Some(Command::ResizeSplit(2, vec![0.25, 0.75]))
        );
        assert_eq!(cmd("sylph://cmd/resize-split?id=2&sizes=1"), None);
        assert_eq!(cmd("sylph://cmd/resize-split?id=2&sizes=1,x"), None);
        assert_eq!(cmd("sylph://cmd/resize-split?id=2&sizes=1,1,1,1,1"), None);
        assert_eq!(cmd("sylph://cmd/nope"), None);
        assert_eq!(cmd("sylph://ui/back"), None);
        assert_eq!(cmd("https://cmd/back"), None);
    }

    #[test]
    fn resolves_address_input() {
        let settings = Settings::default();
        let r = |s: &str| resolve_input(s, &settings).map(|u| u.to_string());
        assert_eq!(r("https://servo.org"), Some("https://servo.org/".into()));
        assert_eq!(r("servo.org"), Some("https://servo.org/".into()));
        assert_eq!(r("localhost:8080"), Some("https://localhost:8080/".into()));
        assert_eq!(
            r("rust browser"),
            Some("https://duckduckgo.com/?q=rust+browser".into())
        );
        assert_eq!(r("   "), None);
        assert!(
            r("javascript:alert(1)")
                .unwrap()
                .starts_with("https://duckduckgo.com/")
        );
    }

    #[test]
    fn command_bar_json_lists_history() {
        let json = command_bar_json(
            true,
            "https://a.org/",
            &[Visit {
                url: "https://b.org/".into(),
                title: "B \"b\"".into(),
            }],
        );
        assert_eq!(
            json,
            "{\"newTab\":true,\"url\":\"https://a.org/\",\"history\":[{\"url\":\"https://b.org/\",\"title\":\"B \\\"b\\\"\"}]}"
        );
    }

    #[test]
    fn quotes_json_strings() {
        assert_eq!(quote("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(quote("\u{2028}"), "\"\\u2028\"");
        assert_eq!(quote("\u{1}"), "\"\\u0001\"");
    }

    #[test]
    fn state_json_uses_css_pixels() {
        let toolbars = Preset::Classic.toolbars(Platform::Windows);
        let frame = arrange(
            &toolbars,
            false,
            2560,
            1600,
            &Metrics::default().scaled(2.0),
        );
        let json = ShellState {
            url: "https://servo.org/",
            title: "Servo",
            loading: false,
            can_back: false,
            can_forward: false,
            compact: false,
            crashed: Some("panic"),
            tabs: &[TabInfo {
                id: 3,
                title: "Servo".into(),
                favicon: None,
                url: "https://servo.org/".into(),
                loading: true,
                crashed: false,
                place: Place::Folder(2),
                split: Some(1),
            }],
            folders: &[Folder {
                id: 2,
                name: "Rust \"docs\"".into(),
                open: false,
                workspace: 1,
            }],
            workspaces: &[Workspace {
                id: 1,
                name: "Home".into(),
                icon: "home".into(),
                accent: "#5A5BE0".into(),
            }],
            workspace: 1,
            active: 3,
            platform: "windows",
            scale: 2.0,
            frame: &frame,
            toolbars: &toolbars,
            split: Some(&Split {
                id: 1,
                tabs: vec![3, 4],
                sizes: vec![0.25, 0.75],
            }),
            panes: &[
                (3, Rect::new(0, 80, 400, 200)),
                (4, Rect::new(416, 80, 1200, 200)),
            ],
            peek: Some(Edge::Left),
            layout: Preset::Mirror,
            theme: &Theme::Custom("Mint".into()),
            themes: &[CustomTheme {
                name: "Mint".into(),
                base: Base::Light,
                accent: "#0e8a5f".into(),
                background: "#eef8f3".into(),
                surface: "#ffffff".into(),
                text: "#10241c".into(),
                radius: 12,
            }],
            dark: true,
            setup: Some(&[Source::Chrome, Source::Firefox]),
        }
        .to_json();
        assert!(json.ends_with("\"setup\":{\"sources\":[\"chrome\",\"firefox\"]}}"));
        assert!(json.contains(
            "\"theme\":\"Mint\",\"dark\":true,\"themes\":[{\"name\":\"Mint\",\"base\":\"light\""
        ));
        assert!(json.contains("\"--accent\":\"#0e8a5f\""));
        assert!(json.contains("\"peek\":\"left\",\"split\":"));
        assert!(json.contains("\"crashed\":false,\"place\":\"folder-2\",\"split\":1}],\"folders\":[{\"id\":\"folder-2\",\"name\":\"Rust \\\"docs\\\"\",\"open\":false}]"));
        assert!(json.contains("\"edge\":\"top\",\"x\":0,\"y\":0,\"w\":1280,\"h\":40"));
        assert!(json.contains("\"items\":[\"tabs\",\"window-controls\"]"));
        assert!(json.contains(
            "\"crashed\":\"panic\",\"platform\":\"windows\",\"active\":3,\"tabs\":[{\"id\":3,"
        ));
        assert!(json.contains("\"favicon\":null,\"loading\":true"));
        assert!(json.contains(
            "\"workspace\":1,\"workspaces\":[{\"id\":1,\"name\":\"Home\",\"icon\":\"home\",\"accent\":\"#5A5BE0\"}],\"bars\""
        ));
        assert!(json.contains(
            "\"split\":{\"id\":1,\"sizes\":[0.2500,0.7500]},\"panes\":[{\"id\":3,\"x\":0,\"y\":40,\"w\":200,\"h\":100},{\"id\":4,\"x\":208,\"y\":40,\"w\":600,\"h\":100}],\"layout\""
        ));
    }
}
