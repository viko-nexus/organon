//! `linkPreview.get` (trpc/router/link-preview, phase 13 wave 6): a link's title, description, icon
//! and, when asked, its preview image, for the chat's hover cards. The page's content security
//! policy keeps the renderer from loading them itself.
//!
//! Only plain web addresses on the public internet are asked, at every redirect. The addresses a
//! name has are checked where the connection is made, so a name cannot change between the check
//! and the request. A link that has no preview answers an empty one.
//!
//! Goes to the original: input its zod refuses. Nothing a server answers may send a link there: the
//! original looks a name up twice, so it could be led to a private address.

mod page;

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use base64::Engine;
use regex::bytes::Regex;
use reqwest::{Url, header};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use super::{Answer, Ctx};
use crate::trpc::{Call, Output};

/// One budget each for the page with its redirects, the icons, and the image.
const TIMEOUT: Duration = Duration::from_secs(7);
const MAX_REDIRECTS: usize = 5;
const MAX_URL_UNITS: usize = 8192;
const MAX_PAGE_BYTES: usize = 512 * 1024;
const MAX_ICON_BYTES: usize = 256 * 1024;
const MAX_IMAGE_BYTES: usize = 1024 * 1024;
const MAX_IMAGE_SIDE: u64 = 8192;
const MAX_IMAGE_PIXELS: u64 = 16_000_000;
const MAX_LINKED_ICONS: usize = 2;
const MAX_CACHED: usize = 200;
/// Each can hold a 1 MB image as base64, so far fewer are kept.
const MAX_CACHED_WITH_IMAGE: usize = 20;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; Organon-LinkPreview/1.0)";

/// The ports `fetch` refuses, since what listens there is not a web server
/// (<https://fetch.spec.whatwg.org/#port-blocking>).
const BAD_PORTS: [u16; 83] = [
    0, 1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95, 101,
    102, 103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179, 389, 427,
    465, 512, 513, 514, 515, 526, 530, 531, 532, 540, 548, 554, 556, 563, 587, 601, 636, 989, 990,
    993, 995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000, 6566, 6665, 6666, 6667,
    6668, 6669, 6679, 6697, 10080,
];

/// A link the preview will not load, or could not: an expected state.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Unavailable;

type Loaded = Result<Value, Unavailable>;
type Allow = fn(IpAddr) -> bool;

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(matches!(a, 0 | 10 | 127 | 224..)
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && (b == 168 || (b == 0 && matches!(c, 0 | 2))))
        || (a == 198 && (matches!(b, 18 | 19) || (b == 51 && c == 100)))
        || (a == 203 && b == 0 && c == 113))
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let v4 = |high: u16, low: u16| is_public_v4((u32::from(high) << 16 | u32::from(low)).into());
    // Addresses that stand for an IPv4 one: mapped, NAT64 and 6to4.
    if s[..5] == [0; 5] && matches!(s[5], 0 | 0xffff) || s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return v4(s[6], s[7]);
    }
    if s[0] == 0x2002 {
        return v4(s[1], s[2]);
    }
    !(s[0] & 0xff00 == 0xff00
        || s[0] & 0xfe00 == 0xfc00
        || s[0] & 0xffc0 == 0xfe80
        || s[0] & 0xffc0 == 0xfec0
        // Documentation, Teredo, and NAT64 inside one network.
        || (s[0] == 0x2001 && matches!(s[1], 0 | 0x0db8))
        || s[..3] == [0x64, 0xff9b, 1])
}

/// `isPublicAddress`.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

/// `parseWebUrl`.
fn parse_url(raw: &str, base: Option<&Url>) -> Result<Url, Unavailable> {
    let value = crate::js::trim(raw);
    if value.is_empty() || value.encode_utf16().count() > MAX_URL_UNITS {
        return Err(Unavailable);
    }
    Url::options()
        .base_url(base)
        .parse(value)
        .map_err(|_| Unavailable)
}

