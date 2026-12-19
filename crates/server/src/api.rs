use std::sync::atomic::Ordering;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sprinklrs_core::model::{
    AnalyticsSummary, BlackoutWindow, ConfigBackup, ControllerSnapshot, DayPreview, EventLogEntry,
    MqttSettings, Program, ProgramStep, SensorSettings, SystemSettings, TlsMode, TlsSettings,
    ZoneConfig, ZoneId,
};
use sprinklrs_core::scheduler::preview_7_days;
use sprinklrs_core::weather::{fetch_open_meteo, WeatherPolicy, WeatherSnapshot};
use sprinklrs_hardware::sensors::{build_sensor_driver, SensorReadings, SimulatedSensors};
use sprinklrs_updater::github::{
    download_and_verify_release, fetch_latest_release, is_newer_version,
};
use sprinklrs_updater::{UpdateState, RELEASE_PUBLIC_KEY_HEX};
use tower_http::trace::TraceLayer;
use tracing::{info, warn};

use crate::assets;
use crate::auth::{
    generate_secret_token, hash_password, hash_token, verify_password, AuthUser,
    SESSION_COOKIE_NAME,
};
use crate::state::AppState;
use crate::system::{collect_system_info, SystemInfoResponse};
use crate::tls;

type ApiResult<T> = Result<Json<T>, (StatusCode, Json<ErrorBody>)>;

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

fn api_err(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<ErrorBody>) {
    (status, Json(ErrorBody { error: msg.into() }))
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        // Public endpoints
        .route("/api/health", get(health))
        .route("/api/auth/status", get(auth_status))
        .route("/api/auth/setup", post(auth_setup))
        .route("/api/auth/login", post(auth_login))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/auth/change-password", post(auth_change_password))
        // Protected live status & WebSocket
        .route("/api/status", get(status))
        .route("/api/ws", get(ws_handler))
        // Zones (bulk save + single update + run/stop)
        .route("/api/zones", get(list_zones).put(update_zones_bulk))
        .route("/api/zones/{id}", put(update_zone))
        .route("/api/zones/{id}/run", post(run_zone))
        .route("/api/zones/{id}/stop", post(stop_zone))
        // Programs
        .route("/api/programs", get(list_programs).post(create_program))
        .route(
            "/api/programs/{id}",
            put(update_program).delete(delete_program),
        )
        .route("/api/programs/{id}/run", post(run_program_now))
        // Queue & safety controls
        .route("/api/queue/pause", post(pause_queue))
        .route("/api/queue/resume", post(resume_queue))
        .route("/api/queue/skip", post(skip_queue))
        .route("/api/queue/run-once", post(run_once_queue))
        .route("/api/queue/walk-test", post(walk_test_queue))
        .route("/api/queue/emergency-stop", post(emergency_stop))
        .route("/api/queue/rain-delay", post(set_rain_delay))
        .route("/api/queue/clear-alarms", post(clear_alarms))
        // 7-day preview, weather, analytics, settings
        .route("/api/schedule/preview", get(schedule_preview))
        .route("/api/weather", get(get_weather))
        .route("/api/weather/refresh", post(refresh_weather))
        .route("/api/analytics", get(get_analytics))
        .route("/api/analytics/export.csv", get(export_analytics_csv))
        .route("/api/settings", get(get_settings).put(update_settings))
        .route("/api/settings/boards", put(update_boards_settings))
        .route("/api/settings/weather", put(update_weather_settings))
        .route("/api/settings/mqtt", put(update_mqtt_settings))
        .route("/api/settings/sensors", put(update_sensor_settings))
        .route("/api/settings/tls", put(update_tls_settings))
        .route("/api/settings/tls/cert", get(download_tls_cert))
        .route("/api/settings/water-scale", put(update_water_scale))
        .route("/api/settings/tariff", put(update_water_tariff))
        // Config backup & restore
        .route("/api/config/backup", get(download_config_backup))
        .route("/api/config/restore", post(restore_config_backup))
        // System diagnostics, GPIO inspector & live activity log
        .route("/api/system", get(get_system_info))
        .route("/api/events", get(list_events))
        // Updater
        .route("/api/updater", get(get_updater))
        .route("/api/updater/check", post(check_updater))
        .route("/api/updater/install", post(install_updater))
        .route("/api/updater/rollback", post(rollback_updater))
        // Dry-run sensor simulator
        .route("/api/sensors/simulate", post(simulate_sensors))
        // Embedded Svelte PWA
        .fallback(assets::static_handler)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

// ---- Health & Auth ----

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    version: &'static str,
    dry_run: bool,
    db_ok: bool,
    mqtt_connected: bool,
}

async fn health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    let db_ok = state
        .store
        .lock()
        .ok()
        .and_then(|s| {
            s.connection()
                .query_row("SELECT 1", [], |r| r.get::<_, i64>(0))
                .ok()
        })
        .is_some();

    Json(HealthResponse {
        status: if db_ok { "ok" } else { "degraded" },
        version: env!("CARGO_PKG_VERSION"),
        dry_run: state.dry_run,
        db_ok,
        mqtt_connected: state.mqtt_connected.load(Ordering::Relaxed),
    })
}

#[derive(Serialize)]
struct AuthStatusResponse {
    setup_required: bool,
    authenticated: bool,
    username: Option<String>,
    dry_run: bool,
}

async fn auth_status(
    State(state): State<Arc<AppState>>,
    user: Option<AuthUser>,
) -> ApiResult<AuthStatusResponse> {
    let has_user = state
        .store
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock poisoned"))?
        .has_any_user()
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(AuthStatusResponse {
        setup_required: !has_user,
        authenticated: user.is_some(),
        username: user.map(|u| u.principal),
        dry_run: state.dry_run,
    }))
}

#[derive(Deserialize)]
struct CredentialsReq {
    username: String,
    password: String,
}

fn build_session_cookie(raw_token: &str, max_age_secs: i64, secure: bool) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let secure_attr = if secure { "; Secure" } else { "" };
    let val = format!(
        "{SESSION_COOKIE_NAME}={raw_token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age_secs}{secure_attr}"
    );
    if let Ok(hv) = HeaderValue::from_str(&val) {
        headers.insert(SET_COOKIE, hv);
    }
    headers
}

async fn auth_setup(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CredentialsReq>,
) -> Result<(HeaderMap, Json<AuthStatusResponse>), (StatusCode, Json<ErrorBody>)> {
    let username = req.username.trim();
    if username.len() < 2 || req.password.len() < 8 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "username must be >= 2 chars and password >= 8 chars",
        ));
    }

    let pw_hash =
        hash_password(&req.password).map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let raw_token = generate_secret_token();
    let tok_hash = hash_token(&raw_token);
    let expires = Timestamp::now() + SignedDuration::from_hours(30 * 24);

    {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        if store
            .has_any_user()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        {
            return Err(api_err(
                StatusCode::CONFLICT,
                "initial admin already configured",
            ));
        }
        let uid = store
            .create_user(username, &pw_hash)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        store
            .create_session(&tok_hash, uid, expires)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }

    info!(username, "created initial administrator account");
    let headers = build_session_cookie(&raw_token, 30 * 86400, state.tls_active);
    Ok((
        headers,
        Json(AuthStatusResponse {
            setup_required: false,
            authenticated: true,
            username: Some(username.to_string()),
            dry_run: state.dry_run,
        }),
    ))
}

