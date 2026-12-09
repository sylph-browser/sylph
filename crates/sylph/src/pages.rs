//! Internal pages (`sylph://newtab`, `sylph://history`, `sylph://about`) and
//! the error pages Servo shows when a load fails.

use std::collections::HashSet;
use std::net::{ToSocketAddrs, UdpSocket};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use servo::WebViewId;
use servo::resources::{Resource, ResourceReaderMethods};
use sylph_settings::Visit;
use url::Url;

/// The pages served under their own host, such as `sylph://history/`.
pub const PAGES: [&str; 3] = ["newtab", "history", "about"];

/// The title the network error page takes when the site could not be
/// reached, so the browser knows to find out why.
pub const UNREACHABLE_TITLE: &str = "Can't reach this site";

const CSS: &str = include_str!("../ui/pages/pages.css");

/// What internal pages show, kept up to date by the main thread.
#[derive(Default, Serialize)]
pub struct PageData {
    pub history: Vec<Visit>,
    pub search: String,
    pub version: &'static str,
    pub servo: &'static str,
    pub config: String,
}

/// State shared with the protocol handler on the network thread.
#[derive(Default)]
pub struct Shared {
    pub data: Mutex<PageData>,
    /// Webviews whose top-level document is an internal page; they may send
    /// the few commands those pages need.
    internal: Mutex<HashSet<WebViewId>>,
}

impl Shared {
    pub fn set_internal(&self, webview: WebViewId, url: Option<&Url>) {
        let Ok(mut internal) = self.internal.lock() else {
            return;
        };
        if url.is_some_and(is_internal) {
            internal.insert(webview);
        } else {
            internal.remove(&webview);
        }
    }

    pub fn is_internal(&self, webview: Option<&WebViewId>) -> bool {
        let Some(webview) = webview else { return false };
        self.internal
            .lock()
            .is_ok_and(|internal| internal.contains(webview))
    }

    pub fn set_history(&self, history: &[Visit]) {
        if let Ok(mut data) = self.data.lock() {
            data.history = history.to_vec();
        }
    }

    /// The HTML of an internal page, or `None` for an unknown host.
    pub fn render(&self, host: &str) -> Option<Vec<u8>> {
        let template = match host {
            "newtab" => include_str!("../ui/pages/newtab.html"),
            "history" => include_str!("../ui/pages/history.html"),
            "about" => include_str!("../ui/pages/about.html"),
            _ => return None,
        };
        let data = self.data.lock().ok()?;
        let json = serde_json::to_string(&*data).ok()?;
        Some(fill(template, &json).into_bytes())
    }
}

/// Whether `url` is one of the internal pages.
pub fn is_internal(url: &Url) -> bool {
    url.scheme() == "sylph" && url.host_str().is_some_and(|h| PAGES.contains(&h))
}

/// Inlines the shared style sheet and the page data into a template.
fn fill(template: &str, json: &str) -> String {
    // `</` would end the script element early.
    let json = json.replace("</", "<\\/");
    template
        .replace("/*CSS*/", CSS)
        .replace("/*DATA*/null", &json)
}

/// Why a site could not be reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The computer has no route to the internet.
    Offline,
    /// The host name does not resolve.
    NotFound,
    /// The host resolves but did not answer.
    NoAnswer,
}

impl Reach {
    pub fn name(self) -> &'static str {
        match self {
            Reach::Offline => "offline",
            Reach::NotFound => "not-found",
            Reach::NoAnswer => "no-answer",
        }
    }
}

/// Finds out why `host` could not be reached. This blocks on a DNS lookup,
/// so call it off the main thread. The offline check only asks the OS for a
/// route; no packets are sent.
pub fn diagnose(host: &str, port: u16) -> Reach {
    if (host, port)
        .to_socket_addrs()
        .is_ok_and(|mut a| a.next().is_some())
    {
        return Reach::NoAnswer;
    }
    let routable = |bind: &str, to: &str| UdpSocket::bind(bind).and_then(|s| s.connect(to)).is_ok();
    if routable("0.0.0.0:0", "192.0.2.1:9") || routable("[::]:0", "[2001:db8::1]:9") {
        Reach::NotFound
    } else {
        Reach::Offline
    }
}

/// Servo's built-in resources, with sylph's own error pages.
pub struct Resources;

static NET_ERROR: LazyLock<String> =
    LazyLock::new(|| fill(include_str!("../ui/pages/neterror.html"), "null"));
static BAD_CERT: LazyLock<String> =
    LazyLock::new(|| fill(include_str!("../ui/pages/badcert.html"), "null"));
static CRASH: LazyLock<String> =
    LazyLock::new(|| fill(include_str!("../ui/pages/crash.html"), "null"));

impl ResourceReaderMethods for Resources {
    fn read(&self, resource: Resource) -> Vec<u8> {
        match resource {
            Resource::NetErrorHTML => NET_ERROR.as_bytes(),
            Resource::BadCertHTML => BAD_CERT.as_bytes(),
            Resource::CrashHTML => CRASH.as_bytes(),
            Resource::BluetoothBlocklist => {
                &include_bytes!("../resources/servo/gatt_blocklist.txt")[..]
            }
            Resource::DomainList => &include_bytes!("../resources/servo/public_domains.txt")[..],
            Resource::HstsPreloadList => {
                &include_bytes!("../resources/servo/hsts_preload.fstmap")[..]
            }
            Resource::BrokenImageIcon => &include_bytes!("../resources/servo/rippy.png")[..],
            Resource::DirectoryListingHTML => {
                &include_bytes!("../resources/servo/directory-listing.html")[..]
            }
            Resource::AboutMemoryHTML => {
                &include_bytes!("../resources/servo/about-memory.html")[..]
            }
            Resource::DebuggerJS => &include_bytes!("../resources/servo/debugger.js")[..],
            Resource::JsonViewerHTML => &include_bytes!("../resources/servo/json-viewer.html")[..],
        }
        .to_vec()
    }

    fn sandbox_access_files(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn sandbox_access_files_dirs(&self) -> Vec<PathBuf> {
        Vec::new()
    }
}

servo::submit_resource_reader!(&Resources);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_get_their_data() {
        let shared = Shared::default();
        shared.set_history(&[Visit {
            url: "https://a.org/</script>".into(),
            title: "A".into(),
        }]);
        let html = String::from_utf8(shared.render("history").unwrap()).unwrap();
        assert!(html.contains("https://a.org/<\\/script>"));
        assert!(!html.contains("/*CSS*/"));
        assert!(!html.contains("/*DATA*/"));
        assert!(shared.render("settings").is_none());
    }

    #[test]
    fn internal_urls_are_recognised() {
        let is = |s: &str| is_internal(&Url::parse(s).unwrap());
        assert!(is("sylph://newtab/"));
        assert!(is("sylph://history/"));
        assert!(!is("sylph://ui/shell.html"));
        assert!(!is("https://newtab/"));
    }

    #[test]
    fn error_pages_keep_servo_placeholders() {
        assert!(NET_ERROR.contains("${reason}"));
        assert!(BAD_CERT.contains("${reason}") && BAD_CERT.contains("${bytes}"));
        assert!(BAD_CERT.contains("${secret}"));
        assert!(CRASH.contains("${details}"));
    }

    #[test]
    fn local_hosts_resolve() {
        assert_eq!(diagnose("localhost", 9), Reach::NoAnswer);
    }
}
