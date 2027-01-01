use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::IntoResponse;
use serde_json::{Value, json};

use super::{Login, Request, attachment_input, fetch_input, send, signed_attachment_url, target};

const LIMIT: usize = 1024;
use crate::procedures::{Answer, Caller};
use crate::trpc::{Call, Output};

const ATTACHMENT: &str =
    "https://github.com/user-attachments/assets/eba1526e-7388-4ed6-b058-c2ffcca091dd";

fn call(path: &str, input: Value) -> Call {
    Call {
        path: path.into(),
        input: Some(json!({ "json": input })),
    }
}

fn value(answer: Answer) -> Value {
    match answer {
        Answer::Value(Output::Value { json, .. }) => json,
        Answer::Value(Output::Undefined) => panic!("undefined"),
        Answer::Error(shape, _) => panic!("error {shape}"),
        Answer::Refused => panic!("refused"),
    }
}

fn code(answer: Answer) -> (String, String) {
    match answer {
        Answer::Error(shape, _) => (
            shape["data"]["code"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            shape["message"].as_str().unwrap_or_default().to_owned(),
        ),
        _ => panic!("not an error"),
    }
}

/// A GitHub stand-in that echoes what it was sent, or answers as `answer` says.
async fn stub() -> std::io::Result<String> {
    let app = axum::Router::new().fallback(
        |method: Method, uri: Uri, headers: HeaderMap, body: String| async move {
            let header = |name: &str| {
                headers
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned()
            };
            match uri.path() {
                "/refused" => (
                    StatusCode::METHOD_NOT_ALLOWED,
                    [("content-type", "application/json")],
                    r#"{"message":"Pull Request is not mergeable"}"#,
                )
                    .into_response(),
                "/signed" => (
                    StatusCode::FOUND,
                    [("location", "https://signed.example/shot.png")],
                )
                    .into_response(),
                "/plain-http" => (
                    StatusCode::FOUND,
                    [("location", "http://signed.example/shot.png")],
                )
                    .into_response(),
                "/private" => StatusCode::NOT_FOUND.into_response(),
                "/large" => "x".repeat(4096).into_response(),
                "/streamed" => {
                    let chunks = (0..4).map(|_| Ok::<_, std::io::Error>("y".repeat(512)));
                    axum::body::Body::from_stream(futures_util::stream::iter(chunks))
                        .into_response()
                }
                "/moved" => {
                    (StatusCode::MOVED_PERMANENTLY, [("location", "/after-move")]).into_response()
                }
                "/elsewhere" => {
                    let to = uri
                        .query()
                        .and_then(|q| q.strip_prefix("to="))
                        .unwrap_or("/");
                    (StatusCode::FOUND, [("location", to.to_owned())]).into_response()
                }
                _ => axum::Json(json!({
                    "method": method.as_str(),
                    "path": uri.to_string(),
                    "authorization": header("authorization"),
                    "accept": header("accept"),
                    "cookie": header("cookie"),
                    "body": body,
                }))
                .into_response(),
            }
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(base)
}

fn request(path: &str) -> Request {
    Request {
        method: reqwest::Method::POST,
        path: path.into(),
        headers: vec![("accept".into(), "application/vnd.github.diff".into())],
        body: Some(r#"{"query":"{ viewer { login } }"}"#.into()),
    }
}

#[tokio::test]
async fn a_relayed_caller_is_refused_before_any_login_is_read() {
    let relayed = Caller {
        relayed: true,
        ..Caller::default()
    };
    let ctx = crate::procedures::tests::ctx(&[]);
    let answers = [
        super::status(call("viewerGithub.status", Value::Null), relayed.clone()).await,
        super::get_attachment_url(
            call(
                "viewerGithub.getAttachmentUrl",
                json!({ "url": ATTACHMENT }),
            ),
            relayed.clone(),
        )
        .await,
        super::fetch(
            ctx,
            call(
                "viewerGithub.fetch",
                json!({ "method": "GET", "path": "/user" }),
            ),
            relayed,
        )
        .await,
    ];
    for answer in answers {
        assert_eq!(code(answer), ("FORBIDDEN".into(), super::RELAYED.into()));
    }
}

#[tokio::test]
async fn a_missing_login_is_looked_up_once_per_window_not_on_every_poll() {
    let login = Login::default();
    let lookups = Arc::new(AtomicUsize::new(0));
    let miss = || {
        let lookups = lookups.clone();
        async move {
            lookups.fetch_add(1, Ordering::SeqCst);
            None::<String>
        }
    };
    let start = Instant::now();
    for _ in 0..5 {
        assert_eq!(login.token(start, miss).await, None);
    }
    assert_eq!(lookups.load(Ordering::SeqCst), 1);

    let later = start + Duration::from_secs(60);
    assert_eq!(login.token(later, miss).await, None);
    assert_eq!(lookups.load(Ordering::SeqCst), 2);

    // A login found is not held back by the earlier miss once the window passed.
    let found = later + Duration::from_secs(31);
    let token = login
        .token(found, || async { Some("local".to_owned()) })
        .await;
    assert_eq!(token.as_deref(), Some("local"));
    assert_eq!(login.token(found, miss).await, None);
    assert_eq!(lookups.load(Ordering::SeqCst), 3);
}

#[test]
fn only_an_attachment_url_is_signed() {
    let input = |url: &str| attachment_input(&call("x", json!({ "url": url })));
    assert_eq!(input(ATTACHMENT).as_deref(), Some(ATTACHMENT));
    assert_eq!(input("https://example.com/x.png"), None);
    assert_eq!(input(&format!("{ATTACHMENT}/../x")), None);
}

#[test]
fn fetch_takes_a_path_on_the_api_and_only_the_headers_it_forwards() {
    let input = |value: Value| fetch_input(&call("viewerGithub.fetch", value));
    let given = input(json!({
        "method": "POST",
        "path": "/graphql",
        "headers": {
            "Accept": "application/json",
            "authorization": "token theirs",
            "host": "evil.test",
            "cookie": "a=b",
        },
        "body": "{}",
    }));
    assert_eq!(
        given,
        Some(Request {
            method: reqwest::Method::POST,
            path: "/graphql".into(),
            headers: vec![("accept".into(), "application/json".into())],
            body: Some("{}".into()),
        })
    );
    for refused in [
        json!({ "method": "GET", "path": ".evil.test/x" }),
        json!({ "method": "GET", "path": "//evil.test/x" }),
        json!({ "method": "CONNECT", "path": "/x" }),
        json!({ "method": "GET", "path": "/x", "body": 1 }),
        json!({ "method": "GET", "path": "/x", "headers": { "accept": 1 } }),
        json!({ "method": "GET", "path": "https://evil.test/x" }),
        json!({ "method": "GET", "path": "/\\evil.test/x" }),
        json!({ "method": "GET", "path": "/api/v3/../x" }),
        json!({ "method": "GET", "path": "/api/v3/%2E%2e/x" }),
        json!({ "method": "GET", "path": "/./x" }),
    ] {
        assert_eq!(input(refused.clone()), None, "{refused}");
    }
}

#[tokio::test]
async fn fetch_acts_with_the_local_token_and_passes_github_s_answer_on() -> std::io::Result<()> {
    let api = stub().await?;
    let answer = value(
        send(
            &api,
            "local-token",
            request("/graphql?x=1"),
            LIMIT,
            "viewerGithub.fetch",
        )
        .await,
    );
    assert_eq!(answer["status"], 200);
    assert_eq!(answer["headers"]["content-type"], "application/json");
    let echoed: Value = serde_json::from_str(answer["body"].as_str().unwrap_or_default())?;
    assert_eq!(
        echoed,
        json!({
            "method": "POST",
            "path": "/graphql?x=1",
            "authorization": "token local-token",
            "accept": "application/vnd.github.diff",
            "cookie": "",
            "body": r#"{"query":"{ viewer { login } }"}"#,
        })
    );

    // GitHub's refusal is an answer, for Octokit to turn into its error.
    let refused = value(
        send(
            &api,
            "local-token",
            request("/refused"),
            LIMIT,
            "viewerGithub.fetch",
        )
        .await,
    );
    assert_eq!(refused["status"], 405);
    assert_eq!(
        refused["body"],
        r#"{"message":"Pull Request is not mergeable"}"#
    );
    Ok(())
}

#[tokio::test]
async fn losing_the_connection_to_github_is_unavailability_not_a_bug() -> std::io::Result<()> {
    let closed = std::net::TcpListener::bind("127.0.0.1:0")?;
    let api = format!("http://{}", closed.local_addr()?);
    drop(closed);
    let (code, _) = code(
        send(
            &api,
            "local-token",
            request("/graphql"),
            LIMIT,
            "viewerGithub.fetch",
        )
        .await,
    );
    assert_eq!(code, "SERVICE_UNAVAILABLE");
    Ok(())
}

#[tokio::test]
async fn an_attachment_is_signed_only_by_an_https_redirect() -> std::io::Result<()> {
    let api = stub().await?;
    assert_eq!(
        signed_attachment_url(&format!("{api}/signed"), "local-token").await,
        Some("https://signed.example/shot.png".into())
    );
    assert_eq!(
        signed_attachment_url(&format!("{api}/plain-http"), "local-token").await,
        None
    );
    assert_eq!(
        signed_attachment_url(&format!("{api}/private"), "local-token").await,
        None
    );
    Ok(())
}

#[test]
fn a_path_never_leaves_github_s_api() {
    let api = "https://api.github.com";
    for path in [
        "/repos/a/b",
        "/../../x",
        "/@evil.test/x",
        "/%2f%2fevil.test/x",
        "/x?next=https://evil.test",
        "/x#@evil.test",
    ] {
        let url = target(api, path).unwrap_or_else(|| panic!("{path}"));
        assert_eq!(
            url.origin(),
            reqwest::Url::parse(api)
                .map(|u| u.origin())
                .unwrap_or_else(|_| panic!()),
            "{path}"
        );
        assert_eq!(url.host_str(), Some("api.github.com"), "{path}");
        assert_eq!(url.scheme(), "https", "{path}");
    }
    for (base, path) in [
        ("https://api.github.com", ".evil.test/x"),
        ("https://api.github.com", ":8443/x"),
        ("https://api.github.com", "@evil.test/x"),
        ("http://api.github.com", "/x"),
        ("https://evil.test", "/x"),
        ("http://10.0.0.1", "/x"),
    ] {
        assert_eq!(target(base, path), None, "{base} {path}");
    }
    assert!(target("http://127.0.0.1:9", "/x").is_some());
}

#[tokio::test]
async fn an_answer_past_the_limit_is_refused_not_held() -> std::io::Result<()> {
    let api = stub().await?;
    let mut large = request("/large");
    large.method = reqwest::Method::GET;
    let (refused, _) = code(send(&api, "local-token", large, LIMIT, "viewerGithub.fetch").await);
    assert_eq!(refused, "PAYLOAD_TOO_LARGE");

    // No length given: the cap holds while the body streams in.
    let mut streamed = request("/streamed");
    streamed.method = reqwest::Method::GET;
    let (refused, _) = code(send(&api, "local-token", streamed, LIMIT, "viewerGithub.fetch").await);
    assert_eq!(refused, "PAYLOAD_TOO_LARGE");
    Ok(())
}

#[tokio::test]
async fn a_redirect_is_followed_only_on_the_same_origin() -> std::io::Result<()> {
    let api = stub().await?;
    let moved = value(
        send(
            &api,
            "local-token",
            request("/moved"),
            LIMIT,
            "viewerGithub.fetch",
        )
        .await,
    );
    assert_eq!(moved["status"], 200);
    let echoed: Value = serde_json::from_str(moved["body"].as_str().unwrap_or_default())?;
    assert_eq!(echoed["path"], "/after-move");
    assert_eq!(echoed["authorization"], "token local-token");

    // Another host: never asked, so it never sees the token; GitHub's 302 goes back as it is.
    let asked = Arc::new(AtomicUsize::new(0));
    let other = {
        let asked = asked.clone();
        let app = axum::Router::new().fallback(move || {
            let asked = asked.clone();
            async move {
                asked.fetch_add(1, Ordering::SeqCst);
                "stolen"
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("http://localhost:{port}/steal")
    };
    let path = format!("/elsewhere?to={other}");
    let answer = value(
        send(
            &api,
            "local-token",
            request(&path),
            LIMIT,
            "viewerGithub.fetch",
        )
        .await,
    );
    assert_eq!(answer["status"], 302);
    assert_eq!(answer["headers"]["location"], other);
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    Ok(())
}