async fn auth_login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CredentialsReq>,
) -> Result<(HeaderMap, Json<AuthStatusResponse>), (StatusCode, Json<ErrorBody>)> {
    let user = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        store
            .find_user_by_username(req.username.trim())
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };

    let Some(user) = user else {
        return Err(api_err(StatusCode::UNAUTHORIZED, "invalid credentials"));
    };
    if !verify_password(&req.password, &user.password_hash) {
        return Err(api_err(StatusCode::UNAUTHORIZED, "invalid credentials"));
    }

    let raw_token = generate_secret_token();
    let tok_hash = hash_token(&raw_token);
    let expires = Timestamp::now() + SignedDuration::from_hours(30 * 24);
    {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        store
            .create_session(&tok_hash, user.id, expires)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }

    let headers = build_session_cookie(&raw_token, 30 * 86400, state.tls_active);
    Ok((
        headers,
        Json(AuthStatusResponse {
            setup_required: false,
            authenticated: true,
            username: Some(user.username),
            dry_run: state.dry_run,
        }),
    ))
}

async fn auth_logout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> (HeaderMap, StatusCode) {
    if let Some(cookie) = headers.get("cookie").and_then(|v| v.to_str().ok()) {
        for pair in cookie.split(';') {
            let mut kv = pair.trim().splitn(2, '=');
            if let (Some(k), Some(v)) = (kv.next(), kv.next()) {
                if k == SESSION_COOKIE_NAME && !v.is_empty() {
                    let hashed = hash_token(v);
                    if let Ok(store) = state.store.lock() {
                        let _ = store.delete_session(&hashed);
                    }
                }
            }
        }
    }
    (
        build_session_cookie("", 0, state.tls_active),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
struct ChangePasswordReq {
    current_password: String,
    new_password: String,
}

async fn auth_change_password(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChangePasswordReq>,
) -> Result<(HeaderMap, Json<AuthStatusResponse>), (StatusCode, Json<ErrorBody>)> {
    if req.new_password.len() < 8 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "new password must be at least 8 characters",
        ));
    }

    let user = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        store
            .find_user_by_username(&auth.principal)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };

    let Some(user) = user else {
        return Err(api_err(StatusCode::NOT_FOUND, "user account not found"));
    };

    if !verify_password(&req.current_password, &user.password_hash) {
        return Err(api_err(
            StatusCode::UNAUTHORIZED,
            "current password is incorrect",
        ));
    }

    let new_hash = hash_password(&req.new_password)
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let raw_token = generate_secret_token();
    let tok_hash = hash_token(&raw_token);
    let expires = Timestamp::now() + SignedDuration::from_hours(30 * 24);

    {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        store
            .update_user_password(&user.username, &new_hash)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        store
            .delete_all_sessions()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        store
            .create_session(&tok_hash, user.id, expires)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }

    info!(username = %user.username, "administrator password updated; old sessions invalidated");
    let headers = build_session_cookie(&raw_token, 30 * 86400, state.tls_active);
    Ok((
        headers,
        Json(AuthStatusResponse {
            setup_required: false,
            authenticated: true,
            username: Some(user.username),
            dry_run: state.dry_run,
        }),
    ))
}

// ---- Live Status & WebSocket ----

async fn status(_auth: AuthUser, State(state): State<Arc<AppState>>) -> Json<ControllerSnapshot> {
    Json(state.current_snapshot())
}

async fn ws_handler(
    _auth: AuthUser,
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.ws_tx.subscribe();

    if let Ok(text) = serde_json::to_string(&state.current_snapshot()) {
        if sender.send(Message::Text(text.into())).await.is_err() {
            return;
        }
    }

    loop {
        tokio::select! {
            snap = rx.recv() => {
                match snap {
                    Ok(s) => {
                        if let Ok(text) = serde_json::to_string(&s) {
                            if sender.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = receiver.next() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Ping(p))) => {
                        let _ = sender.send(Message::Pong(p)).await;
                    }
                    _ => {}
                }
            }
        }
    }
}

// ---- Zones ----

async fn list_zones(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> ApiResult<Vec<ZoneConfig>> {
    let total = state.total_zones();
    let zones = state
        .store
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?
        .list_zones_up_to(total)
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(zones))
}

async fn update_zones_bulk(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(mut incoming): Json<Vec<ZoneConfig>>,
) -> ApiResult<Vec<ZoneConfig>> {
    for z in &mut incoming {
        if z.max_runtime_secs == 0 {
            z.max_runtime_secs = 60;
        }
    }
    let total = state.total_zones();
    let zones = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        store
            .upsert_zones_bulk(&incoming)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        store
            .list_zones_up_to(total)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_zones(zones.clone());
    }
    state.broadcast_snapshot();
    Ok(Json(zones))
}

async fn update_zone(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<u16>,
    Json(mut zone): Json<ZoneConfig>,
) -> ApiResult<ZoneConfig> {
    zone.id = ZoneId(id);
    if zone.max_runtime_secs == 0 {
        zone.max_runtime_secs = 60;
    }
    let total = state.total_zones();
    let zones = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        store
            .upsert_zone(&zone)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        store
            .list_zones_up_to(total)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_zones(zones);
    }
    state.broadcast_snapshot();
    Ok(Json(zone))
}

#[derive(Deserialize)]
struct QuickRunReq {
    duration_secs: u32,
}

async fn run_zone(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<u16>,
    Json(req): Json<QuickRunReq>,
) -> ApiResult<ControllerSnapshot> {
    let queued = state
        .engine
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "engine lock"))?
        .enqueue_manual(ZoneId(id), req.duration_secs);
    if queued.is_none() {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "zone is disabled, invalid, or master valve",
        ));
    }
    state.broadcast_snapshot();
    Ok(Json(state.current_snapshot()))
}

async fn stop_zone(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<u16>,
) -> ApiResult<ControllerSnapshot> {
    let logs = state
        .engine
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "engine lock"))?
        .stop_zone(ZoneId(id), Timestamp::now());
    if let Ok(store) = state.store.lock() {
        for l in &logs {
            let _ = store.insert_run_log(l);
        }
    }
    state.broadcast_snapshot();
    Ok(Json(state.current_snapshot()))
}

// ---- Programs ----

async fn list_programs(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> ApiResult<Vec<Program>> {
    let progs = state
        .store
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?
        .list_programs()
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(progs))
}

