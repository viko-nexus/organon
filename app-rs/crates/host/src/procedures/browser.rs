//! `browser.*` (phase 13, 7-6a): the CLI's browser commands, sent to the desktop's browser
//! bridge as host-service's `BrowserBridgeClient` sends them. Answered only with
//! `ORGANON_NEXT_BROWSER=1`. Input zod would refuse goes to the original, which refuses it the
//! same way.

use std::sync::LazyLock;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use rusqlite::OptionalExtension;
use serde_json::{Map, Value, json};

use super::panes::DesktopBridge;
use super::{Answer, Ctx, input, read_db};
use crate::js;
use crate::trpc::{Call, Output, procedure_error};

const PATHS: [&str; 13] = [
    "browser.extensions.list",
    "browser.extensions.install",
    "browser.extensions.remove",
    "browser.extensions.setPinned",
    "browser.list",
    "browser.open",
    "browser.navigate",
    "browser.reload",
    "browser.screenshot",
    "browser.eval",
    "browser.console",
    "browser.importSources",
    "browser.importCookies",
];

/// The queries among them; the rest are mutations.
pub(super) const QUERIES: [&str; 4] = [
    "browser.extensions.list",
    "browser.list",
    "browser.console",
    "browser.importSources",
];

/// What `encodeURIComponent` leaves as it is.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

pub(super) fn answers(path: &str, ctx: &Ctx) -> bool {
    ctx.next_browser && PATHS.contains(&path)
}

pub(super) fn is_mutation(path: &str) -> bool {
    PATHS.contains(&path) && !QUERIES.contains(&path)
}

/// A `TRPCError` the original throws.
struct Refused(&'static str, String);

/// One bridge call: method, path and JSON body.
struct Request(&'static str, String, Option<Value>);

pub(crate) fn encode(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}

fn string(input: &Map<String, Value>, key: &str) -> Result<String, ()> {
    match input.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        _ => Err(()),
    }
}

/// `z.string().regex(/^[a-p]{32}$/)`.
fn extension_id(input: &Map<String, Value>) -> Result<String, ()> {
    string(input, "extensionId")
        .ok()
        .filter(|id| id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b)))
        .ok_or(())
}

fn bool_or(input: &Map<String, Value>, key: &str, default: bool) -> Result<bool, ()> {
    match input.get(key) {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        _ => Err(()),
    }
}

/// The bridge call for `name`, or `Err` when zod would refuse the input.
fn request(name: &str, input: &Map<String, Value>) -> Result<Request, ()> {
    let workspace = || string(input, "workspaceId");
    let pane = || string(input, "paneId").map(|p| format!("/panes/{}", encode(&p)));
    Ok(match name {
        "extensions.list" => Request("GET", "/extensions".into(), None),
        "extensions.install" => Request(
            "POST",
            "/extensions/install".into(),
            Some(json!({ "extensionId": extension_id(input)? })),
        ),
        "extensions.remove" => Request(
            "POST",
            "/extensions/remove".into(),
            Some(json!({ "extensionId": extension_id(input)? })),
        ),
        "extensions.setPinned" => {
            let id = extension_id(input)?;
            let Some(Value::Bool(pinned)) = input.get("pinned") else {
                return Err(());
            };
            Request(
                "POST",
                "/extensions/pin".into(),
                Some(json!({ "extensionId": id, "pinned": pinned })),
            )
        }
        "list" => Request(
            "GET",
            format!("/panes?workspaceId={}", encode(&workspace()?)),
            None,
        ),
        "navigate" => {
            let (workspace, pane) = (workspace()?, pane()?);
            let url = string(input, "url")?;
            Request(
                "POST",
                format!("{pane}/navigate"),
                Some(json!({ "workspaceId": workspace, "url": url })),
            )
        }
        "reload" => {
            let (workspace, pane) = (workspace()?, pane()?);
            let hard = bool_or(input, "hard", false)?;
            Request(
                "POST",
                format!("{pane}/reload"),
                Some(json!({ "workspaceId": workspace, "hard": hard })),
            )
        }
        "screenshot" => {
            let (workspace, pane) = (workspace()?, pane()?);
            Request(
                "POST",
                format!("{pane}/screenshot"),
                Some(json!({ "workspaceId": workspace })),
            )
        }
        "eval" => {
            let (workspace, pane) = (workspace()?, pane()?);
            let code = string(input, "code")?;
            // `z.string().max(1_000_000)`, in UTF-16 units as JavaScript counts them.
            if code.encode_utf16().count() > 1_000_000 {
                return Err(());
            }
            Request(
                "POST",
                format!("{pane}/eval"),
                Some(json!({ "workspaceId": workspace, "code": code })),
            )
        }
        "console" => {
            let (workspace, pane) = (workspace()?, pane()?);
            Request(
                "GET",
                format!("{pane}/console?workspaceId={}", encode(&workspace)),
                None,
            )
        }
        "importSources" => Request("GET", "/import-sources".into(), None),
        "importCookies" => {
            let (workspace, pane) = (workspace()?, pane()?);
            let source = string(input, "sourceId")?;
            Request(
                "POST",
                format!("{pane}/import-cookies"),
                Some(json!({ "workspaceId": workspace, "sourceId": source })),
            )
        }
        _ => return Err(()),
    })
}

