//! Measure servers with the core's own delay test, on this machine.
//!
//!   delaytest <core> <link>...
//!
//! This is the same code path the app uses (build, wait for the API, query each
//! outbound), with a plain process spawn instead of the Windows job control, so
//! the numbers can be checked without a Windows box.
use std::process::{Command, Stdio};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let core = args.get(1).cloned().unwrap_or_else(|| "sing-box".into());
    let mut servers = Vec::new();
    for a in &args[2..] {
        match v2rayrust::link::parse_link(a) {
            Ok(s) => {
                println!("parsed: {} {}:{} {}", s.name, s.address, s.port, s.network);
                servers.push(s);
            }
            Err(e) => println!("skipped: {e}"),
        }
    }
    if servers.is_empty() {
        println!("nothing to measure");
        return;
    }
    let port = 47895;
    let secret = "delaytest";
    let (cfg, included) = v2rayrust::delay::build(&servers, port, secret);
    let path = "/tmp/delaytest-config.json";
    std::fs::write(path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    let mut child = Command::new(&core)
        .args(["run", "-c", path])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("core");
    let mut up = false;
    for _ in 0..60 {
        if v2rayrust::delay::api_ready(port, secret) {
            up = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("api up: {up}, outbounds built: {included:?}");
    // the same shape as the app: every row asked at once, each answer printed
    // the moment it lands, so a slow row is visible instead of blocking the rest
    let started = std::time::Instant::now();
    let mut threads = Vec::new();
    for (i, s) in servers.iter().enumerate() {
        if !included.contains(&i) {
            println!("  {i} {}:{} -> not built", s.address, s.port);
            continue;
        }
        let target = format!("{}:{}", s.address, s.port);
        threads.push(std::thread::spawn(move || {
            let r = v2rayrust::delay::query(
                port,
                secret,
                &v2rayrust::delay::tag(i),
                v2rayrust::delay::TEST_TIMEOUT_MS,
            );
            let at = started.elapsed().as_secs_f32();
            match r {
                Ok(ms) => println!("  {i} {target} -> {ms} ms at {at:.1}s"),
                Err(e) => println!("  {i} {target} -> failed: {e} at {at:.1}s"),
            }
        }));
    }
    for t in threads {
        let _ = t.join();
    }
    println!("pass finished in {:.1}s", started.elapsed().as_secs_f32());
    let _ = child.kill();
    let _ = child.wait();
}