async fn create_program(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(prog): Json<Program>,
) -> ApiResult<Program> {
    let (created, all) = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let created = store
            .create_program(&prog)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let all = store
            .list_programs()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        (created, all)
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_programs(all);
    }
    Ok(Json(created))
}

async fn update_program(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<u32>,
    Json(mut prog): Json<Program>,
) -> ApiResult<Program> {
    prog.id = id;
    let all = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let ok = store
            .update_program(&prog)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if !ok {
            return Err(api_err(StatusCode::NOT_FOUND, "program not found"));
        }
        store
            .list_programs()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_programs(all);
    }
    Ok(Json(prog))
}

async fn delete_program(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<u32>,
) -> Result<StatusCode, (StatusCode, Json<ErrorBody>)> {
    let all = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let ok = store
            .delete_program(id)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if !ok {
            return Err(api_err(StatusCode::NOT_FOUND, "program not found"));
        }
        store
            .list_programs()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_programs(all);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn run_program_now(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<u32>,
) -> ApiResult<ControllerSnapshot> {
    let added = state
        .engine
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "engine lock"))?
        .trigger_program_now(id, 100);
    if added.is_none() {
        return Err(api_err(StatusCode::NOT_FOUND, "program not found"));
    }
    state.broadcast_snapshot();
    Ok(Json(state.current_snapshot()))
}

// ---- Queue & Safety Controls ----

async fn pause_queue(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<ControllerSnapshot> {
    if let Ok(mut eng) = state.engine.lock() {
        eng.pause();
    }
    state.persist_runtime_state();
    state.record_event(
        "info",
        "schedule",
        "Controller entered Standby / Paused mode",
    );
    state.apply_desired_zones(&[]);
    state.broadcast_snapshot();
    Json(state.current_snapshot())
}

async fn resume_queue(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<ControllerSnapshot> {
    if let Ok(mut eng) = state.engine.lock() {
        eng.resume();
    }
    state.persist_runtime_state();
    state.record_event(
        "info",
        "schedule",
        "Controller resumed from Standby / Paused mode",
    );
    state.broadcast_snapshot();
    Json(state.current_snapshot())
}

async fn skip_queue(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<ControllerSnapshot> {
    let log = state
        .engine
        .lock()
        .ok()
        .and_then(|mut eng| eng.skip_current(Timestamp::now()));
    if let Some(l) = log {
        if let Ok(store) = state.store.lock() {
            let _ = store.insert_run_log(&l);
        }
    }
    state.broadcast_snapshot();
    Json(state.current_snapshot())
}

#[derive(Deserialize)]
struct RunOnceReq {
    steps: Vec<ProgramStep>,
}

async fn run_once_queue(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<RunOnceReq>,
) -> ApiResult<ControllerSnapshot> {
    let added = state
        .engine
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "engine lock"))?
        .enqueue_run_once(&req.steps);
    if added == 0 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "provide at least one enabled standard zone with duration > 0",
        ));
    }
    state.record_event(
        "info",
        "manual",
        format!(
            "Queued custom run-once sequence ({added} zone{})",
            if added == 1 { "" } else { "s" }
        ),
    );
    state.broadcast_snapshot();
    Ok(Json(state.current_snapshot()))
}

#[derive(Deserialize)]
struct WalkTestReq {
    #[serde(default)]
    duration_secs: Option<u32>,
}

async fn walk_test_queue(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<WalkTestReq>,
) -> ApiResult<ControllerSnapshot> {
    let dur = req.duration_secs.unwrap_or(120).clamp(30, 600);
    let added = state
        .engine
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "engine lock"))?
        .enqueue_walk_test(dur);
    if added == 0 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "no enabled standard zones available for walk-test",
        ));
    }
    state.record_event(
        "info",
        "manual",
        format!("Started zone walk-test ({added} zones × {dur}s each)"),
    );
    state.broadcast_snapshot();
    Ok(Json(state.current_snapshot()))
}

