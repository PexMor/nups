mod config;
mod db;
mod model;
mod nut;
mod runner;
mod source;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::Stream;
use model::{Point, Snapshot, now_ms};
use runner::{Runner, TestView, is_start_command};
use serde::{Deserialize, Serialize};
use serde_json::json;
use source::{DEEP, GENERIC, QUICK, STOP, Source};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, watch};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::WatchStream;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone, Serialize)]
struct Live {
    snapshot: Option<Snapshot>,
    stale: bool,
    error: Option<String>,
    mock: bool,
    test: Option<TestView>,
    updated_ms: i64,
}

struct App {
    source: Source,
    token: Option<String>,
    nut_addr: String,
    tx: watch::Sender<Arc<Live>>,
    history: StdMutex<VecDeque<Point>>,
    commands: RwLock<Vec<String>>,
    runner: Mutex<Runner>,
    db: db::Db,
}

const HISTORY_MAX: usize = 3600;

async fn poller(app: Arc<App>) {
    let mut fails = 0u32;
    let mut n = 0u64;
    loop {
        let report;
        let live = match app.source.snapshot().await {
            Ok(s) => {
                fails = 0;
                if n % 30 == 0 {
                    match app.source.commands().await {
                        Ok(c) => *app.commands.write().unwrap() = c,
                        Err(e) => tracing::warn!("LIST CMD failed: {e:#}"),
                    }
                }
                n += 1;
                {
                    let mut h = app.history.lock().unwrap();
                    if h.back().is_none_or(|p| s.ts - p.t >= 900) {
                        if h.len() >= HISTORY_MAX {
                            h.pop_front();
                        }
                        h.push_back(Point::from(&s));
                    }
                }
                let mut r = app.runner.lock().await;
                report = r.on_sample(&s, Instant::now());
                Live {
                    snapshot: Some(s),
                    stale: false,
                    error: None,
                    mock: app.source.is_mock(),
                    test: r.view(),
                    updated_ms: now_ms(),
                }
            }
            Err(e) => {
                fails += 1;
                tracing::warn!("poll failed ({fails}): {e:#}");
                let mut r = app.runner.lock().await;
                report = r.check_timeout(Instant::now());
                Live {
                    snapshot: app.tx.borrow().snapshot.clone(),
                    stale: true,
                    error: Some(format!("{e:#}")),
                    mock: app.source.is_mock(),
                    test: r.view(),
                    updated_ms: now_ms(),
                }
            }
        };
        if let Some(r) = report {
            tracing::info!("test {} finished: {} (health {:?})", r.id, r.outcome, r.health);
            if let Err(e) = app.db.insert(&r) {
                tracing::error!("saving report failed: {e:#}");
            }
        }
        let active = live.test.is_some();
        app.tx.send_replace(Arc::new(live));
        let wait = if active {
            Duration::from_millis(500)
        } else if fails > 0 {
            Duration::from_secs((2 * fails as u64).min(10))
        } else {
            Duration::from_secs(1)
        };
        tokio::time::sleep(wait).await;
    }
}

type ApiErr = (StatusCode, Json<serde_json::Value>);
fn err(code: StatusCode, msg: impl Into<String>) -> ApiErr {
    (code, Json(json!({ "error": msg.into() })))
}

