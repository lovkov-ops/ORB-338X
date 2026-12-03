//! The SHA-256 of the first seconds of a song as the web module renders them, natively, in
//! 128-frame calls: `cargo run -p orb-web --example hash -- SONG SECONDS` (this fork: the web
//! module's output is compared with it, `scripts/web-check.sh`).
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let data = std::fs::read(&a[1]).unwrap();
    let secs: usize = a[2].parse().unwrap();
    let song = orb_web::read_song(&data).unwrap();
    let mut engine = orb_web::engine_with(&song).unwrap();
    engine.play();
    engine.render(&mut [], 0);
    let mut out = Vec::new();
    let mut buf = vec![0i16; 256];
    let mut done = 0;
    while done < secs * 44100 {
        engine.render(&mut buf, 128);
        for s in &buf {
            out.extend_from_slice(&s.to_le_bytes());
        }
        done += 128;
    }
    let mut h = std::process::Command::new("shasum")
        .args(["-a", "256"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::inherit())
        .spawn()
        .unwrap();
    use std::io::Write;
    h.stdin.take().unwrap().write_all(&out).unwrap();
    h.wait().unwrap();
}
