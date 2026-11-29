use axum::http::{header, StatusCode, Uri};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct Assets;

/// Serves the embedded Svelte PWA assets with SPA fallback to `index.html`.
pub async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let requested = if path.is_empty() { "index.html" } else { path };

    if let Some(content) = Assets::get(requested) {
        return asset_response(requested, content.data.into_owned());
    }

    // SPA fallback for client-side routes
    if let Some(index) = Assets::get("index.html") {
        return asset_response("index.html", index.data.into_owned());
    }

    (
        StatusCode::OK,
        Html(
            "<!doctype html><html><head><title>sprinklrs</title></head><body>\
             <h1>sprinklrs backend running</h1>\
             <p>Frontend assets are not built yet. Run <code>npm --prefix web install &amp;&amp; npm --prefix web run build</code> and rebuild.</p>\
             </body></html>",
        ),
    )
        .into_response()
}

fn asset_response(path: &str, bytes: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    ([(header::CONTENT_TYPE, mime.as_ref())], bytes).into_response()
}