async fn emergency_stop(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<ControllerSnapshot> {
    state.record_event("warn", "safety", "Emergency ALL-OFF triggered by user");
    state.emergency_all_off();
    Json(state.current_snapshot())
}

#[derive(Deserialize)]
struct RainDelayReq {
    hours: u32,
}

async fn set_rain_delay(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<RainDelayReq>,
) -> Json<ControllerSnapshot> {
    if let Ok(mut eng) = state.engine.lock() {
        let until = if req.hours > 0 {
            Some(Timestamp::now() + SignedDuration::from_hours(req.hours.min(720) as i64))
        } else {
            None
        };
        eng.set_rain_delay(until);
    }
    if req.hours > 0 {
        state.record_event(
            "info",
            "schedule",
            format!("Rain delay set for {} hour(s)", req.hours.min(720)),
        );
    } else {
        state.record_event("info", "schedule", "Rain delay cleared");
    }
    state.persist_runtime_state();
    state.broadcast_snapshot();
    Json(state.current_snapshot())
}

async fn clear_alarms(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<ControllerSnapshot> {
    if let Ok(mut eng) = state.engine.lock() {
        eng.clear_safety_alarms();
    }
    state.record_event("info", "safety", "Safety alarms acknowledged and cleared");
    state.broadcast_snapshot();
    Json(state.current_snapshot())
}

// ---- 7-Day Preview, Weather, Analytics, Settings ----

async fn schedule_preview(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> ApiResult<Vec<DayPreview>> {
    let total = state.total_zones();
    let (zones, programs, settings) = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let zones = store
            .list_zones_up_to(total)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let programs = store
            .list_programs()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        (zones, programs, settings)
    };

    let weather = state.weather_cache.read().await.clone();
    let (forecasts, past_rain_48h, yesterday_rain) = match weather {
        Some(w) => (w.daily, w.past_rain_48h_mm, w.yesterday_rain_mm),
        None => (Vec::new(), 0.0, 0.0),
    };
    let now = Timestamp::now();
    let tz_offset = settings.effective_tz_offset_mins_at(now);
    let local_today = settings.local_datetime_at(now).date();

    let days = preview_7_days(
        local_today,
        &zones,
        &programs,
        tz_offset,
        &settings.weather,
        &settings.blackout,
        settings.manual_water_scale_pct,
        &forecasts,
        past_rain_48h,
        yesterday_rain,
    );
    Ok(Json(days))
}

async fn get_weather(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<Option<WeatherSnapshot>> {
    Json(state.weather_cache.read().await.clone())
}

async fn refresh_weather(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> ApiResult<WeatherSnapshot> {
    let (policy, tz) = {
        let eng = state
            .engine
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "engine lock"))?;
        let s = eng.settings();
        (s.weather.clone(), s.timezone.clone())
    };

    let snap = fetch_open_meteo(&policy, tz.as_deref())
        .await
        .map_err(|e| api_err(StatusCode::BAD_GATEWAY, e.to_string()))?;

    *state.weather_cache.write().await = Some(snap.clone());
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_weather_snapshot(Some(snap.clone()));
    }
    if let Ok(store) = state.store.lock() {
        let _ = store.save_weather_cache(&snap);
    }
    state.record_event(
        "info",
        "weather",
        format!(
            "Refreshed Open-Meteo forecast (today scale {}%)",
            snap.today_decision.scale_pct()
        ),
    );
    state.broadcast_snapshot();
    Ok(Json(snap))
}

#[derive(Deserialize)]
struct AnalyticsQuery {
    days: Option<u32>,
}

async fn get_analytics(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<AnalyticsQuery>,
) -> ApiResult<AnalyticsSummary> {
    let days = q.days.unwrap_or(14).clamp(1, 365);
    let summary = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        store
            .analytics_summary(days, &settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };
    Ok(Json(summary))
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

async fn export_analytics_csv(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<AnalyticsQuery>,
) -> Result<(HeaderMap, String), (StatusCode, Json<ErrorBody>)> {
    let days = q.days.unwrap_or(30).clamp(1, 365);
    let (runs, settings) = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let runs = store
            .list_run_logs_since(days)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        (runs, settings)
    };

    let mut csv = String::from(
        "id,started_local,ended_local,zone_id,zone_name,duration_secs,duration_mins,flow_liters,estimated_cost,source\n",
    );
    for r in runs {
        let started_local = settings
            .local_datetime_at(r.started_at)
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string();
        let ended_local = settings
            .local_datetime_at(r.ended_at)
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string();
        let dur_mins = (r.duration_secs as f64) / 60.0;
        let est_cost = (r.flow_liters / 1000.0) * settings.water_cost_per_kl.max(0.0);
        csv.push_str(&format!(
            "{},{},{},{},{},{},{:.2},{:.2},{:.4},{}\n",
            r.id,
            started_local,
            ended_local,
            r.zone_id.0,
            csv_escape(&r.zone_name),
            r.duration_secs,
            dur_mins,
            r.flow_liters,
            est_cost,
            csv_escape(&r.source),
        ));
    }

    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    let disp = format!("attachment; filename=\"sprinklrs-history-{days}d.csv\"");
    if let Ok(hv) = HeaderValue::from_str(&disp) {
        headers.insert(CONTENT_DISPOSITION, hv);
    }
    Ok((headers, csv))
}

async fn get_settings(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> ApiResult<SystemSettings> {
    let settings = state
        .store
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?
        .load_settings()
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(settings))
}

async fn update_settings(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(settings): Json<SystemSettings>,
) -> ApiResult<SystemSettings> {
    {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        store
            .save_settings(&settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(settings.clone());
    }
    state.broadcast_snapshot();
    Ok(Json(settings))
}

#[derive(Deserialize)]
struct BoardsUpdateReq {
    num_boards: usize,
}

#[derive(Serialize)]
struct BoardsUpdateResp {
    num_boards: usize,
    total_zones: usize,
    zones: Vec<ZoneConfig>,
}

async fn update_boards_settings(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<BoardsUpdateReq>,
) -> ApiResult<BoardsUpdateResp> {
    let num_boards = req.num_boards.clamp(1, 9);
    let total_zones = num_boards * 8;

    // Stop any active or queued zones beyond the new station count
    let stopped_logs = {
        let mut logs = Vec::new();
        if let Ok(mut eng) = state.engine.lock() {
            let old_total = state.total_zones();
            for zid in (total_zones + 1)..=old_total {
                logs.extend(eng.stop_zone(ZoneId(zid as u16), Timestamp::now()));
            }
        }
        logs
    };

    // Resize physical / dry-run shift-register driver live
    state
        .driver
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "driver lock"))?
        .resize_boards(num_boards)
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if let Ok(mut hw) = state.hw_config.lock() {
        hw.num_boards = num_boards;
    }

    let (settings, zones) = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        for l in &stopped_logs {
            let _ = store.insert_run_log(l);
        }
        let mut settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings.num_boards = num_boards;
        store
            .save_settings(&settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let zones = store
            .ensure_default_zones(total_zones)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        (settings, zones)
    };

    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(settings);
        eng.set_zones(zones.clone());
    }
    state.broadcast_snapshot();

    Ok(Json(BoardsUpdateResp {
        num_boards,
        total_zones,
        zones,
    }))
}

#[derive(Deserialize)]
struct WeatherSettingsUpdate {
    #[serde(default)]
    timezone: Option<String>,
    weather: WeatherPolicy,
    #[serde(default)]
    blackout: Option<BlackoutWindow>,
}

async fn update_weather_settings(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<WeatherSettingsUpdate>,
) -> ApiResult<SystemSettings> {
    let validated_tz = SystemSettings::validate_timezone(req.timezone.as_deref())
        .map_err(|e| api_err(StatusCode::BAD_REQUEST, e))?;

    let updated = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let mut settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings.use_system_timezone = validated_tz.is_none();
        settings.timezone = validated_tz;
        settings.weather = req.weather;
        if let Some(blackout) = req.blackout {
            settings.blackout = blackout;
        }
        store
            .save_settings(&settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(updated.clone());
    }
    state.record_event(
        "info",
        "settings",
        "Updated weather, timezone & blackout settings",
    );
    state.broadcast_snapshot();
    Ok(Json(updated))
}

async fn update_mqtt_settings(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(mqtt): Json<MqttSettings>,
) -> ApiResult<SystemSettings> {
    let updated = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let mut settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings.mqtt = mqtt;
        store
            .save_settings(&settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(updated.clone());
    }
    state.broadcast_snapshot();
    Ok(Json(updated))
}

/// Drops the currently active sensor driver *before* opening new GPIO lines so re-saving
/// settings on an already-active pin (e.g. GPIO 14 flow meter) never hits Linux `EBUSY`.
fn reload_sensor_driver(state: &AppState, cfg: &SensorSettings) {
    if let Ok(mut drv) = state.sensors.lock() {
        *drv = Box::new(SimulatedSensors::new());
        *drv = build_sensor_driver(state.dry_run, cfg);
    }
    if let Ok(mut readings) = state.last_sensor_readings.lock() {
        *readings = SensorReadings::default();
    }
}

