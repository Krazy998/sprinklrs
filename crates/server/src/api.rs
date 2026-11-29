use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use chrono::Utc;
use serde::Serialize;
use sprinklrs_core::model::ControllerSnapshot;
use tower_http::trace::TraceLayer;

use crate::{assets, AppState};

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    version: &'static str,
    dry_run: bool,
    db_ok: bool,
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/status", get(status))
        .fallback(assets::static_handler)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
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
    })
}

async fn status(State(state): State<Arc<AppState>>) -> Json<ControllerSnapshot> {
    let active_zones = state
        .driver
        .lock()
        .map(|drv| drv.active_zones())
        .unwrap_or_default();

    Json(ControllerSnapshot {
        timestamp: Utc::now(),
        dry_run: state.dry_run,
        paused: false,
        rain_delay_until: None,
        active_zones,
        weather_scale_pct: 100,
    })
}
