//! Keeps sealed vaults for several devices and shows a page that opens them in
//! the browser. It has no key and no code that could open one.
mod store;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use http_body_util::BodyExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use store::{Put, Store, hash, is_id};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

pub struct Settings {
    /// Whoever knows it may put new vaults here.
    pub password: String,
    pub data: PathBuf,
    /// Bytes of one version.
    pub largest: usize,
    pub keep: usize,
    /// Also show the page for the browser.
    pub page: bool,
}
struct Server {
    password: [u8; 32],
    largest: usize,
    store: Store,
    /// Wrong passwords in the last minute.
    wrong: Mutex<Vec<Instant>>,
    /// Vaults are held in memory while they come and go.
    room: Semaphore,
}
type Shared = Arc<Server>;

pub fn router(s: Settings) -> std::io::Result<Router> {
    let state = Arc::new(Server {
        password: hash(s.password.as_bytes()),
        largest: s.largest,
        store: Store::new(s.data, s.keep)?,
        wrong: Default::default(),
        room: Semaphore::new(3),
    });
    let mut r = Router::new()
        .route("/gesund", get(|| async { "gut" }))
        .route("/v1/tresor/{id}", any(vault));
    if s.page {
        r = r.route("/", get(page)).route("/{name}", get(page))
    }
    Ok(r.layer(middleware::from_fn(strict)).with_state(state))
}
/// Nothing from elsewhere, nothing to elsewhere, nobody around it.
const RULES: [(&str, &str); 8] = [
    (
        "content-security-policy",
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; \
         style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    ),
    ("x-frame-options", "DENY"),
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "no-referrer"),
    ("cross-origin-opener-policy", "same-origin"),
    ("cross-origin-resource-policy", "same-origin"),
    (
        "permissions-policy",
        "camera=(), microphone=(), geolocation=(), payment=(), usb=(), display-capture=()",
    ),
    ("strict-transport-security", "max-age=31536000"),
];
async fn strict(r: Request, next: Next) -> Response {
    let mut r = next.run(r).await;
    let h = r.headers_mut();
    for (name, value) in RULES {
        h.insert(name, HeaderValue::from_static(value));
    }
    h.entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    r
}
macro_rules! files {
    ($($name:literal $from:literal $kind:literal),* $(,)?) => {
        &[$(($name, $kind, include_bytes!(concat!($from, $name)))),*]
    };
}
const FILES: &[(&str, &str, &[u8])] = files![
    "index.html" "../seite/" "text/html; charset=utf-8",
    "app.js" "../seite/" "text/javascript; charset=utf-8",
    "worker.js" "../seite/" "text/javascript; charset=utf-8",
    "texte.js" "../seite/" "text/javascript; charset=utf-8",
    "vault.js" "../seite/" "text/javascript; charset=utf-8",
    "vault_bg.wasm.gz" "../seite/" "application/wasm",
    "style.css" "../seite/" "text/css; charset=utf-8",
    "symbol.png" "../seite/" "image/png",
    "lucide.ttf" "../../desktop/assets/" "font/ttf",
    "Inter-Regular.ttf" "../../desktop/assets/" "font/ttf",
    "Inter-SemiBold.ttf" "../../desktop/assets/" "font/ttf",
    "PlexMono-Regular.ttf" "../../desktop/assets/" "font/ttf",
    "Spectral-Bold.ttf" "../../desktop/assets/" "font/ttf",
];
async fn page(name: Option<Path<String>>, headers: HeaderMap) -> Response {
    let name = name.map_or("index.html".into(), |n| n.0);
    let Some((file, kind, data)) = FILES.iter().find(|f| f.0.trim_end_matches(".gz") == name)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let etag = format!("\"{}\"", hex::encode(&hash(data)[..12]));
    // Always asked for, so that nobody runs yesterday's page.
    let head = [
        (header::CONTENT_TYPE, kind.to_string()),
        (header::CACHE_CONTROL, "no-cache".into()),
        (header::ETAG, etag.clone()),
    ];
    if text(&headers, "if-none-match") == Some(&etag) {
        return (StatusCode::NOT_MODIFIED, head).into_response();
    }
    let mut r = (head, *data).into_response();
    if file.ends_with(".gz") {
        // Every browser that can run it can unpack it.
        let gzip = HeaderValue::from_static("gzip");
        r.headers_mut().insert(header::CONTENT_ENCODING, gzip);
    }
    r
}
fn text<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name)?.to_str().ok()
}
impl Server {
    /// The password for new vaults, with few guesses for everybody together.
    fn may_create(&self, h: &HeaderMap) -> Result<(), StatusCode> {
        let given = text(h, "x-wyrmvault-kennwort").and_then(|w| hex::decode(w).ok());
        let mut wrong = self.wrong.lock().unwrap_or_else(|e| e.into_inner());
        wrong.retain(|w| w.elapsed() < Duration::from_secs(60));
        if wrong.len() >= 10 {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        let right = given.is_some_and(|g| hash(&g).ct_eq(&self.password).into());
        if !right {
            wrong.push(Instant::now());
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(())
    }
}
/// Not in the way of others while the disk works.
async fn work<T: Send + 'static>(
    s: &Shared,
    f: impl FnOnce(&Store) -> std::io::Result<T> + Send + 'static,
) -> Result<T, StatusCode> {
    let s = s.clone();
    let done = tokio::task::spawn_blocking(move || f(&s.store)).await;
    done.map_err(std::io::Error::other)
        .and_then(|r| r)
        .map_err(|e| {
            eprintln!("WyrmVault · {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        })
}
async fn vault(State(s): State<Shared>, Path(id): Path<String>, r: Request) -> Response {
    let (head, mut body) = r.into_parts();
    let most = s.largest * 2;
    match answer(s, id, head, &mut body).await {
        Ok(r) => r,
        Err(e) => {
            // Who is still sending would only see a broken connection and
            // never the reason.
            let _ = tokio::time::timeout(Duration::from_secs(30), rest(&mut body, most)).await;
            e.into_response()
        }
    }
}
/// Thrown away as it comes.
async fn rest(body: &mut Body, most: usize) {
    let mut seen = 0;
    while let Some(Ok(f)) = body.frame().await {
        seen += f.data_ref().map_or(0, |d| d.len());
        if seen > most {
            return;
        }
    }
}
async fn answer(
    s: Shared,
    id: String,
    head: Parts,
    body: &mut Body,
) -> Result<Response, StatusCode> {
    let h = &head.headers;
    let token = text(h, "authorization").and_then(|a| a.strip_prefix("Bearer "));
    let token = token
        .filter(|t| t.len() == 64)
        .unwrap_or_default()
        .to_owned();
    if !is_id(&id) || token.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    // Before anything of the body is read.
    let new = head.method == Method::PUT && text(h, "if-none-match") == Some("*");
    if new {
        s.may_create(h)?
    } else {
        let (id, token) = (id.clone(), token.clone());
        if !work(&s, move |d| Ok(d.allowed(&id, &token))).await? {
            return Err(StatusCode::NOT_FOUND);
        }
    }
    let busy = StatusCode::SERVICE_UNAVAILABLE;
    let wait = Duration::from_secs(20);
    let _room = tokio::time::timeout(wait, s.room.acquire()).await;
    let _room = _room.map_err(|_| busy)?.map_err(|_| busy)?;
    match head.method {
        Method::GET => {
            let now = work(&s, move |d| d.get(&id)).await?;
            let (etag, data) = now.ok_or(StatusCode::NOT_FOUND)?;
            if text(h, "if-none-match") == Some(&etag) {
                return Ok((StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response());
            }
            let kind = "application/octet-stream".to_owned();
            Ok(([(header::ETAG, etag), (header::CONTENT_TYPE, kind)], data).into_response())
        }
        Method::PUT => {
            // Some proxies call it weak when they pass it on.
            let known = text(h, "if-match").map(|k| k.trim_start_matches("W/").to_owned());
            if !new && known.is_none() {
                return Err(StatusCode::PRECONDITION_REQUIRED);
            }
            let data = read(h, body, s.largest).await?;
            let done = work(&s, move |d| match known {
                Some(k) if !new => d.put(&id, &k, &data),
                _ => d.create(&id, &token, &data),
            });
            match done.await? {
                Put::Done(etag) => Ok((StatusCode::OK, [(header::ETAG, etag)]).into_response()),
                Put::Stale => Err(StatusCode::PRECONDITION_FAILED),
                Put::Gone => Err(StatusCode::NOT_FOUND),
            }
        }
        Method::DELETE => {
            work(&s, move |d| d.remove(&id)).await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        _ => Err(StatusCode::METHOD_NOT_ALLOWED),
    }
}
async fn read(h: &HeaderMap, body: &mut Body, largest: usize) -> Result<Vec<u8>, StatusCode> {
    let large = StatusCode::PAYLOAD_TOO_LARGE;
    let said = text(h, "content-length").and_then(|l| l.parse::<usize>().ok());
    if said.is_some_and(|l| l > largest) {
        return Err(large);
    }
    let all = async {
        let mut all = vec![];
        while let Some(f) = body.frame().await {
            let f = f.map_err(|_| StatusCode::BAD_REQUEST)?;
            let Some(d) = f.data_ref() else { continue };
            if all.len() + d.len() > largest {
                return Err(large);
            }
            all.extend_from_slice(d)
        }
        Ok(all)
    };
    let all = tokio::time::timeout(Duration::from_secs(90), all).await;
    let all = all.map_err(|_| StatusCode::REQUEST_TIMEOUT)??;
    // Whatever this is, it is no vault of ours.
    match all.starts_with(b"WVS1") {
        true => Ok(all),
        false => Err(StatusCode::BAD_REQUEST),
    }
}
