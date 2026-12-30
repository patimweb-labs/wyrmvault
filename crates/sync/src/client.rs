//! Three requests, that is all the app says to the server.
use crate::{Account, Common, Link, Offer, Result, address, number, pass_of};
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
        403 => Error::Closed,
        409 => Error::Taken,
        410 => Error::Invitation,
        412 => Error::Changed,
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
/// Why the server should take somebody new.
#[derive(Clone, Copy)]
pub enum Right<'a> {
    Password(&'a str),
    Invitation(&'a str),
    /// The record of somebody who has an account, for a shared folder.
    Member(&'a str),
}
type Ask = ureq::RequestBuilder<ureq::typestate::WithBody>;
fn shown(ask: Ask, right: Right, account: Option<&str>) -> Ask {
    let ask = match right {
        Right::Password(p) => ask.header("x-wyrmvault-kennwort", &*Zeroizing::new(hex::encode(p))),
        Right::Invitation(i) => ask.header("x-wyrmvault-einladung", i),
        Right::Member(r) => ask.header(
            "x-wyrmvault-mitglied",
            &**pass_of(r).as_ref().unwrap_or(&Default::default()),
        ),
    };
    match account {
        Some(a) => ask.header("x-wyrmvault-konto", a),
        None => ask,
    }
}
fn url(l: &Link) -> String {
    format!("{}/v1/tresor/{}", l.server(), l.id())
}
fn ticket_url(l: &Link) -> String {
    format!("{}/v1/teilen/{}", l.server(), l.id())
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
    /// Finds the vault of an account.
    pub fn log_in(&self, server: &str, a: &Account) -> Result<Link> {
        let server = address(server)?;
        let ask = self.0.post(format!("{server}/v1/anmelden"));
        let ask = ask.header("authorization", &*a.pass());
        let mut r = ask.send_empty().map_err(offline)?;
        match r.status().as_u16() {
            200 => (),
            401 => return Err(Error::Login),
            // No server of ours, or an older one.
            404 | 405 => return Err(Error::Server),
            _ => return Err(fault(r.status())),
        }
        let body = r.body_mut().with_config().limit(1000).read_to_string();
        a.link(&server, &body.map_err(offline)?)
    }
    /// Returns the name of the version. With `account` somebody new gets one.
    pub fn create(
        &self,
        l: &Link,
        right: Right,
        account: Option<&str>,
        vault: &[u8],
    ) -> Result<String> {
        let ask = self.0.put(url(l)).header("if-none-match", "*");
        self.write(shown(ask, right, account), l, 1, vault)
    }
    /// An account for a vault that is on the server already.
    pub fn enrol(
        &self,
        l: &Link,
        known: &str,
        right: Right,
        account: &str,
        vault: &[u8],
    ) -> Result<String> {
        let ask = self.0.put(url(l)).header("if-match", known);
        self.write(
            shown(ask, right, Some(account)),
            l,
            number(known)? + 1,
            vault,
        )
    }
    /// Only if nobody was faster, otherwise `Error::Changed`.
    /// The account goes along, so a new password reaches both at once.
    pub fn put(
        &self,
        l: &Link,
        known: &str,
        account: Option<&str>,
        vault: &[u8],
    ) -> Result<String> {
        let ask = self.0.put(url(l)).header("if-match", known);
        let ask = match account {
            Some(a) => ask.header("x-wyrmvault-konto", a),
            None => ask,
        };
        self.write(ask, l, number(known)? + 1, vault)
    }
    fn write(&self, ask: Ask, l: &Link, n: u64, vault: &[u8]) -> Result<String> {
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
    /// What the others have in a folder. Nothing if it is still the same.
    pub fn folder(&self, l: &Link, known: Option<&str>) -> Result<Option<Common>> {
        let r = self.fetch(l, known)?;
        r.map(|r| Common::read(l, &r.etag, &r.vault)).transpose()
    }
    /// Leaves an offer there for whoever gets the address that comes back.
    pub fn offer(&self, record: &str, name: &str, folder: &Link) -> Result<Zeroizing<String>> {
        let t = Link::new(folder.server())?;
        let from = crate::name_of(record).ok_or(Error::Login)?;
        let cover = t.seal_offer(&from, name, folder)?;
        let member = pass_of(record).ok_or(Error::Login)?;
        let ask = self.0.put(ticket_url(&t));
        let ask = ask.header("authorization", &*pass(&t));
        let ask = ask.header("x-wyrmvault-mitglied", &**member);
        let r = ask.send(&cover[..]).map_err(offline)?;
        match r.status().is_success() {
            true => Ok(t.ticket()),
            false => Err(fault(r.status())),
        }
    }
    pub fn look(&self, ticket: &Link) -> Result<Offer> {
        let ask = self.0.get(ticket_url(ticket));
        let ask = ask.header("authorization", &*pass(ticket));
        let mut r = ask.call().map_err(offline)?;
        match r.status().as_u16() {
            200 => (),
            404 => return Err(Error::Invitation),
            _ => return Err(fault(r.status())),
        }
        let body = r.body_mut().with_config().limit(100_000).read_to_vec();
        ticket.open_offer(&body.map_err(offline)?)
    }
    /// It has done its work. Nobody can use it again.
    pub fn used(&self, ticket: &Link) -> Result<()> {
        let ask = self.0.delete(ticket_url(ticket));
        let r = ask.header("authorization", &*pass(ticket)).call();
        match r.map_err(offline)?.status() {
            s if s.is_success() => Ok(()),
            s => Err(fault(s)),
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
