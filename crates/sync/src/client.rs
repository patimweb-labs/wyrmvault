//! Three requests, that is all the app says to the server.
use crate::{Link, Result, number};
use std::time::Duration;
use ureq::http::StatusCode;
use wyrmvault_core::Error;
use zeroize::Zeroizing;

/// More than any server of ours gives.
const MOST: u64 = 300 << 20;

/// A version of the vault as it lies on the server, out of its cover.
pub struct Remote {
    pub etag: String,
    pub vault: Vec<u8>,
}
pub struct Client(ureq::Agent);
impl Default for Client {
    fn default() -> Self {
        Self::within(Duration::from_secs(120))
    }
}
impl Client {
    /// For the moment before the program ends.
    pub fn quick() -> Self {
        Self::within(Duration::from_secs(8))
    }
    fn within(all: Duration) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .timeout_global(Some(all))
            // The token goes to nobody else.
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent("WyrmVault")
            .build();
        Self(config.into())
    }
}
fn fault(s: StatusCode) -> Error {
    match s.as_u16() {
        401 => Error::Refused,
        404 => Error::NotThere,
        409 | 412 => Error::Changed,
        413 => Error::TooBig,
        429 => Error::Later,
        502..=504 => Error::Offline,
        _ => Error::Server,
    }
}
fn offline(_: ureq::Error) -> Error {
    Error::Offline
}
fn etag(r: &ureq::http::Response<ureq::Body>) -> Result<String> {
    let e = r.headers().get("etag").and_then(|e| e.to_str().ok());
    Ok(e.ok_or(Error::Server)?.to_owned())
}
fn url(l: &Link) -> String {
    format!("{}/v1/tresor/{}", l.server(), l.id())
}
fn pass(l: &Link) -> Zeroizing<String> {
    format!("Bearer {}", *l.token()).into()
}
impl Client {
    /// Nothing if it is still the version that is known.
    pub fn fetch(&self, l: &Link, known: Option<&str>) -> Result<Option<Remote>> {
        let mut ask = self.0.get(url(l)).header("authorization", &*pass(l));
        if let Some(k) = known {
            ask = ask.header("if-none-match", k)
        }
        let mut r = ask.call().map_err(offline)?;
        match r.status().as_u16() {
            200 => (),
            304 if known.is_some() => return Ok(None),
            _ => return Err(fault(r.status())),
        }
        let etag = etag(&r)?;
        let body = r.body_mut().with_config().limit(MOST).read_to_vec();
        let vault = l.open(number(&etag)?, &body.map_err(offline)?)?;
        Ok(Some(Remote { etag, vault }))
    }
    /// Returns the name of the version.
    pub fn create(&self, l: &Link, password: &str, vault: &[u8]) -> Result<String> {
        let word = Zeroizing::new(hex::encode(password));
        let ask = self.0.put(url(l)).header("if-none-match", "*");
        let ask = ask.header("x-wyrmvault-kennwort", &*word);
        self.write(ask, l, 1, vault)
    }
    /// Only if nobody was faster, otherwise `Error::Changed`.
    pub fn put(&self, l: &Link, known: &str, vault: &[u8]) -> Result<String> {
        let ask = self.0.put(url(l)).header("if-match", known);
        self.write(ask, l, number(known)? + 1, vault)
    }
    fn write(
        &self,
        ask: ureq::RequestBuilder<ureq::typestate::WithBody>,
        l: &Link,
        n: u64,
        vault: &[u8],
    ) -> Result<String> {
        let cover = l.seal(n, vault)?;
        let ask = ask
            .header("authorization", &*pass(l))
            .content_type("application/octet-stream");
        let r = ask.send(&cover[..]).map_err(offline)?;
        if !r.status().is_success() {
            return Err(fault(r.status()));
        }
        let etag = etag(&r)?;
        match number(&etag)? == n {
            true => Ok(etag),
            false => Err(Error::Server),
        }
    }
    /// With all earlier versions.
    pub fn remove(&self, l: &Link) -> Result<()> {
        let ask = self.0.delete(url(l)).header("authorization", &*pass(l));
        let r = ask.call().map_err(offline)?;
        match r.status().is_success() {
            true => Ok(()),
            false => Err(fault(r.status())),
        }
    }
}
