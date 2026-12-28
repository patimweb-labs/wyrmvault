//! A QR code as a site shows it, as a picture in PGM format for trying out:
//! `cargo run -p wyrmvault-core --example qr -- "otpauth://totp/…" > qr.pgm`.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let qr = qrcode::QrCode::new(std::env::args().nth(1).ok_or("Was?")?)?;
    let (n, dark) = (qr.width(), qr.to_colors());
    let size = (n + 8) * 6;
    println!("P2 {size} {size} 255");
    for i in 0..size * size {
        let (x, y) = (i % size / 6, i / size / 6);
        let inside = (4..n + 4).contains(&x) && (4..n + 4).contains(&y);
        let on = inside && dark[(y - 4) * n + x - 4] == qrcode::Color::Dark;
        println!("{}", if on { 0 } else { 255 });
    }
    Ok(())
}