/// `browser.open`'s input with zod's defaults, before the workspace's project is added.
fn open_input(input: &Map<String, Value>) -> Result<Map<String, Value>, ()> {
    let target = match input.get("target") {
        None => "current-tab".to_owned(),
        Some(Value::String(t)) if t == "current-tab" || t == "new-tab" => t.clone(),
        _ => return Err(()),
    };
    let mut body = Map::new();
    body.insert("workspaceId".into(), json!(string(input, "workspaceId")?));
    body.insert("url".into(), json!(string(input, "url")?));
    body.insert("target".into(), json!(target));
    body.insert("show".into(), json!(bool_or(input, "show", false)?));
    Ok(body)
}

pub(super) async fn run(ctx: Ctx, call: Call) -> Answer {
    let path = call.path.clone();
    let name = path.strip_prefix("browser.").unwrap_or_default();
    // The ones without an input read none, whatever is sent.
    let input = match name {
        "extensions.list" | "importSources" => Map::new(),
        _ => match input::object(&call) {
            Some(input) => input,
            None => return Answer::Original,
        },
    };
    let request = match name {
        "open" => open_input(&input).map(|body| Request("POST", "/open".into(), Some(body.into()))),
        _ => request(name, &input),
    };
    let Ok(request) = request else {
        return Answer::Original;
    };
    let answer = async {
        let bridge = ctx.desktop_bridge.clone().ok_or_else(|| {
            Refused(
                "PRECONDITION_FAILED",
                "This host has no browser panes (no desktop app is attached to it).".into(),
            )
        })?;
        let request = match request {
            Request(method, path, Some(mut body)) if name == "open" => {
                let project = project_of(&ctx, &body["workspaceId"]).await?;
                body["projectId"] = project;
                Request(method, path, Some(body))
            }
            request => request,
        };
        send(&bridge, request).await
    };
    match answer.await {
        Ok(value) => Answer::Value(Output::json(value)),
        Err(Refused(code, message)) => {
            let (shape, meta) = procedure_error(code, &message, &path);
            Answer::Error(shape, meta)
        }
    }
}

/// `getLocalWorkspace(...).projectId`, refused as the original refuses a missing workspace.
async fn project_of(ctx: &Ctx, workspace: &Value) -> Result<Value, Refused> {
    let id = workspace.as_str().unwrap_or_default().to_owned();
    let row = read_db(ctx, move |c| {
        c.query_row(
            "select project_id from workspaces where id = ?1",
            [id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
    })
    .await
    .ok_or_else(|| {
        Refused(
            "INTERNAL_SERVER_ERROR",
            "the host database is not readable".into(),
        )
    })?;
    match row {
        Some(project) => Ok(json!(project)),
        None => Err(Refused("NOT_FOUND", "Workspace not found".into())),
    }
}

/// `bridgeFetch`: the status and the JSON body, `{}` for one that does not parse. `Err` is the
/// message of a bridge that did not answer, after `unreachable`.
async fn fetch(
    bridge: &DesktopBridge,
    Request(method, path, body): Request,
    unreachable: &str,
) -> Result<(u16, Value), Refused> {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap_or_default()
    });
    let url = format!("{}{path}", bridge.url);
    let mut request = match method {
        "GET" => CLIENT.get(url),
        _ => CLIENT.post(url),
    }
    .bearer_auth(&bridge.secret);
    if let Some(body) = body {
        request = request
            .header("content-type", "application/json")
            .body(body.to_string());
    }
    let response = request
        .send()
        .await
        // undici's own message; the error itself would name the bridge's URL.
        .map_err(|_| {
            Refused(
                "INTERNAL_SERVER_ERROR",
                format!("{unreachable} unreachable: fetch failed"),
            )
        })?;
    let status = response.status().as_u16();
    let body: Value = response
        .bytes()
        .await
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| Value::Object(Map::new()));
    Ok((status, body))
}