fn validate_sensor_settings(cfg: &SensorSettings) -> Result<(), (StatusCode, Json<ErrorBody>)> {
    if !cfg.flow_pulses_per_liter.is_finite() || cfg.flow_pulses_per_liter < 1.0 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "pulse flow meter rate must be at least 1.0 pulses/L",
        ));
    }
    if !cfg.leak_threshold_lpm.is_finite() || cfg.leak_threshold_lpm < 0.0 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "leak threshold must be >= 0 L/min",
        ));
    }
    if !cfg.burst_threshold_lpm.is_finite() || cfg.burst_threshold_lpm <= 0.0 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "burst cutoff threshold must be > 0 L/min",
        ));
    }

    // OSPi 74HC595 shift-register control pins (CLK=4, OE=17, LATCH=22, DATA=27).
    const OSPI_RESERVED_PINS: [u8; 4] = [4, 17, 22, 27];
    let enabled_pins: Vec<(&str, u8)> = [
        cfg.rain_enabled
            .then_some(("Rain sensor", cfg.rain_gpio_pin)),
        cfg.soil_enabled
            .then_some(("Soil moisture sensor", cfg.soil_gpio_pin)),
        cfg.flow_enabled
            .then_some(("Pulse flow meter", cfg.flow_gpio_pin)),
    ]
    .into_iter()
    .flatten()
    .collect();

    for &(name, pin) in &enabled_pins {
        if pin > 27 {
            return Err(api_err(
                StatusCode::BAD_REQUEST,
                format!("{name} GPIO pin {pin} is out of valid Raspberry Pi BCM range (0–27)"),
            ));
        }
        if OSPI_RESERVED_PINS.contains(&pin) {
            return Err(api_err(
                StatusCode::BAD_REQUEST,
                format!(
                    "{name} cannot use BCM GPIO {pin} (reserved for OSPi 74HC595 shift-register control)"
                ),
            ));
        }
    }

    for i in 0..enabled_pins.len() {
        for j in (i + 1)..enabled_pins.len() {
            let (name_a, pin_a) = enabled_pins[i];
            let (name_b, pin_b) = enabled_pins[j];
            if pin_a == pin_b {
                return Err(api_err(
                    StatusCode::BAD_REQUEST,
                    format!("{name_a} and {name_b} cannot both be enabled on BCM GPIO {pin_a}"),
                ));
            }
        }
    }

    Ok(())
}

async fn update_sensor_settings(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(sensors_cfg): Json<SensorSettings>,
) -> ApiResult<SystemSettings> {
    validate_sensor_settings(&sensors_cfg)?;

    let updated = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let mut settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings.sensors = sensors_cfg;
        store
            .save_settings(&settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings
    };

    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(updated.clone());
    }

    // Hot-reload live GPIO/simulated sensor driver safely (drop old handles first).
    reload_sensor_driver(&state, &updated.sensors);

    info!(
        rain_enabled = updated.sensors.rain_enabled,
        soil_enabled = updated.sensors.soil_enabled,
        flow_enabled = updated.sensors.flow_enabled,
        flow_pulses_per_liter = updated.sensors.flow_pulses_per_liter,
        "updated sensor configuration and reloaded sensor driver"
    );
    state.broadcast_snapshot();
    Ok(Json(updated))
}

#[derive(Serialize)]
struct TlsUpdateResp {
    settings: SystemSettings,
    tls_active: bool,
    restart_required: bool,
    auto_restarting: bool,
}

async fn update_tls_settings(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(mut incoming): Json<TlsSettings>,
) -> ApiResult<TlsUpdateResp> {
    let (updated, prev_tls) = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let mut settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let prev = settings.tls.clone();

        // Preserve previously stored custom PEM if left blank when re-saving custom mode.
        if incoming.mode == TlsMode::Custom {
            if incoming
                .custom_cert_pem
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
            {
                incoming.custom_cert_pem = prev.custom_cert_pem.clone();
            }
            if incoming
                .custom_key_pem
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
            {
                incoming.custom_key_pem = prev.custom_key_pem.clone();
            }
        }

        if incoming.enabled {
            match incoming.mode {
                TlsMode::Custom => {
                    let cert = incoming.custom_cert_pem.as_deref().unwrap_or_default();
                    let key = incoming.custom_key_pem.as_deref().unwrap_or_default();
                    tls::validate_pem_pair(cert, key)
                        .map_err(|e| api_err(StatusCode::BAD_REQUEST, e))?;
                }
                TlsMode::SelfSigned => {
                    tls::ensure_self_signed_cert(&state.data_dir, &tls::detect_hostname())
                        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                }
            }
        }

        settings.tls = incoming;
        store
            .save_settings(&settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        (settings, prev)
    };

    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(updated.clone());
    }

    let restart_required =
        updated.tls.enabled != state.tls_active || (updated.tls.enabled && updated.tls != prev_tls);
    let auto_restarting = if restart_required {
        state.schedule_systemd_restart("HTTPS/TLS configuration updated")
    } else {
        false
    };

    info!(
        tls_enabled = updated.tls.enabled,
        tls_mode = ?updated.tls.mode,
        restart_required,
        auto_restarting,
        "updated HTTPS/TLS configuration"
    );

    Ok(Json(TlsUpdateResp {
        settings: updated,
        tls_active: state.tls_active,
        restart_required,
        auto_restarting,
    }))
}

async fn download_tls_cert(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<(HeaderMap, String), (StatusCode, Json<ErrorBody>)> {
    let tls_cfg = state
        .store
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?
        .load_settings()
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .tls;

    let cert_pem = tls::active_cert_pem(&tls_cfg, &state.data_dir)
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/x-pem-file"),
    );
    headers.insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"sprinklrs.crt\""),
    );
    Ok((headers, cert_pem))
}

#[derive(Deserialize)]
struct WaterScaleReq {
    scale_pct: u16,
}

async fn update_water_scale(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<WaterScaleReq>,
) -> ApiResult<SystemSettings> {
    let clamped = req.scale_pct.clamp(10, 200);
    let updated = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let mut settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings.manual_water_scale_pct = clamped;
        store
            .save_settings(&settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(updated.clone());
    }
    state.record_event(
        "info",
        "schedule",
        format!("Updated global manual water scale to {clamped}%"),
    );
    state.broadcast_snapshot();
    Ok(Json(updated))
}

#[derive(Deserialize)]
struct WaterTariffReq {
    water_cost_per_kl: f64,
    #[serde(default)]
    currency_symbol: Option<String>,
}

async fn update_water_tariff(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<WaterTariffReq>,
) -> ApiResult<SystemSettings> {
    if !req.water_cost_per_kl.is_finite() || req.water_cost_per_kl < 0.0 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "water tariff must be >= 0",
        ));
    }
    let updated = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let mut settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings.water_cost_per_kl = req.water_cost_per_kl;
        if let Some(sym) = req.currency_symbol {
            let trimmed = sym.trim();
            if !trimmed.is_empty() && trimmed.len() <= 6 {
                settings.currency_symbol = trimmed.to_string();
            }
        }
        store
            .save_settings(&settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        settings
    };
    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(updated.clone());
    }
    Ok(Json(updated))
}

// ---- Config Backup & Restore ----