/// `assertPublicTarget`, but for a name's addresses, which `PublicDns` checks.
fn assert_public(url: &Url, allow: Allow) -> Result<(), Unavailable> {
    let plain = matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none_or(str::is_empty)
        && !url.port().is_some_and(|port| BAD_PORTS.contains(&port));
    let host = url.host_str().unwrap_or_default();
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    let allowed = match host.parse::<IpAddr>() {
        Ok(ip) => allow(ip),
        Err(_) => {
            !(host.is_empty()
                || host == "localhost"
                || host.ends_with(".localhost")
                || host.ends_with(".local"))
        }
    };
    if plain && allowed {
        Ok(())
    } else {
        Err(Unavailable)
    }
}

/// Resolves a name only when every address it has is allowed.
struct PublicDns(Allow);

impl reqwest::dns::Resolve for PublicDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allow = self.0;
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if found.is_empty() || !found.iter().all(|address| allow(address.ip())) {
                return Err("the name has a private address".into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Finds the end of a page's head while the page arrives: a `</head` outside any `<script>`, so
/// that a script's string cannot end it.
#[derive(Default)]
struct HeadEnd {
    from: usize,
    open_scripts: i64,
}

impl HeadEnd {
    /// `page` is everything read so far.
    fn reached(&mut self, page: &[u8]) -> bool {
        static MARKS: LazyLock<Option<Regex>> =
            LazyLock::new(|| Regex::new("(?i-u)</head|<script|</script").ok());
        let Some(marks) = MARKS.as_ref() else {
            return false;
        };
        let start = self.from;
        for mark in marks.find_iter(&page[start..]) {
            self.from = start + mark.end();
            match mark.as_bytes().to_ascii_lowercase().as_slice() {
                b"<script" => self.open_scripts += 1,
                b"</script" => self.open_scripts -= 1,
                _ if self.open_scripts <= 0 => return true,
                _ => {}
            }
        }
        // A mark can be split between two parts of the page.
        let unsure = page.len().saturating_sub("</script".len() - 1);
        self.from = self.from.max(unsure);
        false
    }
}

enum Kind {
    Page,
    Picture { accept: &'static str, limit: usize },
}

struct Resource {
    url: Url,
    media_type: Option<String>,
    bytes: Vec<u8>,
}

/// `imageMediaType`: the type the first bytes show, whatever the server says.
fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if bytes.starts_with(&[0, 0, 1, 0]) {
        Some("image/x-icon")
    } else {
        None
    }
}

/// `imageSize`: width and height from the header of a PNG, JPEG, GIF or WebP.
fn image_size(bytes: &[u8], media_type: &str) -> Option<(u64, u64)> {
    let byte = |at: usize| bytes.get(at).map(|b| u64::from(*b));
    let big = |at: usize| Some(byte(at)? << 8 | byte(at + 1)?);
    let little = |at: usize| Some(byte(at + 1)? << 8 | byte(at)?);
    match media_type {
        "image/png" => Some((big(16)? << 16 | big(18)?, big(20)? << 16 | big(22)?)),
        "image/gif" => Some((little(6)?, little(8)?)),
        "image/webp" => match bytes.get(12..16)? {
            b"VP8 " => Some((little(26)? & 0x3fff, little(28)? & 0x3fff)),
            b"VP8L" => {
                let bits = little(23)? << 16 | little(21)?;
                Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
            }
            b"VP8X" if bytes.len() >= 30 => Some((
                (byte(26)? << 16 | little(24)?) + 1,
                (byte(29)? << 16 | little(27)?) + 1,
            )),
            _ => None,
        },
        "image/jpeg" => {
            let mut at = 2;
            while at + 9 < bytes.len() {
                let marker = byte(at + 1)?;
                if byte(at)? != 0xff {
                    return None;
                }
                if marker == 0xff {
                    at += 1;
                    continue;
                }
                if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                    return Some((big(at + 7)?, big(at + 5)?));
                }
                let length = big(at + 2)?;
                if length < 2 {
                    return None;
                }
                at += 2 + length as usize;
            }
            None
        }
        _ => None,
    }
}

fn data_url(media_type: &str, bytes: &[u8]) -> String {
    let bytes = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{media_type};base64,{bytes}")
}

fn empty() -> Value {
    json!({ "title": null, "description": null, "iconDataUrl": null, "image": null })
}

/// One load per link, shared by everyone who asks meanwhile; the oldest goes first.
#[derive(Default)]
struct Cache {
    loads: HashMap<String, Arc<OnceCell<Loaded>>>,
    order: VecDeque<String>,
}

impl Cache {
    fn load(&mut self, key: &str, limit: usize) -> Arc<OnceCell<Loaded>> {
        if let Some(load) = self.loads.get(key) {
            return load.clone();
        }
        let load = Arc::new(OnceCell::new());
        self.loads.insert(key.to_owned(), load.clone());
        self.order.push_back(key.to_owned());
        if self.loads.len() > limit
            && let Some(oldest) = self.order.pop_front()
        {
            self.loads.remove(&oldest);
        }
        load
    }

    fn forget(&mut self, key: &str, load: &Arc<OnceCell<Loaded>>) {
        if self.loads.get(key).is_some_and(|l| Arc::ptr_eq(l, load)) {
            self.loads.remove(key);
            self.order.retain(|k| k != key);
        }
    }
}

struct Loader {
    client: reqwest::Client,
    allow: Allow,
    timeout: Duration,
    pages: Mutex<Cache>,
    with_images: Mutex<Cache>,
}

impl Loader {
    fn new(allow: Allow, timeout: Duration) -> Option<Self> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(PublicDns(allow)))
            // A proxy would resolve the name itself; Node's `fetch` reads no proxy settings either.
            .no_proxy()
            .build()
            .ok()?;
        Some(Self {
            client,
            allow,
            timeout,
            pages: Mutex::default(),
            with_images: Mutex::default(),
        })
    }

    /// `fetchResource`, without its time limit.
    async fn fetch(&self, start: Url, kind: &Kind) -> Result<Resource, Unavailable> {
        let (accept, limit) = match kind {
            Kind::Page => ("text/html,application/xhtml+xml;q=0.9", MAX_PAGE_BYTES),
            Kind::Picture { accept, limit } => (*accept, *limit),
        };
        let is_page = matches!(kind, Kind::Page);
        let mut url = start;
        for _ in 0..=MAX_REDIRECTS {
            assert_public(&url, self.allow)?;
            let request = self.client.get(url.clone()).header(header::ACCEPT, accept);
            let mut response = request.send().await.map_err(|_| Unavailable)?;
            let text = |name: header::HeaderName| {
                let value = response.headers().get(name)?;
                Some(String::from_utf8_lossy(value.as_bytes()).into_owned())
            };
            if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                url = parse_url(&text(header::LOCATION).unwrap_or_default(), Some(&url))?;
                continue;
            }
            let too_large = !is_page && response.content_length() > Some(limit as u64);
            if !response.status().is_success() || too_large {
                return Err(Unavailable);
            }
            // The client undid gzip, the only one it asks for, and took the header away. The limits
            // below count what comes out.
            if text(header::CONTENT_ENCODING).is_some_and(|v| !v.eq_ignore_ascii_case("identity")) {
                return Err(Unavailable);
            }
            let media_type = text(header::CONTENT_TYPE).map(|value| {
                let media_type = value.split(';').next().unwrap_or_default();
                crate::js::trim(media_type).to_ascii_lowercase()
            });
            let mut bytes = Vec::new();
            let mut head = HeadEnd::default();
            while let Some(part) = response.chunk().await.map_err(|_| Unavailable)? {
                if bytes.len() + part.len() > limit {
                    if !is_page {
                        return Err(Unavailable);
                    }
                    bytes.extend_from_slice(&part[..limit - bytes.len()]);
                    break;
                }
                bytes.extend_from_slice(&part);
                // The preview is in the head: the rest of the page is never needed.
                if is_page && head.reached(&bytes) {
                    break;
                }
            }
            return Ok(Resource {
                url,
                media_type,
                bytes,
            });
        }
        Err(Unavailable)
    }

    async fn in_time<T>(
        &self,
        work: impl Future<Output = Result<T, Unavailable>>,
    ) -> Result<T, Unavailable> {
        let done = tokio::time::timeout(self.timeout, work).await;
        done.unwrap_or(Err(Unavailable))
    }

    async fn icon(&self, html: &str, page: &Url) -> Result<Option<String>, Unavailable> {
        let mut hrefs = page::icon_hrefs(html);
        hrefs.truncate(MAX_LINKED_ICONS);
        hrefs.push("/favicon.ico".into());
        let mut tried = Vec::new();
        let kind = Kind::Picture {
            accept: "image/*,*/*;q=0.1",
            limit: MAX_ICON_BYTES,
        };
        for href in hrefs {
            let Ok(url) = parse_url(&href, Some(page)) else {
                continue;
            };
            if tried.contains(&url) {
                continue;
            }
            tried.push(url.clone());
            if let Ok(icon) = self.fetch(url, &kind).await
                && let Some(media_type) = image_type(&icon.bytes)
            {
                return Ok(Some(data_url(media_type, &icon.bytes)));
            }
        }
        Ok(None)
    }

    async fn image(&self, href: Option<String>, page: &Url) -> Result<Option<Value>, Unavailable> {
        let Some(href) = href else {
            return Ok(None);
        };
        let kind = Kind::Picture {
            accept: "image/*",
            limit: MAX_IMAGE_BYTES,
        };
        let image = self.fetch(parse_url(&href, Some(page))?, &kind).await?;
        Ok((|| {
            let media_type = image_type(&image.bytes)?;
            let (width, height) = image_size(&image.bytes, media_type)?;
            let side = 1..=MAX_IMAGE_SIDE;
            let fits = side.contains(&width) && side.contains(&height);
            (fits && width * height <= MAX_IMAGE_PIXELS).then(|| {
                let data = data_url(media_type, &image.bytes);
                json!({ "width": width, "height": height, "dataUrl": data })
            })
        })())
    }

    async fn preview(&self, link: &str, with_image: bool) -> Loaded {
        let found = self
            .in_time(self.fetch(parse_url(link, None)?, &Kind::Page))
            .await?;
        let html_types = ["", "text/html", "application/xhtml+xml"];
        if !html_types.contains(&found.media_type.as_deref().unwrap_or_default()) {
            return Ok(empty());
        }
        let bytes = found.bytes.strip_prefix(b"\xef\xbb\xbf");
        let html = String::from_utf8_lossy(bytes.unwrap_or(&found.bytes));
        let image = with_image.then(|| page::image_href(&html)).flatten();
        let (icon, image) = tokio::join!(
            self.in_time(self.icon(&html, &found.url)),
            self.in_time(self.image(image, &found.url)),
        );
        Ok(json!({
            "title": page::title(&html),
            "description": page::description(&html),
            // Neither of these takes the rest of the preview with it when it fails.
            "iconDataUrl": icon.unwrap_or_default(),
            "image": image.unwrap_or_default(),
        }))
    }

    async fn load(&self, url: &str, with_image: bool) -> Loaded {
        let key = crate::js::trim(url);
        let (cache, limit) = if with_image {
            (&self.with_images, MAX_CACHED_WITH_IMAGE)
        } else {
            (&self.pages, MAX_CACHED)
        };
        let open = || {
            cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        let load = open().load(key, limit);
        let loaded = load.get_or_init(|| self.preview(key, with_image)).await;
        if loaded.is_err() {
            open().forget(key, &load);
        }
        loaded.clone()
    }
}

