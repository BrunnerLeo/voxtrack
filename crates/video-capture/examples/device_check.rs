//! Explicit opt-in local capture test. Discards each frame without writing or inferring on it.
use anyhow::{Result, ensure};
use common::Clock;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use video_capture::{Request, cameras};

fn main() -> Result<()> {
    let cameras = cameras()?;
    let microphones = audio_capture::microphones()?;
    println!(
        "{} color cameras, {} microphones",
        cameras.len(),
        microphones.len()
    );
    for (i, c) in cameras.iter().enumerate() {
        println!("Camera {i}  {}", c.name);
    }
    for (i, m) in microphones.iter().enumerate() {
        println!("Input {i}  {}", m.name);
    }
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--consent") {
        return Ok(());
    }
    let mut request = Request::default();
    let mut mic_id = String::new();
    if let Some(idx) = args.next() {
        request.id = cameras
            .get(idx.parse::<usize>()?)
            .ok_or_else(|| anyhow::anyhow!("No such camera"))?
            .id
            .clone();
    }
    if let Some(idx) = args.next() {
        mic_id = microphones
            .get(idx.parse::<usize>()?)
            .ok_or_else(|| anyhow::anyhow!("No such microphone"))?
            .id
            .clone();
    }
    let stop = AtomicBool::new(false);
    let clock = Clock::default();
    let mut a = 0usize;
    let mut v = 0usize;
    let mut first = None;
    let mut last = None;
    let mut dims = (0, 0);
    let mut max_age = 0;
    let mut audio_span = (None, 0u64);
    let mut gaps = 0;
    thread::scope(|s| -> Result<()> {
        let audio = s.spawn(|| {
            audio_capture::run(
                &mic_id,
                clock,
                &stop,
                |frame| {
                    if audio_span.0.is_none() {
                        audio_span.0 = Some(frame.at)
                    } else if audio_span.1.abs_diff(frame.at) > 3 {
                        gaps += 1;
                    }
                    audio_span.1 = frame.end();
                    a += 1;
                },
                |e| println!("{e:?}"),
            )
        });
        let video = s.spawn(|| {
            video_capture::run(&request, clock, &stop, |f| {
                let now = Instant::now();
                first.get_or_insert(now);
                last = Some(now);
                dims = (f.width, f.height);
                max_age = max_age.max(clock.now().saturating_sub(f.at));
                v += 1;
            })
        });
        thread::sleep(Duration::from_secs(7));
        stop.store(true, Ordering::Release);
        audio.join().expect("audio thread");
        video.join().expect("camera thread")?;
        Ok(())
    })?;
    ensure!(v >= 2 && a > 10, "Insufficient frames");
    let fps = (v - 1) as f64 / last.unwrap().duration_since(first.unwrap()).as_secs_f64();
    println!(
        "video {v} frames {dims:?}, {fps:.2} fps, max age {max_age} ms; audio {a} x 16 ms, {gaps} timing gaps, span {audio_span:?}"
    );
    Ok(())
}
