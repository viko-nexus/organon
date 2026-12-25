use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::routing::any;
use base64::Engine as _;

use super::*;

/// A stand-in for the desktop's local API that keeps what it was asked.
#[derive(Default)]
struct Fake {
    mint_status: Mutex<u16>,
    jwt: Mutex<String>,
    organization: Mutex<Value>,
    allowed: Mutex<Value>,
    asked: Mutex<Vec<String>>,
}

fn lock<T: Clone>(m: &Mutex<T>) -> T {
    m.lock()
        .map(|v| v.clone())
        .unwrap_or_else(|e| e.into_inner().clone())
}

fn trpc_error(message: &str, code: &str, status: u16) -> Value {
    json!([{ "error": { "json": {
        "message": message, "code": -32004,
        "data": { "code": code, "httpStatus": status }
    } } }])
}

async fn local_api(fake: Arc<Fake>) -> std::io::Result<String> {
    let app = axum::Router::new().fallback(any(move |uri: Uri, headers: HeaderMap| {
        let fake = fake.clone();
        async move {
            let auth = headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned();
            let org = headers
                .get(ORGANIZATION_HEADER)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned();
            let query = uri.query().unwrap_or("").to_owned();
            if let Ok(mut asked) = fake.asked.lock() {
                asked.push(format!("{} {auth} {org} {query}", uri.path()));
            }
            let body = match uri.path() {
                "/api/auth/token" => {
                    let status = lock(&fake.mint_status);
                    if status != 200 {
                        return StatusCode::from_u16(status)
                            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
                            .into_response();
                    }
                    json!({ "token": lock(&fake.jwt) })
                }
                "/api/trpc/organization.getByIdFromJwt" => {
                    json!([{ "result": { "data": { "json": lock(&fake.organization) } } }])
                }
                "/api/trpc/host.authorizeUpdate" => match lock(&fake.allowed) {
                    Value::String(s) if s == "unauthorized" => {
                        trpc_error("The JWT was refused", "UNAUTHORIZED", 401)
                    }
                    Value::Null => trpc_error(
                        "No procedure found on path \"host.authorizeUpdate\"",
                        "NOT_FOUND",
                        404,
                    ),
                    allowed => {
                        json!([{ "result": { "data": { "json": { "allowed": allowed } } } }])
                    }
                },
                _ => return StatusCode::NOT_FOUND.into_response(),
            };
            axum::Json(body).into_response()
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(base)
}

/// A JWT whose `exp` is `in_secs` from now.
fn jwt_expiring(in_secs: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(json!({ "exp": now + in_secs }).to_string());
    format!("eyJhbGciOiJIUzI1NiJ9.{payload}.c2ln")
}

fn fake() -> Arc<Fake> {
    let fake = Fake::default();
    *fake.mint_status.lock().unwrap_or_else(|e| e.into_inner()) = 200;
    *fake.jwt.lock().unwrap_or_else(|e| e.into_inner()) = jwt_expiring(3600);
    *fake.organization.lock().unwrap_or_else(|e| e.into_inner()) =
        json!({ "id": "org-1", "name": "Local", "slug": "local", "taskTracker": "organon" });
    Arc::new(fake)
}

fn host(api: &str, extra: &[(&str, &str)]) -> Ctx {
    let mut pairs = vec![
        ("ORGANON_NEXT_HOST_REST", "1"),
        ("ORGANON_API_URL", api),
        ("AUTH_TOKEN", "session-secret"),
        ("ORGANIZATION_ID", "org-1"),
        ("HOST_CLIENT_ID", "host-1"),
        ("ORGANON_HOST_INSTALL_SOURCE", "desktop"),
        // No auth-token.enc there: the boot AUTH_TOKEN is the session token.
        ("ORGANON_HOME_DIR", "/nonexistent/organon-test-home"),
    ];
    pairs.extend_from_slice(extra);
    let ctx = super::super::tests::ctx(&pairs);
    ctx.set_original_version("1.2.3".into());
    ctx
}

fn call(path: &str, input: Option<Value>) -> Call {
    Call {
        path: path.into(),
        input: input.map(|json| json!({ "json": json })),
    }
}

fn value(answer: Answer) -> Value {
    match answer {
        Answer::Value(Output::Value { json, .. }) => json,
        Answer::Value(Output::Undefined) => panic!("undefined"),
        Answer::Error(shape, _) => panic!("error {shape}"),
        Answer::Original => panic!("original"),
    }
}

fn refused(answer: Answer) -> (String, String) {
    match answer {
        Answer::Error(shape, _) => (
            shape["data"]["code"].as_str().unwrap_or("").to_owned(),
            shape["message"].as_str().unwrap_or("").to_owned(),
        ),
        Answer::Original => ("original".into(), String::new()),
        Answer::Value(_) => panic!("answered"),
    }
}

fn asked(fake: &Fake) -> Vec<String> {
    lock(&fake.asked)
}

#[tokio::test]
async fn info_mints_once_and_keeps_the_organization() -> std::io::Result<()> {
    let fake = fake();
    let ctx = host(&local_api(fake.clone()).await?, &[]);
    let info = value(super::info(ctx.clone(), call("host.info", None)).await);
    assert_eq!(info["hostId"], "host-1");
    assert_eq!(info["version"], "1.2.3");
    assert_eq!(info["installSource"], "desktop");
    assert_eq!(info["organization"]["slug"], "local");
    assert_eq!(info["platform"], platform_and_arch().0);
    assert!(info["uptime"].as_f64().is_some_and(|u| u >= 0.0));
    assert!(info["hostName"].as_str().is_some_and(|n| n.len() >= 3));
    value(super::info(ctx.clone(), call("host.info", None)).await);

    let asked = asked(&fake);
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[0].starts_with("/api/auth/token Bearer session-secret "));
    let jwt = lock(&fake.jwt);
    assert!(asked[1].starts_with(&format!(
        "/api/trpc/organization.getByIdFromJwt Bearer {jwt} org-1 batch=1&input="
    )));
    Ok(())
}

#[tokio::test]
async fn info_without_an_organization_is_a_precondition() -> std::io::Result<()> {
    let fake = fake();
    *fake.organization.lock().unwrap_or_else(|e| e.into_inner()) = Value::Null;
    let ctx = host(&local_api(fake.clone()).await?, &[]);
    assert_eq!(
        refused(super::info(ctx, call("host.info", None)).await),
        (
            "PRECONDITION_FAILED".into(),
            "Organization not found or not accessible from JWT".into()
        )
    );
    Ok(())
}

#[tokio::test]
async fn a_refused_mint_is_worded_and_not_asked_again_at_once() -> std::io::Result<()> {
    let fake = fake();
    *fake.mint_status.lock().unwrap_or_else(|e| e.into_inner()) = 401;
    let ctx = host(&local_api(fake.clone()).await?, &[]);
    let rejected = ("UNAUTHORIZED".to_owned(), SESSION_REJECTED.to_owned());
    assert_eq!(
        refused(super::info(ctx.clone(), call("host.info", None)).await),
        rejected
    );
    assert_eq!(
        refused(super::info(ctx.clone(), call("host.info", None)).await),
        rejected
    );
    assert_eq!(asked(&fake).len(), 1);

    *fake.mint_status.lock().unwrap_or_else(|e| e.into_inner()) = 500;
    let other = host(&local_api(fake.clone()).await?, &[]);
    assert_eq!(
        refused(super::info(other, call("host.info", None)).await),
        (
            "INTERNAL_SERVER_ERROR".into(),
            "Failed to mint JWT: 500".into()
        )
    );
    Ok(())
}

#[tokio::test]
async fn a_closed_port_is_unreachable() -> std::io::Result<()> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    let ctx = host(&format!("http://127.0.0.1:{port}"), &[]);
    assert_eq!(
        refused(super::info(ctx, call("host.info", None)).await),
        (
            "SERVICE_UNAVAILABLE".into(),
            format!("Could not reach the Organon cloud API: connect ECONNREFUSED 127.0.0.1:{port}")
        )
    );
    Ok(())
}

#[tokio::test]
async fn a_port_fetch_refuses_is_the_originals() {
    // The recording harness's closed port: Node's fetch will not ask port 9 at all.
    let ctx = host("http://127.0.0.1:9", &[]);
    assert!(matches!(
        super::info(ctx, call("host.info", None)).await,
        Answer::Original
    ));
}

#[tokio::test]
async fn the_api_token_is_only_for_this_machine_and_must_outlive_the_command() -> std::io::Result<()>
{
    let fake = fake();
    let ctx = host(&local_api(fake.clone()).await?, &[]);
    let relayed = Caller {
        relayed: true,
        ..Caller::default()
    };
    assert_eq!(
        refused(super::api_token(ctx.clone(), call("host.apiToken", None), relayed).await),
        (
            "FORBIDDEN".into(),
            "The API token is only given to callers on this machine.".into()
        )
    );
    assert!(asked(&fake).is_empty());

    let token =
        value(super::api_token(ctx.clone(), call("host.apiToken", None), Caller::default()).await);
    assert_eq!(token, json!({ "token": lock(&fake.jwt) }));

    let short = host(&local_api(fake.clone()).await?, &[]);
    *fake.jwt.lock().unwrap_or_else(|e| e.into_inner()) = jwt_expiring(60);
    let before = asked(&fake).len();
    assert_eq!(
        refused(super::api_token(short, call("host.apiToken", None), Caller::default()).await),
        (
            "PRECONDITION_FAILED".into(),
            "This host has no unexpired API token to give.".into()
        )
    );
    // Minted, found too short, minted again.
    assert_eq!(asked(&fake).len() - before, 2);
    Ok(())
}

#[test]
fn outlives_command_reads_exp_like_the_original() {
    assert!(outlives_command(&jwt_expiring(3600)));
    assert!(!outlives_command(&jwt_expiring(60)));
    assert!(outlives_command("not-a-jwt"));
    assert!(outlives_command("a.e30.b"));
}

#[test]
fn the_session_token_never_shows_in_debug() {
    let ctx = host("http://127.0.0.1:9", &[]);
    assert!(!format!("{ctx:?}").contains("session-secret"));
    // The desktop's host mints from its token file and AUTH_TOKEN, whatever the config path; a
    // standalone host with a config file is the original's.
    let desktop = host("http://127.0.0.1:9", &[("ORGANON_AUTH_CONFIG_PATH", "/x")]);
    assert!(desktop.auth_token.is_some());
    let cli = host(
        "http://127.0.0.1:9",
        &[
            ("ORGANON_AUTH_CONFIG_PATH", "/x"),
            ("ORGANON_HOST_INSTALL_SOURCE", "cli"),
        ],
    );
    assert!(cli.auth_token.is_none() && cli.auth_token_file.is_none());
    let no_home = super::super::tests::ctx(&[
        ("AUTH_TOKEN", "session-secret"),
        ("ORGANON_HOST_INSTALL_SOURCE", "desktop"),
    ]);
    assert!(no_home.auth_token.is_none());
}

#[tokio::test]
async fn a_token_file_the_original_must_move_aside_is_its_answer() -> std::io::Result<()> {
    let fake = fake();
    let home = tempfile::tempdir()?;
    // Not a file: the original quarantines it, then mints from AUTH_TOKEN.
    std::fs::create_dir(home.path().join("auth-token.enc"))?;
    let dir = home.path().to_string_lossy().into_owned();
    let ctx = host(
        &local_api(fake.clone()).await?,
        &[("ORGANON_HOME_DIR", &dir)],
    );
    assert!(matches!(
        super::info(ctx, call("host.info", None)).await,
        Answer::Original
    ));
    assert!(asked(&fake).is_empty());
    Ok(())
}

#[tokio::test]
async fn a_token_file_moved_aside_here_mints_from_the_boot_token() -> std::io::Result<()> {
    let fake = fake();
    let home = tempfile::tempdir()?;
    std::fs::create_dir(home.path().join("auth-token.enc"))?;
    let dir = home.path().to_string_lossy().into_owned();
    let ctx = host(
        &local_api(fake.clone()).await?,
        &[
            ("ORGANON_HOME_DIR", &dir),
            ("ORGANON_NEXT_AUTH_QUARANTINE", "1"),
        ],
    );
    let info = value(super::info(ctx, call("host.info", None)).await);
    assert_eq!(info["hostId"], "host-1");
    assert!(asked(&fake)[0].starts_with("/api/auth/token Bearer session-secret"));
    assert!(!home.path().join("auth-token.enc").exists());
    let names: Vec<String> = std::fs::read_dir(home.path())?
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect();
    assert!(
        names.len() == 1 && names[0].starts_with("auth-token.enc.corrupt-"),
        "{names:?}"
    );
    Ok(())
}

#[tokio::test]
async fn update_status_is_idle_with_the_last_marker() -> std::io::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("host.db");
    let db = db.to_string_lossy().into_owned();
    let ctx = host("http://127.0.0.1:9", &[("HOST_DB_PATH", &db)]);
    let status = value(super::update_status(ctx.clone()).await);
    assert_eq!(
        status,
        json!({
            "phase": "idle", "target": null, "startedAt": null, "error": null,
            "updatable": false, "installSource": "desktop", "lastResult": null
        })
    );
    std::fs::write(
        dir.path().join("host-update.json"),
        r#"{"ok":true,"to":"1.2.4"}"#,
    )?;
    let status = value(super::update_status(ctx).await);
    assert_eq!(status["lastResult"], json!({ "ok": true, "to": "1.2.4" }));

    let cli = host(
        "http://127.0.0.1:9",
        &[
            ("HOST_DB_PATH", &db),
            ("ORGANON_HOST_INSTALL_SOURCE", "cli"),
        ],
    );
    assert!(matches!(super::update_status(cli).await, Answer::Original));
    Ok(())
}

#[tokio::test]
async fn update_is_refused_as_the_original_refuses_it() -> std::io::Result<()> {
    let fake = fake();
    let ctx = host(&local_api(fake.clone()).await?, &[]);
    let owner = Caller {
        user_id: Some("u1".into()),
        ..Caller::default()
    };
    let ask = |input: Value, caller: Caller| {
        let ctx = ctx.clone();
        async move { refused(super::update(ctx, call("system.update", Some(input)), caller).await) }
    };
    assert_eq!(
        ask(json!({}), Caller::default()).await,
        (
            "FORBIDDEN".into(),
            "An authenticated host owner is required to update".into()
        )
    );
    assert_eq!(
        ask(json!({ "version": "1.2" }), owner.clone()).await.0,
        "original"
    );
    assert_eq!(
        ask(json!({ "force": "yes" }), owner.clone()).await.0,
        "original"
    );
    assert_eq!(
        ask(json!({ "version": "1.2.4" }), owner.clone()).await,
        (
            "INTERNAL_SERVER_ERROR".into(),
            "No procedure found on path \"host.authorizeUpdate\"".into()
        )
    );
    let asked_input = asked(&fake).pop().unwrap_or_default();
    assert!(asked_input.contains("machineId"), "{asked_input}");

    *fake.allowed.lock().unwrap_or_else(|e| e.into_inner()) = json!(false);
    assert_eq!(
        ask(json!({}), owner.clone()).await,
        (
            "FORBIDDEN".into(),
            "Only a host owner can update this host".into()
        )
    );
    *fake.allowed.lock().unwrap_or_else(|e| e.into_inner()) = json!(true);
    assert_eq!(
        ask(json!({ "force": true }), owner).await,
        (
            "PRECONDITION_FAILED".into(),
            "A desktop host-service cannot update itself".into()
        )
    );
    Ok(())
}

#[tokio::test]
async fn info_waits_for_the_originals_version() -> std::io::Result<()> {
    let fake = fake();
    let api = local_api(fake.clone()).await?;
    let ctx = super::super::tests::ctx(&[
        ("ORGANON_NEXT_HOST_REST", "1"),
        ("ORGANON_API_URL", &api),
        ("AUTH_TOKEN", "session-secret"),
        ("ORGANIZATION_ID", "org-1"),
    ]);
    assert!(matches!(
        super::info(ctx, call("host.info", None)).await,
        Answer::Original
    ));
    assert!(asked(&fake).is_empty());
    Ok(())
}

#[tokio::test]
async fn an_empty_minted_token_is_no_token_to_give() -> std::io::Result<()> {
    let fake = fake();
    *fake.jwt.lock().unwrap_or_else(|e| e.into_inner()) = String::new();
    let ctx = host(&local_api(fake.clone()).await?, &[]);
    assert_eq!(
        refused(super::api_token(ctx, call("host.apiToken", None), Caller::default()).await),
        (
            "PRECONDITION_FAILED".into(),
            "This host has no unexpired API token to give.".into()
        )
    );
    // `!token` refuses at once: no second mint.
    assert_eq!(asked(&fake).len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_second_refused_jwt_is_the_apis_own_error() -> std::io::Result<()> {
    let fake = fake();
    *fake.allowed.lock().unwrap_or_else(|e| e.into_inner()) = json!("unauthorized");
    let ctx = host(&local_api(fake.clone()).await?, &[]);
    let owner = Caller {
        user_id: Some("u1".into()),
        ..Caller::default()
    };
    assert_eq!(
        refused(super::update(ctx, call("system.update", Some(json!({}))), owner).await),
        ("INTERNAL_SERVER_ERROR".into(), "The JWT was refused".into())
    );
    let paths: Vec<String> = asked(&fake)
        .iter()
        .map(|line| line.split(' ').next().unwrap_or("").to_owned())
        .collect();
    // Refused once, a fresh JWT minted, refused again.
    assert_eq!(
        paths,
        [
            "/api/auth/token",
            "/api/trpc/host.authorizeUpdate",
            "/api/auth/token",
            "/api/trpc/host.authorizeUpdate",
        ]
    );
    Ok(())
}

#[tokio::test]
async fn update_leaves_an_unreachable_or_rejected_session_to_the_original() -> std::io::Result<()> {
    let owner = Caller {
        user_id: Some("u1".into()),
        ..Caller::default()
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    let closed = host(&format!("http://127.0.0.1:{port}"), &[]);
    assert!(matches!(
        super::update(
            closed,
            call("system.update", Some(json!({}))),
            owner.clone()
        )
        .await,
        Answer::Original
    ));

    let fake = fake();
    *fake.mint_status.lock().unwrap_or_else(|e| e.into_inner()) = 401;
    let rejected = host(&local_api(fake.clone()).await?, &[]);
    assert!(matches!(
        super::update(rejected, call("system.update", Some(json!({}))), owner).await,
        Answer::Original
    ));
    assert_eq!(asked(&fake).len(), 1);
    Ok(())
}

#[test]
fn an_update_version_is_ascii_semver() {
    assert!(valid_update_input(Some(&json!({ "version": "1.2.4" }))));
    assert!(!valid_update_input(Some(
        &json!({ "version": "\u{0661}.2.4" })
    )));
    assert!(!valid_update_input(Some(&json!({ "version": "1.2.4\n" }))));
}

#[tokio::test]
async fn the_stored_token_wins_over_the_boot_one_and_is_read_on_every_mint() -> std::io::Result<()>
{
    use super::session_token::fixtures::{RELOGIN, VALID, bytes, fake_machine_id};
    let fake = fake();
    let home = tempfile::tempdir()?;
    let file = home.path().join("auth-token.enc");
    std::fs::write(&file, bytes(VALID))?;
    let dir = home.path().to_string_lossy().into_owned();
    let mut ctx = host(
        &local_api(fake.clone()).await?,
        &[("ORGANON_HOME_DIR", &dir)],
    );
    let Some(state) = Arc::get_mut(&mut ctx.host_rest) else {
        panic!("state shared");
    };
    state.machine_id = Some(fake_machine_id);
    let mints = |fake: &Fake| -> Vec<String> {
        asked(fake)
            .into_iter()
            .filter(|line| line.starts_with("/api/auth/token "))
            .map(|line| line.split(' ').nth(2).unwrap_or("").to_owned())
            .collect()
    };

    value(super::api_token(ctx.clone(), call("host.apiToken", None), Caller::default()).await);
    assert_eq!(mints(&fake), ["fake-session-token-0001"]);

    // A re-login rewrites the file; the next mint takes the new token without a restart.
    std::fs::write(&file, bytes(RELOGIN))?;
    invalidate(&ctx);
    value(super::api_token(ctx.clone(), call("host.apiToken", None), Caller::default()).await);
    assert_eq!(
        mints(&fake),
        ["fake-session-token-0001", "fake-session-token-0002"]
    );

    // The file gone: the boot AUTH_TOKEN.
    std::fs::remove_file(&file)?;
    invalidate(&ctx);
    value(super::api_token(ctx, call("host.apiToken", None), Caller::default()).await);
    assert_eq!(
        mints(&fake).last().map(String::as_str),
        Some("session-secret")
    );
    Ok(())
}