async fn download_config_backup(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<(HeaderMap, String), (StatusCode, Json<ErrorBody>)> {
    let total = state.total_zones();
    let backup = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        let settings = store
            .load_settings()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let zones = store
            .list_zones_up_to(total)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let programs = store
            .list_programs()
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        ConfigBackup {
            format_version: 1,
            exported_at: Timestamp::now(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            settings,
            zones,
            programs,
        }
    };

    let json = serde_json::to_string_pretty(&backup)
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let date_tag = jiff::tz::Offset::UTC
        .to_datetime(Timestamp::now())
        .date()
        .to_string();
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Ok(hv) = HeaderValue::from_str(&format!(
        "attachment; filename=\"sprinklrs-backup-{date_tag}.json\""
    )) {
        headers.insert(CONTENT_DISPOSITION, hv);
    }
    Ok((headers, json))
}

#[derive(Serialize)]
struct RestoreBackupResp {
    zones_restored: usize,
    programs_restored: usize,
    num_boards: usize,
}

async fn restore_config_backup(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(mut backup): Json<ConfigBackup>,
) -> ApiResult<RestoreBackupResp> {
    if backup.format_version != 1 {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            format!(
                "unsupported backup format_version {}",
                backup.format_version
            ),
        ));
    }
    if backup.zones.is_empty() {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "backup file contains no zones",
        ));
    }

    backup.settings.num_boards = backup.settings.num_boards.clamp(1, 9);
    backup.settings.manual_water_scale_pct = backup.settings.manual_water_scale_pct.clamp(10, 200);
    if !backup.settings.sensors.flow_pulses_per_liter.is_finite()
        || backup.settings.sensors.flow_pulses_per_liter < 1.0
    {
        backup.settings.sensors.flow_pulses_per_liter = 450.0;
    }

    // Safely de-energize all valves before applying restored configuration
    state.emergency_all_off();

    let num_boards = backup.settings.num_boards;
    let total_zones = num_boards * 8;
    state
        .driver
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "driver lock"))?
        .resize_boards(num_boards)
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if let Ok(mut hw) = state.hw_config.lock() {
        hw.num_boards = num_boards;
    }

    let (zones, programs) = {
        let store = state
            .store
            .lock()
            .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?;
        store
            .save_settings(&backup.settings)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        store
            .upsert_zones_bulk(&backup.zones)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let zones = store
            .ensure_default_zones(total_zones)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let programs = store
            .replace_all_programs(&backup.programs)
            .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        (zones, programs)
    };

    if let Ok(mut eng) = state.engine.lock() {
        eng.set_settings(backup.settings.clone());
        eng.set_zones(zones.clone());
        eng.set_programs(programs.clone());
    }
    reload_sensor_driver(&state, &backup.settings.sensors);

    state.record_event(
        "info",
        "system",
        format!(
            "Restored configuration backup ({} zones, {} programs, {} board{})",
            zones.len(),
            programs.len(),
            num_boards,
            if num_boards == 1 { "" } else { "s" }
        ),
    );
    state.broadcast_snapshot();

    Ok(Json(RestoreBackupResp {
        zones_restored: zones.len(),
        programs_restored: programs.len(),
        num_boards,
    }))
}

// ---- System Diagnostics, GPIO Inspector & Live Event Log ----

#[derive(Deserialize)]
struct EventsQuery {
    limit: Option<usize>,
}

async fn list_events(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<EventsQuery>,
) -> ApiResult<Vec<EventLogEntry>> {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let events = state
        .store
        .lock()
        .map_err(|_| api_err(StatusCode::INTERNAL_SERVER_ERROR, "store lock"))?
        .list_events(limit)
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(events))
}

