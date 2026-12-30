//! Keeps sealed vaults for several devices and shows a page that opens them in
//! the browser. It has no key and no code that could open one.
mod people;
mod store;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use http_body_util::BodyExt;
use people::{No, Record, Why};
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
    /// Wrong passwords in the last minute, and for whom.
    wrong: Mutex<Vec<(Instant, String)>>,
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
        .route("/v1/tresor/{id}", any(vault))
        .route("/v1/teilen/{id}", get(ticket).put(offer).delete(ticket))
        .route("/v1/stand", get(state_of))
        .route("/v1/anmelden", post(log_in))
        .route("/v1/konten", get(people).delete(dismiss))
        .route("/v1/einladung", get(invited).post(invite).delete(uninvite));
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
    "teile.js" "../seite/" "text/javascript; charset=utf-8",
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
/// Guesses in a minute for one name, and for all names together.
const FOR_ONE: usize = 10;
const FOR_ALL: usize = 100;
impl Server {
    fn guess(
        &self,
        who: &str,
        right: impl FnOnce() -> Result<bool, StatusCode>,
    ) -> Result<(), StatusCode> {
        let mut wrong = self.wrong.lock().unwrap_or_else(|e| e.into_inner());
        wrong.retain(|w| w.0.elapsed() < Duration::from_secs(60));
        let same = wrong.iter().filter(|w| w.1 == who).count();
        if same >= FOR_ONE || wrong.len() >= FOR_ALL {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        if !right()? {
            wrong.push((Instant::now(), who.into()));
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(())
    }
    /// The password for new vaults, with few guesses for everybody together.
    fn may_create(&self, h: &HeaderMap) -> Result<(), StatusCode> {
        let given = text(h, "x-wyrmvault-kennwort").and_then(|w| hex::decode(w).ok());
        self.guess("", || {
            Ok(given.is_some_and(|g| hash(&g).ct_eq(&self.password).into()))
        })
    }
    /// What comes with a vault about its owner, and why that may be new.
    fn who(&self, h: &HeaderMap) -> Result<store::Who, StatusCode> {
        let Some(r) = h.get("x-wyrmvault-konto") else {
            return Ok(None);
        };
        let r = r.to_str().ok().and_then(Record::read);
        let r = r.ok_or(StatusCode::BAD_REQUEST)?;
        let why = if let Some(i) = text(h, "x-wyrmvault-einladung") {
            Why::Invited(i.into())
        } else if h.contains_key("x-wyrmvault-kennwort") {
            self.may_create(h)?;
            Why::First
        } else {
            Why::Nothing
        };
        Ok(Some((r, why)))
    }
}
/// Who is asking, by name and password.
async fn person(s: &Shared, h: &HeaderMap) -> Result<people::Person, StatusCode> {
    named(s, text(h, "authorization")).await
}
/// The same for requests that already say to which vault they go.
async fn member(s: &Shared, h: &HeaderMap) -> Result<(), StatusCode> {
    named(s, text(h, "x-wyrmvault-mitglied")).await.map(|_| ())
}
async fn named(s: &Shared, given: Option<&str>) -> Result<people::Person, StatusCode> {
    let no = StatusCode::UNAUTHORIZED;
    let given = given.and_then(|a| a.strip_prefix("Konto "));
    let (name, login) = given.and_then(|g| g.split_once('.')).ok_or(no)?;
    let name = people::name(name).ok_or(no)?;
    let (n, l) = (name.clone(), login.to_owned());
    let found = work(s, move |d| d.log_in(&n, &l)).await?;
    s.guess(&name, || Ok(found.is_some()))?;
    found.ok_or(no)
}
async fn admin(s: &Shared, h: &HeaderMap) -> Result<(), StatusCode> {
    match person(s, h).await?.admin {
        true => Ok(()),
        false => Err(StatusCode::FORBIDDEN),
    }
}
fn json(v: serde_json::Value) -> Response {
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (kind, v.to_string()).into_response()
}
fn no(n: No) -> StatusCode {
    match n {
        No::Taken => StatusCode::CONFLICT,
        No::Closed => StatusCode::FORBIDDEN,
        No::Expired => StatusCode::GONE,
    }
}
/// Whether the page has to offer the very first account.
async fn state_of(State(s): State<Shared>) -> Result<Response, StatusCode> {
    let new = work(&s, |d| d.is_new()).await?;
    Ok(json(serde_json::json!({ "neu": new })))
}
async fn log_in(State(s): State<Shared>, h: HeaderMap) -> Result<Response, StatusCode> {
    let p = person(&s, &h).await?;
    let admin = if p.admin { "1" } else { "0" };
    Ok(([("x-wyrmvault-verwalter", admin)], p.wrapped).into_response())
}
async fn people(State(s): State<Shared>, h: HeaderMap) -> Result<Response, StatusCode> {
    admin(&s, &h).await?;
    let (p, i) = work(&s, |d| Ok((d.people()?, d.invitations()?))).await?;
    let p = p
        .iter()
        .map(|p| serde_json::json!({ "name": p.name, "verwalter": p.admin, "seit": p.since }));
    let i = i
        .iter()
        .map(|(id, i)| serde_json::json!({ "id": id, "name": i.name, "bis": i.until }));
    let (p, i): (Vec<_>, Vec<_>) = (p.collect(), i.collect());
    Ok(json(serde_json::json!({ "konten": p, "einladungen": i })))
}
/// The name it is about, as in the other headers.
fn about(h: &HeaderMap) -> Result<String, StatusCode> {
    let n = text(h, "x-wyrmvault-name").and_then(people::name);
    n.ok_or(StatusCode::BAD_REQUEST)
}
async fn dismiss(State(s): State<Shared>, h: HeaderMap) -> Result<StatusCode, StatusCode> {
    admin(&s, &h).await?;
    let n = about(&h)?;
    match work(&s, move |d| d.dismiss(&n)).await? {
        true => Ok(StatusCode::NO_CONTENT),
        false => Err(StatusCode::CONFLICT),
    }
}
async fn invite(State(s): State<Shared>, h: HeaderMap) -> Result<Response, StatusCode> {
    admin(&s, &h).await?;
    let n = about(&h)?;
    let token = work(&s, move |d| d.invite(&n)).await?.map_err(no)?;
    Ok(token.into_response())
}
async fn uninvite(State(s): State<Shared>, h: HeaderMap) -> Result<StatusCode, StatusCode> {
    admin(&s, &h).await?;
    let id = text(&h, "x-wyrmvault-einladung")
        .unwrap_or_default()
        .to_owned();
    work(&s, move |d| d.uninvite(&id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
/// For whom an invitation is, asked by the one who has it.
async fn invited(State(s): State<Shared>, h: HeaderMap) -> Result<Response, StatusCode> {
    let i = text(&h, "x-wyrmvault-einladung")
        .unwrap_or_default()
        .to_owned();
    let i = work(&s, move |d| d.invitation(&i)).await?;
    let i = i.ok_or(StatusCode::GONE)?;
    Ok(json(serde_json::json!({ "name": i.name })))
}
/// Where it belongs and what shows that one may have it.
fn way(id: &str, h: &HeaderMap) -> Result<String, StatusCode> {
    let token = text(h, "authorization").and_then(|a| a.strip_prefix("Bearer "));
    let token = token.filter(|t| t.len() == 64 && is_id(id));
    Ok(token.ok_or(StatusCode::NOT_FOUND)?.to_owned())
}
/// Somebody with an account leaves the way to a folder for somebody else.
async fn offer(
    State(s): State<Shared>,
    Path(id): Path<String>,
    r: Request,
) -> Result<StatusCode, StatusCode> {
    let (head, mut body) = r.into_parts();
    let token = way(&id, &head.headers)?;
    member(&s, &head.headers).await?;
    let data = read(&head.headers, &mut body, 40 << 10).await?;
    match work(&s, move |d| d.leave_ticket(&id, &token, &data)).await? {
        true => Ok(StatusCode::CREATED),
        false => Err(StatusCode::TOO_MANY_REQUESTS),
    }
}
async fn ticket(
    State(s): State<Shared>,
    Path(id): Path<String>,
    r: Request,
) -> Result<Response, StatusCode> {
    let token = way(&id, r.headers())?;
    let used = r.method() == Method::DELETE;
    let cover = work(&s, move |d| d.ticket(&id, &token, used)).await?;
    let cover = cover.ok_or(StatusCode::NOT_FOUND)?;
    Ok(match used {
        true => StatusCode::NO_CONTENT.into_response(),
        false => cover.into_response(),
    })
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
    let token = way(&id, h)?;
    // Before anything of the body is read.
    let new = head.method == Method::PUT && text(h, "if-none-match") == Some("*");
    let who = match head.method == Method::PUT {
        true => s.who(h)?,
        false => None,
    };
    if new {
        // An account says why by itself.
        if who.is_none() {
            match h.contains_key("x-wyrmvault-mitglied") {
                true => member(&s, h).await?,
                false => s.may_create(h)?,
            }
        }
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
                Some(k) if !new => d.put(&id, &k, &who, &data),
                _ => d.create(&id, &token, &who, &data),
            });
            match done.await? {
                Put::Done(etag) => Ok((StatusCode::OK, [(header::ETAG, etag)]).into_response()),
                Put::Stale => Err(StatusCode::PRECONDITION_FAILED),
                Put::Gone => Err(StatusCode::NOT_FOUND),
                Put::No(n) => Err(no(n)),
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