/// `BrowserBridgeClient.request`, with `bridgeFetch`'s errors.
async fn send(bridge: &DesktopBridge, request: Request) -> Result<Value, Refused> {
    let (status, body) = fetch(bridge, request, "Browser bridge").await?;
    if (200..300).contains(&status) {
        return Ok(body);
    }
    let code = match status {
        403 => "FORBIDDEN",
        404 | 504 => "NOT_FOUND",
        408 => "TIMEOUT",
        503 => "PRECONDITION_FAILED",
        _ => "BAD_REQUEST",
    };
    let detail = body["error"].as_str().map(str::to_owned);
    Err(Refused(
        code,
        detail.unwrap_or_else(|| format!("Browser bridge error ({status})")),
    ))
}

/// `desktopNotificationSchema`'s output: the title trimmed, `sound` false by default, other
/// keys dropped. `None` for input zod refuses.
fn notification(input: &Map<String, Value>) -> Option<Value> {
    let utf16 = |text: &str| text.encode_utf16().count();
    let title = js::trim(input.get("title")?.as_str()?);
    if !(1..=200).contains(&utf16(title)) {
        return None;
    }
    let mut out = Map::new();
    out.insert("title".into(), json!(title));
    match input.get("body") {
        None => {}
        Some(Value::String(body)) if utf16(body) <= 2000 => {
            out.insert("body".into(), json!(body));
        }
        Some(_) => return None,
    }
    let sound = match input.get("sound") {
        None => false,
        Some(sound) => sound.as_bool()?,
    };
    out.insert("sound".into(), json!(sound));
    match input.get("target") {
        None => {}
        Some(Value::Object(target)) => {
            let id = |key: &str| {
                target
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
            };
            out.insert(
                "target".into(),
                json!({"workspaceId": id("workspaceId")?, "terminalId": id("terminalId")?}),
            );
        }
        Some(_) => return None,
    }
    Some(Value::Object(out))
}