async fn get_system_info(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<SystemInfoResponse> {
    Json(collect_system_info(&state).await)
}

// ---- Signed Auto-Updater ----

#[derive(Serialize)]
struct ReleaseSummary {
    version: String,
    title: String,
    published_at: Option<String>,
    notes: String,
    html_url: String,
}

#[derive(Serialize)]
struct UpdaterStatusResp {
    current_version: &'static str,
    latest_version: Option<String>,
    latest_release: Option<ReleaseSummary>,
    rollback_available: bool,
    rollback_version: Option<String>,
    repo: &'static str,
    token_configured: bool,
    state: UpdateState,
}

async fn build_updater_status(state: &Arc<AppState>) -> UpdaterStatusResp {
    let latest_rel = state.latest_release.read().await.clone();
    let latest_version = latest_rel.as_ref().map(|r| r.tag_name.clone());
    let latest_release = latest_rel.map(|r| ReleaseSummary {
        version: r.tag_name,
        title: r.name,
        published_at: r.published_at,
        notes: r.notes,
        html_url: r.html_url,
    });
    let (rollback_available, rollback_version) = std::env::current_exe()
        .ok()
        .map(|p| sprinklrs_updater::swap::rollback_info(&p))
        .unwrap_or((false, None));

    UpdaterStatusResp {
        current_version: env!("CARGO_PKG_VERSION"),
        latest_version,
        latest_release,
        rollback_available,
        rollback_version,
        repo: sprinklrs_updater::GITHUB_REPO,
        token_configured: state.github_token.as_deref().is_some_and(|t| !t.is_empty()),
        state: state.update_state.read().await.clone(),
    }
}

async fn get_updater(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<UpdaterStatusResp> {
    Json(build_updater_status(&state).await)
}

pub async fn perform_update_check(state: &Arc<AppState>) -> UpdateState {
    *state.update_state.write().await = UpdateState::Checking;
    let cfg = state.updater_config();
    let current = env!("CARGO_PKG_VERSION").to_string();

    let next = match fetch_latest_release(&cfg).await {
        Ok(rel) => {
            let newer = is_newer_version(&current, &rel.tag_name);
            let st = if newer {
                UpdateState::Available {
                    current,
                    latest: rel.tag_name.clone(),
                    html_url: rel.html_url.clone(),
                }
            } else {
                UpdateState::UpToDate { current }
            };
            // Always cache the latest release metadata so the UI can display release notes.
            *state.latest_release.write().await = Some(rel);
            st
        }
        Err(err) => {
            warn!(%err, "GitHub release check failed");
            UpdateState::Failed {
                reason: err.to_string(),
            }
        }
    };

    *state.update_state.write().await = next.clone();
    next
}

pub async fn perform_update_install(state: &Arc<AppState>) -> UpdateState {
    let release = state.latest_release.read().await.clone();
    let Some(rel) = release else {
        return UpdateState::Failed {
            reason: "no available release cached; check for updates first".into(),
        };
    };
    if !is_newer_version(env!("CARGO_PKG_VERSION"), &rel.tag_name) {
        return UpdateState::UpToDate {
            current: env!("CARGO_PKG_VERSION").to_string(),
        };
    }

    *state.update_state.write().await = UpdateState::Downloading {
        version: rel.tag_name.clone(),
    };

    let cfg = state.updater_config();
    // Prefer staging beside the running binary (same mount point for atomic rename under systemd);
    // fall back to `data_dir/updates` if the executable parent cannot be resolved.
    let staging_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| state.data_dir.join("updates"));

    match download_and_verify_release(&cfg, &rel, RELEASE_PUBLIC_KEY_HEX, &staging_dir).await {
        Ok(staged_path) => {
            *state.staged_update.write().await = Some((rel.tag_name.clone(), staged_path));
            let active_count = state
                .driver
                .lock()
                .map(|d| d.active_zones().len())
                .unwrap_or(0);
            if active_count > 0 {
                let st = UpdateState::DeferredValvesActive {
                    version: rel.tag_name,
                };
                *state.update_state.write().await = st.clone();
                st
            } else {
                state.try_apply_deferred_update().await;
                state.update_state.read().await.clone()
            }
        }
        Err(err) => {
            let st = UpdateState::Failed {
                reason: err.to_string(),
            };
            *state.update_state.write().await = st.clone();
            st
        }
    }
}

async fn check_updater(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<UpdaterStatusResp> {
    let _ = perform_update_check(&state).await;
    Json(build_updater_status(&state).await)
}

async fn install_updater(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<UpdaterStatusResp> {
    let _ = perform_update_install(&state).await;
    Json(build_updater_status(&state).await)
}

async fn rollback_updater(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> ApiResult<UpdaterStatusResp> {
    let active_count = state
        .driver
        .lock()
        .map(|d| d.active_zones().len())
        .unwrap_or(1);
    let current_bin = std::env::current_exe()
        .map_err(|e| api_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let restored_ver = sprinklrs_updater::swap::rollback_binary(&current_bin, active_count)
        .map_err(|e| api_err(StatusCode::CONFLICT, e.to_string()))?;

    let label = restored_ver.unwrap_or_else(|| "previous version".to_string());
    let st = UpdateState::ReadyToRestart {
        version: label.clone(),
    };
    *state.update_state.write().await = st;
    state.record_event("warn", "system", format!("Rolled back binary to {label}"));
    let _ = state.schedule_systemd_restart("launch rolled-back binary");
    Ok(Json(build_updater_status(&state).await))
}

// ---- Dry-Run Sensor Simulation ----

#[derive(Deserialize)]
struct SimulateSensorsReq {
    rain_detected: bool,
    soil_wet: bool,
    flow_rate_lpm: f64,
}

async fn simulate_sensors(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<SimulateSensorsReq>,
) -> ApiResult<ControllerSnapshot> {
    if !state.dry_run {
        return Err(api_err(
            StatusCode::FORBIDDEN,
            "sensor simulation is only available in --dry-run mode",
        ));
    }
    if let Ok(mut sensors) = state.sensors.lock() {
        sensors.inject_simulated(req.rain_detected, req.soil_wet, req.flow_rate_lpm);
    }
    Ok(Json(state.current_snapshot()))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;
    use std::time::Instant;

    use axum::body::Body;
    use axum::http::{Method, Request};
    use http_body_util::BodyExt;
    use sprinklrs_core::model::{ProgramRepeat, ScheduleCadence, StartTrigger, ZoneCategory};
    use sprinklrs_core::scheduler::IrrigationEngine;
    use sprinklrs_core::storage::Store;
    use sprinklrs_hardware::sensors::SimulatedSensors;
    use sprinklrs_hardware::simulator::DryRunDriver;
    use sprinklrs_hardware::HardwareConfig;
    use tokio::sync::{broadcast, RwLock};
    use tower::ServiceExt;

    use super::*;

    fn test_app() -> (Router, Arc<AppState>, std::path::PathBuf) {
        crate::tls::install_crypto_provider();
        let data_dir = std::env::temp_dir().join(format!(
            "sprinklrs-api-test-{}-{}",
            std::process::id(),
            &generate_secret_token()[..8]
        ));
        std::fs::create_dir_all(&data_dir).unwrap();

        let store = Store::open_in_memory().unwrap();
        let hw_config = HardwareConfig::default();
        let zones = store.ensure_default_zones(hw_config.total_zones()).unwrap();
        let settings = store.load_settings().unwrap();
        let driver = DryRunDriver::new(&hw_config);
        let engine = IrrigationEngine::new(zones, vec![], settings);
        let (ws_tx, _) = broadcast::channel(32);

        let state = Arc::new(AppState {
            started_at: Instant::now(),
            dry_run: true,
            tls_active: false,
            data_dir: data_dir.clone(),
            hw_config: Mutex::new(hw_config),
            github_token: None,
            driver: Mutex::new(Box::new(driver)),
            sensors: Mutex::new(Box::new(SimulatedSensors::new())),
            last_sensor_readings: Mutex::new(SensorReadings::default()),
            engine: Mutex::new(engine),
            store: Mutex::new(store),
            weather_cache: RwLock::new(None),
            update_state: RwLock::new(UpdateState::Idle),
            latest_release: RwLock::new(None),
            staged_update: RwLock::new(None),
            ws_tx,
            mqtt_connected: AtomicBool::new(false),
            mqtt_last_error: RwLock::new(None),
        });

        let app = router(Arc::clone(&state));
        (app, state, data_dir)
    }

    async fn send_json(
        app: &Router,
        method: Method,
        uri: &str,
        cookie: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, HeaderMap, String) {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(c) = cookie {
            builder = builder.header("cookie", c);
        }
        let req = if let Some(json) = body {
            builder
                .header("content-type", "application/json")
                .body(Body::from(json.to_string()))
                .unwrap()
        } else {
            builder.body(Body::empty()).unwrap()
        };
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    fn extract_cookie(headers: &HeaderMap) -> String {
        headers
            .get(SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .expect("Set-Cookie header must be present")
            .to_string()
    }

    #[tokio::test]
    async fn api_end_to_end_auth_scheduling_persistence_backup_and_csv() {
        let (app, state, data_dir) = test_app();

        // 1. Public health works; protected status requires auth
        let (st, _, _) = send_json(&app, Method::GET, "/api/health", None, None).await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, _) = send_json(&app, Method::GET, "/api/status", None, None).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);

        // 2. First-run admin setup issues HttpOnly cookie
        let (st, hdrs, _) = send_json(
            &app,
            Method::POST,
            "/api/auth/setup",
            None,
            Some(serde_json::json!({"username": "admin", "password": "initial-password-123"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let old_cookie = extract_cookie(&hdrs);

        // 3. Change admin password invalidates old session and returns new session
        let (st, hdrs, _) = send_json(
            &app,
            Method::POST,
            "/api/auth/change-password",
            Some(&old_cookie),
            Some(serde_json::json!({
                "current_password": "initial-password-123",
                "new_password": "updated-password-456"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let cookie = extract_cookie(&hdrs);

        let (st, _, _) = send_json(&app, Method::GET, "/api/status", Some(&old_cookie), None).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
        let (st, _, _) = send_json(&app, Method::GET, "/api/status", Some(&cookie), None).await;
        assert_eq!(st, StatusCode::OK);

        // 4. Bulk zone save with category + expected flow + overrides
        let mut z1 = ZoneConfig::default_for(1);
        z1.name = "Front Lawn".into();
        z1.category = ZoneCategory::Lawn;
        z1.expected_flow_lpm = Some(14.5);
        z1.ignore_weather = false;
        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            "/api/zones",
            Some(&cookie),
            Some(serde_json::to_value(vec![z1]).unwrap()),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        // 5. Create and edit program with extra starts + repeat
        let prog = Program {
            id: 0,
            name: "Germination".into(),
            enabled: true,
            cadence: ScheduleCadence::Weekly {
                days_mask: 0b111_1111,
            },
            start: StartTrigger::FixedTime { hour: 7, minute: 0 },
            extra_starts: vec![StartTrigger::FixedTime {
                hour: 18,
                minute: 0,
            }],
            repeat: Some(ProgramRepeat {
                count: 1,
                interval_minutes: 240,
            }),
            cycle_soak: None,
            use_weather: true,
            steps: vec![ProgramStep {
                zone_id: ZoneId(1),
                duration_secs: 300,
            }],
        };
        let (st, _, body) = send_json(
            &app,
            Method::POST,
            "/api/programs",
            Some(&cookie),
            Some(serde_json::to_value(&prog).unwrap()),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let mut created: Program = serde_json::from_str(&body).unwrap();
        created.name = "Germination Updated".into();
        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            &format!("/api/programs/{}", created.id),
            Some(&cookie),
            Some(serde_json::to_value(&created).unwrap()),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        // 6. Global water scale, standby pause, and rain delay persist to SQLite
        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            "/api/settings/water-scale",
            Some(&cookie),
            Some(serde_json::json!({"scale_pct": 125})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, _) =
            send_json(&app, Method::POST, "/api/queue/pause", Some(&cookie), None).await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, _) = send_json(
            &app,
            Method::POST,
            "/api/queue/rain-delay",
            Some(&cookie),
            Some(serde_json::json!({"hours": 24})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        let persisted = state.store.lock().unwrap().load_runtime_state().unwrap();
        assert!(persisted.paused);
        assert!(persisted.rain_delay_until.is_some());

        // 7. Walk-test & run-once queueing
        let (st, _, body) = send_json(
            &app,
            Method::POST,
            "/api/queue/walk-test",
            Some(&cookie),
            Some(serde_json::json!({"duration_secs": 90})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let snap: ControllerSnapshot = serde_json::from_str(&body).unwrap();
        assert_eq!(snap.queue.len(), 8);
        assert!(snap.next_scheduled_run.is_some());

        // 8. Sensor validation rejects invalid pulse rate, pin conflicts, and OSPi reserved pins,
        //    but allows flow meter on GPIO 14 when rain sensor is disabled.
        let bad_sensors = SensorSettings {
            flow_pulses_per_liter: 0.2,
            ..SensorSettings::default()
        };
        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            "/api/settings/sensors",
            Some(&cookie),
            Some(serde_json::to_value(&bad_sensors).unwrap()),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let conflict_sensors = SensorSettings {
            rain_enabled: true,
            rain_gpio_pin: 14,
            flow_enabled: true,
            flow_gpio_pin: 14,
            ..SensorSettings::default()
        };
        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            "/api/settings/sensors",
            Some(&cookie),
            Some(serde_json::to_value(&conflict_sensors).unwrap()),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let reserved_pin_sensors = SensorSettings {
            flow_enabled: true,
            flow_gpio_pin: 17,
            ..SensorSettings::default()
        };
        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            "/api/settings/sensors",
            Some(&cookie),
            Some(serde_json::to_value(&reserved_pin_sensors).unwrap()),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let flow_on_gpio14 = SensorSettings {
            rain_enabled: false,
            rain_gpio_pin: 14,
            flow_enabled: true,
            flow_gpio_pin: 14,
            flow_pulses_per_liter: 450.0,
            ..SensorSettings::default()
        };
        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            "/api/settings/sensors",
            Some(&cookie),
            Some(serde_json::to_value(&flow_on_gpio14).unwrap()),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        // 9. TLS endpoint rejects bad custom PEM and generates self-signed cert cleanly
        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            "/api/settings/tls",
            Some(&cookie),
            Some(serde_json::json!({
                "enabled": true,
                "mode": "custom",
                "custom_cert_pem": "invalid",
                "custom_key_pem": "invalid"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let (st, _, _) = send_json(
            &app,
            Method::PUT,
            "/api/settings/tls",
            Some(&cookie),
            Some(serde_json::json!({
                "enabled": true,
                "mode": "self_signed"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, cert_pem) = send_json(
            &app,
            Method::GET,
            "/api/settings/tls/cert",
            Some(&cookie),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(cert_pem.contains("BEGIN CERTIFICATE"));

        // 10. Config backup & restore round-trip
        let (st, _, backup_body) =
            send_json(&app, Method::GET, "/api/config/backup", Some(&cookie), None).await;
        assert_eq!(st, StatusCode::OK);
        let backup_val: serde_json::Value = serde_json::from_str(&backup_body).unwrap();
        let (st, _, _) = send_json(
            &app,
            Method::POST,
            "/api/config/restore",
            Some(&cookie),
            Some(backup_val),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        // 11. CSV export & activity log endpoints
        let (st, _, csv_body) = send_json(
            &app,
            Method::GET,
            "/api/analytics/export.csv?days=14",
            Some(&cookie),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(csv_body.starts_with("id,started_local,ended_local,"));

        let (st, _, ev_body) = send_json(
            &app,
            Method::GET,
            "/api/events?limit=50",
            Some(&cookie),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let events: Vec<EventLogEntry> = serde_json::from_str(&ev_body).unwrap();
        assert!(!events.is_empty());

        // 12. Updater status exposes latest release notes & rollback metadata
        *state.latest_release.write().await = Some(sprinklrs_updater::ReleaseInfo {
            tag_name: "v9.9.9".into(),
            name: "sprinklrs v9.9.9".into(),
            published_at: Some("2026-11-30T00:00:00Z".into()),
            html_url: "https://github.com/Krazy998/sprinklrs/releases/tag/v9.9.9".into(),
            notes: "### New Features\n- Redesigned Software Updates UX".into(),
            binary_asset_api_url: "https://api.github.com/assets/1".into(),
            sha256_asset_api_url: "https://api.github.com/assets/2".into(),
            sig_asset_api_url: "https://api.github.com/assets/3".into(),
        });
        let (st, _, upd_body) =
            send_json(&app, Method::GET, "/api/updater", Some(&cookie), None).await;
        assert_eq!(st, StatusCode::OK);
        let upd: serde_json::Value = serde_json::from_str(&upd_body).unwrap();
        assert_eq!(upd["latest_version"], "v9.9.9");
        assert_eq!(upd["latest_release"]["title"], "sprinklrs v9.9.9");
        assert!(upd["latest_release"]["notes"]
            .as_str()
            .unwrap()
            .contains("Redesigned Software Updates UX"));
        assert!(upd["rollback_available"].is_boolean());

        let _ = std::fs::remove_dir_all(&data_dir);
    }
}
