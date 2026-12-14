//! What a hidden window costs, measured instead of argued.
//!
//! Runs the real eframe loop with a window that is not shown by default, with the same two
//! wake sources the app has: a frame that arms one a second from inside itself,
//! and a thread outside the loop that asks for one a second. Then it prints the
//! two numbers that decided the vendored patch: frames drawn, and process CPU
//! time against wall-clock time.
//!
//! A hidden window that costs about a core shows up here as CPU time close to
//! wall-clock time with almost no frames drawn - which is what the user's log
//! showed on the shipped build: 22 frames in 71 s, 70 s of CPU.
//!
//!     cargo run --example hidden_bench --features gui        (Windows)
//!     V2R_BENCH_SECS=30 cargo run --example hidden_bench --features gui
//!     V2R_BENCH_SHOWN=1 cargo run --example hidden_bench --features gui
//!
//! `V2R_BENCH_SHOWN=1` shows the window and runs the same loop: that is the other
//! half of the comparison, because the fix must cost nothing while the window is
//! on screen.
//!
//! One line out, and it says which window it was:
//!     hidden bench: window hidden, 19 frames in 20.0 s, cpu 0.31 s of 20.0 s (1.6%)
//! A machine that cannot create a window at all prints `hidden bench: no window`
//! and exits 2: a runner with no desktop cannot answer this question, and saying
//! so is better than a number that means nothing.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() {
    let secs: u64 = std::env::var("V2R_BENCH_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let shown = std::env::var("V2R_BENCH_SHOWN").is_ok_and(|v| v == "1");
    let window = if shown { "window shown" } else { "window hidden" };
    let frames = Arc::new(AtomicU64::new(0));
    let ticked = Arc::new(AtomicBool::new(false));
    let started = Instant::now();

    // the report, started before the loop so a window that never opens still says
    // something instead of hanging
    {
        let frames = frames.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(secs));
            let wall = started.elapsed().as_secs_f64();
            let drawn = frames.load(Ordering::Relaxed);
            let cpu = v2rayrust::cpuprof::process_times()
                .map(|(k, u)| k + u)
                .unwrap_or(0.0);
            println!(
                "hidden bench: {window}, {drawn} frames in {wall:.1} s, cpu {cpu:.2} s of {wall:.1} s ({:.1}%)",
                cpu / wall * 100.0
            );
            std::process::exit(0);
        });
    }

    let counter = frames.clone();
    let opts = eframe::NativeOptions {
        // hidden by default: that is the state the app sits in behind its tray
        // icon, and the state the patch is for
        viewport: egui::ViewportBuilder::default()
            .with_visible(shown)
            .with_inner_size([420.0, 320.0]),
        ..Default::default()
    };
    let run = eframe::run_simple_native("v2r-hidden-bench", opts, move |ctx, _frame| {
        counter.fetch_add(1, Ordering::Relaxed);
        // the frame's own arm, exactly as the app does it while hidden
        ctx.request_repaint_after(Duration::from_millis(1000));
        // the tick thread, once: a wake from outside the loop, which is the
        // second source the app has and the one that lands as "due now"
        if !ticked.swap(true, Ordering::Relaxed) {
            let ctx = ctx.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(1000));
                ctx.request_repaint();
            });
        }
    });

    match run {
        Ok(()) => {}
        Err(e) => {
            println!("hidden bench: {window}, no window ({e})");
            std::process::exit(2);
        }
    }
}
