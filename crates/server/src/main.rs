//! `wyrmvault-server` serves, `wyrmvault-server gesund` asks whether it does.
//! Settings come from the environment, see .env.example.
use anyhow::{Context, Result, ensure};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;
use wyrmvault_server::{Settings, router};

fn setting(name: &str, otherwise: &str) -> String {
    let s = std::env::var(name).unwrap_or_default().trim().to_owned();
    if s.is_empty() { otherwise.into() } else { s }
}
fn number(name: &str, otherwise: &str) -> Result<usize> {
    let n = setting(name, otherwise).parse();
    n.with_context(|| format!("{name} ist keine Zahl"))
}
#[tokio::main]
async fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("gesund") {
        let mut s = TcpStream::connect(("127.0.0.1", 8080))?;
        s.set_read_timeout(Some(Duration::from_secs(3)))?;
        s.write_all(b"GET /gesund HTTP/1.0\r\n\r\n")?;
        let mut a = [0; 12];
        s.read_exact(&mut a)?;
        ensure!(a.ends_with(b"200"), "antwortet nicht richtig");
        return Ok(());
    }
    let settings = Settings {
        password: setting("WYRMVAULT_KENNWORT", ""),
        data: setting("WYRMVAULT_DATEN", "/daten").into(),
        largest: number("WYRMVAULT_GROESSE_MB", "32")?.clamp(1, 256) << 20,
        keep: number("WYRMVAULT_FASSUNGEN", "30")?.clamp(2, 1000),
        page: setting("WYRMVAULT_WEBSEITE", "1") == "1",
    };
    ensure!(
        settings.password.chars().count() >= 12,
        "WYRMVAULT_KENNWORT braucht mindestens 12 Zeichen"
    );
    let router = router(settings).context("Der Ordner für die Tresore ist nicht beschreibbar")?;
    let door = tokio::net::TcpListener::bind("[::]:8080")
        .await
        .context("Port 8080 ist belegt")?;
    println!("WyrmVault · bereit");
    // What has begun is finished.
    axum::serve(door, router)
        .with_graceful_shutdown(stopped())
        .await?;
    Ok(())
}
async fn stopped() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut end) = signal(SignalKind::terminate()) {
            tokio::select! { _ = end.recv() => (), _ = tokio::signal::ctrl_c() => () }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