pub async fn get(_: Ctx, call: Call) -> Answer {
    static LOADER: LazyLock<Option<Loader>> = LazyLock::new(|| Loader::new(is_public, TIMEOUT));
    let (Some(input), Some(loader)) = (super::input::object(&call), LOADER.as_ref()) else {
        return Answer::Original;
    };
    let Some(url) = input.get("url").and_then(Value::as_str) else {
        return Answer::Original;
    };
    let with_image = match input.get("image") {
        None => false,
        Some(Value::Bool(image)) => *image,
        Some(_) => return Answer::Original,
    };
    let preview = loader.load(url, with_image).await;
    Answer::Value(Output::json(preview.unwrap_or_else(|_| empty())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{StatusCode, Uri};
    use axum::response::{IntoResponse, Response};
    use axum::routing::any;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    /// `<title>Zip</title>`, gzipped.
    const ZIPPED: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\xff\xb3\x29\xc9\x2c\xc9\x49\xb5\x8b\xca\x2c\xb0\xd1\x87\x30\x01\xb3\xae\x70\xeb\x12\x00\x00\x00";

    fn this_mac(ip: IpAddr) -> bool {
        ip == IpAddr::V4(Ipv4Addr::LOCALHOST)
    }

    type Asked = Arc<Mutex<Vec<String>>>;

    /// A web server on this Mac that keeps the paths it was asked for.
    async fn server(answer: fn(&str, usize) -> Response) -> std::io::Result<(String, Asked)> {
        let asked = Asked::default();
        let seen = asked.clone();
        let app = axum::Router::new().fallback(any(move |uri: Uri| async move {
            let path = uri.path().to_owned();
            let times = seen.lock().map_or(0, |mut seen| {
                seen.push(path.clone());
                seen.iter().filter(|p| **p == path).count()
            });
            answer(&path, times)
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}", listener.local_addr()?);
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok((base, asked))
    }

    fn html(body: impl Into<String>) -> Response {
        axum::response::Html(body.into()).into_response()
    }

    fn png() -> Vec<u8> {
        let png = base64::engine::general_purpose::STANDARD.decode(PNG);
        png.unwrap_or_default()
    }

    fn redirect(to: &str) -> Response {
        (StatusCode::FOUND, [("location", to.to_owned())]).into_response()
    }

    fn loader() -> Loader {
        Loader::new(this_mac, Duration::from_secs(5)).unwrap_or_else(|| panic!("no client"))
    }

    fn paths(asked: &Asked) -> Vec<String> {
        asked.lock().map(|a| a.clone()).unwrap_or_default()
    }

    #[tokio::test]
    async fn a_page_gives_its_title_icon_and_the_image_when_asked() -> std::io::Result<()> {
        let (base, asked) = server(|path, _| match path {
            "/start" => redirect("/docs/guide"),
            "/docs/guide" => html(
                r#"<head><script>var s = "</head>";</script><title>Guide</title><meta name="description" content="How to start"><link rel="icon" href="icon.png"><meta property="og:image" content="/card.png"></head>"#,
            ),
            // Not a picture, whatever it says: the next one is tried.
            "/docs/icon.png" => ([("content-type", "image/png")], "<svg/>").into_response(),
            "/favicon.ico" | "/card.png" => png().into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        })
        .await?;
        let loader = loader();
        let picture = format!("data:image/png;base64,{PNG}");
        let mut expected = json!({
            "title": "Guide", "description": "How to start", "iconDataUrl": picture, "image": null,
        });
        let link = format!(" {base}/start ");
        assert_eq!(loader.load(&link, false).await, Ok(expected.clone()));
        assert_eq!(
            paths(&asked),
            ["/start", "/docs/guide", "/docs/icon.png", "/favicon.ico"]
        );
        // Kept: no new request.
        assert_eq!(loader.load(link.trim(), false).await, Ok(expected.clone()));
        assert_eq!(paths(&asked).len(), 4);
        expected["image"] = json!({ "width": 1, "height": 1, "dataUrl": picture });
        assert_eq!(loader.load(&link, true).await, Ok(expected));
        Ok(())
    }

    #[tokio::test]
    async fn a_redirect_to_a_private_address_is_not_followed() -> std::io::Result<()> {
        let (base, asked) = server(|path, _| match path {
            "/private" => redirect("http://10.0.0.7/admin"),
            "/name" => redirect("http://localhost/admin"),
            "/login" => redirect("https://user:secret@example.com/"),
            "/file" => redirect("file:///etc/passwd"),
            "/nowhere" => StatusCode::FOUND.into_response(),
            path => redirect(&format!("{path}x")),
        })
        .await?;
        let loader = loader();
        for path in ["/private", "/name", "/login", "/file", "/nowhere"] {
            let loaded = loader.load(&format!("{base}{path}"), false).await;
            assert_eq!(loaded, Err(Unavailable), "{path}");
        }
        assert_eq!(paths(&asked).len(), 5);
        // Six requests, then no more redirects.
        let endless = loader.load(&format!("{base}/a"), false).await;
        assert_eq!(endless, Err(Unavailable));
        assert_eq!(paths(&asked).len(), 11);
        Ok(())
    }

    #[tokio::test]
    async fn a_failure_is_tried_again_and_a_load_is_shared() -> std::io::Result<()> {
        let (base, asked) = server(|path, times| match (path, times) {
            ("/page", 1) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
            ("/page", _) => html("<title>Back</title>"),
            ("/pdf", _) => ([("content-type", "application/pdf")], "%PDF-1.7").into_response(),
            ("/zip", _) => (
                [("content-encoding", "gzip"), ("content-type", "text/html")],
                ZIPPED,
            )
                .into_response(),
            ("/broken-zip", _) => ([("content-encoding", "gzip")], "x").into_response(),
            ("/br", _) => ([("content-encoding", "br")], "x").into_response(),
            ("/long", _) => html(format!("<title>Long</title>{}", " ".repeat(2 << 20))),
            ("/big", _) => html(r#"<title>Big icon</title><link rel="icon" href="/huge.png">"#),
            ("/huge.png", _) => [png(), vec![0; MAX_ICON_BYTES]].concat().into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        })
        .await?;
        let loader = loader();
        let page = format!("{base}/page");
        assert_eq!(loader.load(&page, false).await, Err(Unavailable));
        let (first, second) = tokio::join!(loader.load(&page, false), loader.load(&page, false));
        assert_eq!(first, second);
        assert_eq!(first.unwrap_or_default()["title"], "Back");
        assert_eq!(paths(&asked).iter().filter(|p| *p == "/page").count(), 2);
        let load = |path: &str| {
            let link = format!("{base}{path}");
            let loader = &loader;
            async move { loader.load(&link, false).await }
        };
        assert_eq!(load("/pdf").await, Ok(empty()));
        assert_eq!(load("/zip").await.unwrap_or_default()["title"], "Zip");
        assert_eq!(load("/broken-zip").await, Err(Unavailable));
        assert_eq!(load("/br").await, Err(Unavailable));
        assert_eq!(load("/long").await.unwrap_or_default()["title"], "Long");
        let big = load("/big").await.unwrap_or_default();
        assert_eq!(big["title"], "Big icon");
        assert_eq!(big["iconDataUrl"], Value::Null);
        Ok(())
    }

    #[tokio::test]
    async fn a_page_that_hangs_runs_out_of_time() -> std::io::Result<()> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let link = format!("http://{}/", listener.local_addr()?);
        let Some(loader) = Loader::new(this_mac, Duration::from_millis(20)) else {
            panic!("no client");
        };
        assert_eq!(loader.load(&link, false).await, Err(Unavailable));
        Ok(())
    }

    #[test]
    fn only_public_addresses_are_asked() {
        let refused = [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.1",
            "100.64.0.1",
            "169.254.169.254",
            "172.20.1.1",
            "192.168.1.1",
            "192.0.2.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.9",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::127.0.0.1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "2001:db8::1",
            "2001::1",
            "64:ff9b::192.168.1.1",
            "64:ff9b:1::8.8.8.8",
            "2002:c0a8:101::1",
        ];
        let public = |ip: &str| ip.parse().is_ok_and(is_public);
        for ip in refused {
            assert!(!public(ip), "{ip}");
        }
        for ip in [
            "8.8.8.8",
            "172.32.0.1",
            "198.51.101.1",
            "2606:4700:4700::1111",
            "::ffff:8.8.8.8",
            "64:ff9b::8.8.8.8",
            "2002:808:808::1",
        ] {
            assert!(public(ip), "{ip}");
        }
        let allowed =
            |link: &str| parse_url(link, None).is_ok_and(|u| assert_public(&u, is_public).is_ok());
        for link in [
            "file:///tmp/page.html",
            "ftp://example.com/a",
            "https://user:secret@example.com/",
            "https://user@example.com/",
            "http://localhost:3000/",
            "http://LOCALHOST./",
            "http://app.localhost/",
            "http://printer.local/",
            "http://127.0.0.1:8080/",
            "http://0x7f.0.0.1/",
            "http://2130706433/",
            "http://127.0.0.1./",
            "http://[::1]:3000/",
            "http://[::ffff:127.0.0.1]/",
            "http://[fd00::1]/",
            "http://example.com:25/",
            "https://example.com:6667/",
            "",
            "docs/guide",
        ] {
            assert!(!allowed(link), "{link}");
        }
        assert!(allowed("https://8.8.8.8/"));
        assert!(allowed("https://Example.com./docs"));
    }

    #[tokio::test]
    async fn a_name_with_a_private_address_is_not_reached() {
        use reqwest::dns::Resolve;
        use std::str::FromStr;
        let Ok(name) = reqwest::dns::Name::from_str("localhost") else {
            panic!("a name");
        };
        assert!(PublicDns(is_public).resolve(name).await.is_err());
    }

    #[test]
    fn the_head_ends_outside_a_script_even_when_it_arrives_in_pieces() {
        let page = b"<head><SCRIPT>'</head>'</Script><title>x</title></HEAD><body>";
        let end = page.len() - "<body>".len();
        for size in [1, 3, 7, 64] {
            let mut head = HeadEnd::default();
            let mut read = 0;
            while read < page.len() && !head.reached(&page[..read]) {
                read = (read + size).min(page.len());
            }
            // Found once its mark is in, which is before the closing bracket.
            assert!(
                (end - 1..=end - 1 + size).contains(&read) || size == 64,
                "{size}: {read}"
            );
        }
    }

    #[test]
    fn sizes_are_read_from_each_kind_of_picture() {
        assert_eq!(image_size(&png(), "image/png"), Some((1, 1)));
        assert_eq!(
            image_size(b"GIF89a\x02\x01\x03\x00", "image/gif"),
            Some((258, 3))
        );
        let jpeg = b"\xff\xd8\xff\xe0\x00\x04ab\xff\xff\xc0\x00\x11\x08\x00\x05\x01\x00xyz";
        assert_eq!(image_size(jpeg, "image/jpeg"), Some((256, 5)));
        assert_eq!(
            image_size(b"\xff\xd8\xff\xe0\x00\x01abcdefgh", "image/jpeg"),
            None
        );
        let webp = |chunk: &[u8], at: usize, tail: &[u8]| {
            let mut bytes = [b"RIFF____WEBP", chunk].concat();
            bytes.resize(at, 0);
            bytes.extend_from_slice(tail);
            bytes
        };
        let lossy = webp(b"VP8 ", 26, &[0x10, 0x40, 0x20, 0x00]);
        assert_eq!(image_size(&lossy, "image/webp"), Some((16, 32)));
        let lossless = webp(b"VP8L", 21, &[0x0f, 0xc0, 0x07, 0x00]);
        assert_eq!(image_size(&lossless, "image/webp"), Some((16, 32)));
        let extended = webp(b"VP8X", 24, &[0x0f, 0, 0, 0x1f, 0, 0]);
        assert_eq!(image_size(&extended, "image/webp"), Some((16, 32)));
        assert_eq!(image_size(b"GIF", "image/gif"), None);
    }
}