/// `notifications.show` (`showDesktopNotification`): a notification from
/// `organon notifications show`, shown by the desktop's `/notify`.
pub(super) async fn notify(ctx: Ctx, call: Call) -> Answer {
    let Some(body) = input::object(&call).as_ref().and_then(notification) else {
        return Answer::Original;
    };
    let shown = async {
        let bridge = ctx.desktop_bridge.as_ref().ok_or_else(|| {
            Refused(
                "PRECONDITION_FAILED",
                "No desktop app is attached to this host, so there is nowhere to show a notification.".into(),
            )
        })?;
        let request = Request("POST", "/notify".into(), Some(body));
        let (status, body) = fetch(bridge, request, "Desktop app").await?;
        if (200..300).contains(&status) {
            return Ok(body);
        }
        let detail = body["error"].as_str().map(str::to_owned);
        Err(match (status, detail) {
            (404, None) => Refused(
                "PRECONDITION_FAILED",
                "The desktop app on this host is too old to show CLI notifications. Update it and try again.".into(),
            ),
            (400, detail) => Refused(
                "BAD_REQUEST",
                detail.unwrap_or_else(|| "Desktop app error (400)".into()),
            ),
            (status, detail) => Refused(
                "INTERNAL_SERVER_ERROR",
                detail.unwrap_or_else(|| format!("Desktop app error ({status})")),
            ),
        })
    };
    match shown.await {
        Ok(value) => Answer::Value(Output::json(value)),
        Err(Refused(code, message)) => {
            let (shape, meta) = procedure_error(code, &message, &call.path);
            Answer::Error(shape, meta)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_read_as_zod_reads_them() {
        let map = |v: Value| v.as_object().cloned().unwrap();
        let Request(method, path, body) =
            request("console", &map(json!({"workspaceId":"w 1","paneId":"p/1"}))).unwrap();
        assert_eq!(
            (method, path.as_str(), body),
            ("GET", "/panes/p%2F1/console?workspaceId=w%201", None)
        );
        let Request(_, _, body) =
            request("reload", &map(json!({"workspaceId":"w","paneId":"p"}))).unwrap();
        assert_eq!(body, Some(json!({"workspaceId":"w","hard":false})));
        let id = "abcdefghijklmnopabcdefghijklmnop";
        assert!(request("extensions.install", &map(json!({"extensionId":id}))).is_ok());
        assert!(
            request(
                "extensions.install",
                &map(json!({"extensionId":"q".repeat(32)}))
            )
            .is_err()
        );
        assert!(request("extensions.setPinned", &map(json!({"extensionId":id}))).is_err());
        let long = "x".repeat(1_000_001);
        assert!(
            request(
                "eval",
                &map(json!({"workspaceId":"w","paneId":"p","code":long}))
            )
            .is_err()
        );
        assert_eq!(
            open_input(&map(
                json!({"workspaceId":"w","url":"https://example.com","extra":1})
            ))
            .unwrap(),
            map(
                json!({"workspaceId":"w","url":"https://example.com","target":"current-tab","show":false})
            )
        );
        assert!(open_input(&map(json!({"workspaceId":"w","url":"u","target":"window"}))).is_err());
        assert_eq!(encode("a-_.!~*'()b c/"), "a-_.!~*'()b%20c%2F");
    }

    #[test]
    fn a_bridge_url_that_does_not_parse_is_no_bridge() {
        let env = |url: &'static str| {
            move |key: &str| match key {
                "BROWSER_BRIDGE_URL" => Some(url.to_owned()),
                "BROWSER_BRIDGE_SECRET" => Some("desk".to_owned()),
                _ => None,
            }
        };
        assert!(DesktopBridge::from_env(&env("http://127.0.0.1:1")).is_some());
        assert!(DesktopBridge::from_env(&env("127.0.0.1:1")).is_none());
        assert!(DesktopBridge::from_env(&env("")).is_none());
    }

    #[tokio::test]
    async fn a_notification_goes_to_the_desktop_and_is_refused_as_the_original_refuses()
    -> std::io::Result<()> {
        use axum::{Json, http::StatusCode};
        let app = axum::Router::new().route(
            "/notify",
            axum::routing::post(|Json(body): Json<Value>| async move {
                match body["title"].as_str() {
                    Some("old") => (StatusCode::NOT_FOUND, Json(json!({}))),
                    Some("bad") => (StatusCode::BAD_REQUEST, Json(json!({"error": "nope"}))),
                    _ => (StatusCode::OK, Json(json!({"shown": true, "got": body}))),
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        tokio::spawn(async move { axum::serve(listener, app).await });
        let mut ctx = super::super::tests::ctx(&[]);
        let show = |ctx: Ctx, input: Value| {
            notify(
                ctx,
                Call {
                    path: "notifications.show".into(),
                    input: Some(json!({ "json": input })),
                },
            )
        };
        let refused = |answer: Answer| match answer {
            Answer::Error(shape, _) => (
                shape["data"]["code"].as_str().map(str::to_owned),
                shape["message"].as_str().map(str::to_owned),
            ),
            _ => (None, None),
        };
        let (code, _) = refused(show(ctx.clone(), json!({"title": "hi"})).await);
        assert_eq!(code.as_deref(), Some("PRECONDITION_FAILED"));
        ctx.desktop_bridge = Some(DesktopBridge {
            url,
            secret: "desk".into(),
        });
        let Answer::Value(Output::Value { json: shown, .. }) = show(
            ctx.clone(),
            json!({"title": " hi ", "extra": 1, "target": {"workspaceId": "w", "terminalId": "t"}}),
        )
        .await
        else {
            panic!("not shown");
        };
        assert_eq!(
            shown["got"],
            json!({"title": "hi", "sound": false, "target": {"workspaceId": "w", "terminalId": "t"}})
        );
        let (code, message) = refused(show(ctx.clone(), json!({"title": "old"})).await);
        assert_eq!(code.as_deref(), Some("PRECONDITION_FAILED"));
        assert!(message.is_some_and(|m| m.contains("too old")));
        let (code, message) = refused(show(ctx.clone(), json!({"title": "bad"})).await);
        assert_eq!(
            (code.as_deref(), message.as_deref()),
            (Some("BAD_REQUEST"), Some("nope"))
        );
        for input in [json!({"title": "  "}), json!({"title": "x", "sound": 1})] {
            assert!(matches!(show(ctx.clone(), input).await, Answer::Original));
        }
        Ok(())
    }

    #[tokio::test]
    async fn an_unreachable_bridge_is_worded_as_fetch_words_it() {
        let bridge = DesktopBridge {
            url: "http://127.0.0.1:9".into(),
            secret: "desk".into(),
        };
        let Err(Refused(code, message)) =
            send(&bridge, Request("GET", "/import-sources".into(), None)).await
        else {
            panic!("reached");
        };
        assert_eq!(
            (code, message.as_str()),
            (
                "INTERNAL_SERVER_ERROR",
                "Browser bridge unreachable: fetch failed"
            )
        );
    }
}