fn authorize(app: &App, h: &HeaderMap) -> Result<(), ApiErr> {
    let Some(tok) = &app.token else {
        return Err(err(StatusCode::FORBIDDEN, "test control is disabled: no NUPS_TOKEN configured"));
    };
    if !app.source.can_write() {
        return Err(err(StatusCode::FORBIDDEN, "test control is disabled: NUT credentials not configured"));
    }
    let given = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    // compare without early exit on the first differing byte
    let ok = given.len() == tok.len()
        && given.bytes().zip(tok.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0;
    if ok { Ok(()) } else { Err(err(StatusCode::UNAUTHORIZED, "invalid token")) }
}

async fn info(State(app): State<Arc<App>>) -> Json<serde_json::Value> {
    let cmds = app.commands.read().unwrap().clone();
    let has = |c: &str| cmds.iter().any(|x| x == c);
    let min_charge = app.runner.lock().await.min_charge;
    Json(json!({
        "ups": app.source.ups_name(),
        "mock": app.source.is_mock(),
        "nut_addr": if app.source.is_mock() { "" } else { app.nut_addr.as_str() },
        "capabilities": {
            "quick": has(QUICK), "deep": has(DEEP), "generic": has(GENERIC), "stop": has(STOP),
            "writable": app.token.is_some() && app.source.can_write(),
            "min_charge": min_charge,
            "deep_min_charge": min_charge.max(95.0),
        },
        "commands": cmds.into_iter().filter(|c| c.starts_with("test.")).collect::<Vec<_>>(),
    }))
}

async fn stream(State(app): State<Arc<App>>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let s = WatchStream::new(app.tx.subscribe()).map(|l| {
        Ok(Event::default().json_data(&*l).unwrap_or_else(|_| Event::default().comment("encode error")))
    });
    Sse::new(s).keep_alive(KeepAlive::default())
}

async fn history(State(app): State<Arc<App>>) -> Json<Vec<Point>> {
    Json(app.history.lock().unwrap().iter().cloned().collect())
}

async fn health(State(app): State<Arc<App>>) -> Response {
    let l = app.tx.borrow().clone();
    let code = if l.snapshot.is_some() && !l.stale { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (code, Json(json!({ "ok": code == StatusCode::OK, "stale": l.stale, "error": l.error, "mock": l.mock }))).into_response()
}

#[derive(Deserialize)]
struct StartReq {
    command: String,
}

async fn start_test(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(req): Json<StartReq>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    authorize(&app, &headers)?;
    if !is_start_command(&req.command) || !app.commands.read().unwrap().contains(&req.command) {
        return Err(err(StatusCode::BAD_REQUEST, format!("command '{}' is not supported by this UPS", req.command)));
    }
    let live = app.tx.borrow().clone();
    {
        let mut r = app.runner.lock().await;
        r.reserve(&req.command, live.snapshot.as_ref(), live.stale)
            .map_err(|m| err(StatusCode::CONFLICT, m))?;
    }
    let res = app.source.instcmd(&req.command).await;
    let mut r = app.runner.lock().await;
    match res {
        Ok(()) => {
            r.confirm();
            let id = r.view().map(|v| v.id).unwrap_or_default();
            tracing::info!("started {} ({id})", req.command);
            Ok(Json(json!({ "id": id })))
        }
        Err(e) => {
            r.cancel();
            Err(err(StatusCode::BAD_GATEWAY, format!("{e:#}")))
        }
    }
}

async fn abort_test(State(app): State<Arc<App>>, headers: HeaderMap) -> Result<Json<serde_json::Value>, ApiErr> {
    authorize(&app, &headers)?;
    if !app.runner.lock().await.is_running() {
        return Err(err(StatusCode::CONFLICT, "no test is running"));
    }
    app.source.instcmd(STOP).await.map_err(|e| err(StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    app.runner.lock().await.mark_abort();
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ListQ {
    limit: Option<u32>,
}

async fn tests(State(app): State<Arc<App>>, Query(q): Query<ListQ>) -> Result<Json<Vec<runner::Report>>, ApiErr> {
    app.db
        .list(q.limit.unwrap_or(50).min(500))
        .map(Json)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_max_level(tracing::Level::INFO).init();
    let cfg = config::load()?;
    tracing::info!(
        "config: {} ({}); token: {}",
        cfg.config_path.display(),
        if cfg.config_found { "loaded" } else { "not found, using defaults" },
        cfg.token_source
    );
    let source = if cfg.mock {
        Source::Mock(source::Mock::new())
    } else {
        let creds = cfg.nut_user.clone().zip(cfg.nut_password.clone());
        if creds.is_none() {
            tracing::warn!("no nut_user/nut_password configured: self-tests are disabled (read-only)");
        }
        Source::Nut { client: nut::NutClient::new(cfg.nut_addr.clone(), cfg.ups.clone()), creds }
    };
    let (tx, _) = watch::channel(Arc::new(Live {
        snapshot: None,
        stale: true,
        error: Some("starting".into()),
        mock: cfg.mock,
        test: None,
        updated_ms: now_ms(),
    }));
    let app = Arc::new(App {
        source,
        token: Some(cfg.token.clone()),
        nut_addr: cfg.nut_addr.clone(),
        tx,
        history: StdMutex::new(VecDeque::new()),
        commands: RwLock::new(vec![]),
        runner: Mutex::new(Runner::new(cfg.min_charge)),
        db: db::Db::open(&cfg.db)?,
    });
    tokio::spawn(poller(app.clone()));

    let index = format!("{}/index.html", cfg.static_dir);
    let api = Router::new()
        .route("/ups", get(info))
        .route("/stream", get(stream))
        .route("/history", get(history))
        .route("/health", get(health))
        .route("/tests", get(tests))
        .route("/test", post(start_test))
        .route("/test/abort", post(abort_test))
        .with_state(app);
    let router = Router::new()
        .nest("/api", api)
        .fallback_service(ServeDir::new(&cfg.static_dir).not_found_service(ServeFile::new(index)));

    let listener = tokio::net::TcpListener::bind(&cfg.listen).await?;
    tracing::info!(
        "listening on http://{} ({}; tests {})",
        cfg.listen,
        if cfg.mock { "MOCK data".to_string() } else { format!("NUT {} ups={}", cfg.nut_addr, cfg.ups) },
        if cfg.mock || (cfg.nut_user.is_some() && cfg.nut_password.is_some()) { "enabled" } else { "disabled (read-only)" }
    );
    axum::serve(listener, router).await?;
    Ok(())
}
