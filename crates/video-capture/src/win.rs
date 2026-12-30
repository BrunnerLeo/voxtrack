//! MediaCapture uses the Windows Media Foundation pipeline through WinRT.
//! Acquire the latest frame in realtime mode. No sample queues owned by the UI.
use super::{Camera, Frame, Request};
use anyhow::{Context, Result, bail, ensure};
use common::{Clock, Ms};
use crossbeam_queue::ArrayQueue;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap},
    Media::{
        Capture::{
            Frames::*, MediaCapture, MediaCaptureInitializationSettings,
            MediaCaptureMemoryPreference, MediaStreamType, StreamingCaptureMode,
        },
        MediaProperties::MediaEncodingSubtypes,
    },
    Win32::System::{
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
        WinRT::{IMemoryBufferByteAccess, RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    },
    core::Interface,
};

struct Apartment;
impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: the capture/enumeration worker is MTA and owns this initialization.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: one successful RoInitialize above, dropped on its calling thread.
        unsafe { RoUninitialize() }
    }
}
fn groups() -> Result<Vec<(Camera, MediaFrameSourceGroup)>> {
    let mut list = Vec::new();
    for g in MediaFrameSourceGroup::FindAllAsync()?.join()? {
        if g.SourceInfos()?
            .into_iter()
            .any(|info| info.SourceKind().ok() == Some(MediaFrameSourceKind::Color))
        {
            list.push((
                Camera {
                    id: g.Id()?.to_string(),
                    name: g.DisplayName()?.to_string(),
                },
                g,
            ));
        }
    }
    // Some ThinkPads enumerate virtual camera groups before their RGB sensor.
    // Keep explicit device IDs unchanged and make the automatic choice predictable.
    list.sort_by_key(|(c, _)| {
        let name = c.name.to_ascii_lowercase();
        if name.contains("integrated camera") || name.contains("built-in") {
            0
        } else if name.contains("cameragroup") {
            2
        } else {
            1
        }
    });
    let names: Vec<_> = list.iter().map(|(c, _)| c.name.clone()).collect();
    for (i, (cam, _)) in list.iter_mut().enumerate() {
        if names.iter().filter(|n| **n == cam.name).count() > 1 {
            let number = 1 + names[..i].iter().filter(|n| **n == cam.name).count();
            cam.name = format!("{} ({number})", cam.name);
        }
    }
    Ok(list)
}
pub fn cameras() -> Result<Vec<Camera>> {
    let _apt = Apartment::enter()?;
    Ok(groups()?.into_iter().map(|(c, _)| c).collect())
}
fn now_qpc_ms() -> Option<Ms> {
    let (mut value, mut freq) = (0, 0);
    // SAFETY: both out pointers live for the duration of their calls.
    unsafe {
        QueryPerformanceCounter(&mut value).ok()?;
        QueryPerformanceFrequency(&mut freq).ok()?;
    }
    Some(((value as u128 * 1000) / freq as u128) as Ms)
}
fn timestamp(frame: &MediaFrameReference, clock: Clock) -> Ms {
    let now = clock.now();
    let age = frame
        .SystemRelativeTime()
        .and_then(|t| t.Value())
        .ok()
        .and_then(|t| now_qpc_ms()?.checked_sub((t.Duration.max(0) / 10_000) as u64))
        .filter(|age| *age <= 2000)
        .unwrap_or_default();
    now.saturating_sub(age)
}

fn copy_bgra(
    data: &[u8],
    start: i32,
    stride: i32,
    width: usize,
    height: usize,
    out: &mut Vec<u8>,
) -> Result<()> {
    out.resize(width * height * 3, 0);
    for y in 0..height {
        let i = usize::try_from(start as i64 + stride as i64 * y as i64)?;
        let src = data
            .get(i..i + width * 4)
            .context("Unexpected camera buffer pitch")?;
        let dst = &mut out[y * width * 3..(y + 1) * width * 3];
        for (src, dst) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<3>().0.iter_mut())
        {
            dst.copy_from_slice(&[src[2], src[1], src[0]]);
        }
    }
    Ok(())
}
fn copy(bitmap: &SoftwareBitmap, at: Ms, pool: &Arc<ArrayQueue<Vec<u8>>>) -> Result<Frame> {
    ensure!(
        bitmap.BitmapPixelFormat()? == BitmapPixelFormat::Bgra8,
        "Expected BGRA8"
    );
    let (w, h) = (
        bitmap.PixelWidth()? as usize,
        bitmap.PixelHeight()? as usize,
    );
    ensure!(
        (1..=8192).contains(&w) && (1..=8192).contains(&h),
        "Invalid camera frame dimensions"
    );
    let buffer = bitmap.LockBuffer(BitmapBufferAccessMode::Read)?;
    let plane = buffer.GetPlaneDescription(0)?;
    let reference = buffer.CreateReference()?;
    let access: IMemoryBufferByteAccess = reference.cast()?;
    let (mut ptr, mut size) = (std::ptr::null_mut(), 0);
    let mut rgb = pool.pop().unwrap_or_default();
    // SAFETY: the read lock, reference and software bitmap outlive this slice.
    // The returned allocation is bounded by the reported capacity and each row is checked.
    unsafe {
        access.GetBuffer(&mut ptr, &mut size)?;
        ensure!(!ptr.is_null() && size > 0, "Empty webcam frame");
        let bytes = std::slice::from_raw_parts(ptr, size as usize);
        copy_bgra(bytes, plane.StartIndex, plane.Stride, w, h, &mut rgb)?;
    }
    Ok(Frame {
        at,
        width: w,
        height: h,
        rgb,
        pool: Some(pool.clone()),
    })
}
fn distance(req: &Request, w: u32, h: u32, rate: f64) -> u64 {
    u64::from(w.abs_diff(req.width))
        + u64::from(h.abs_diff(req.height))
        + ((rate - req.fps as f64).abs() * 24.) as u64
}
fn select_format(source: &MediaFrameSource, req: &Request) -> Result<()> {
    let mut modes = Vec::new();
    for mode in source.SupportedFormats()? {
        let Ok(video) = mode.VideoFormat() else {
            continue;
        };
        let rate = mode.FrameRate()?;
        let fps = rate.Numerator()? as f64 / rate.Denominator()?.max(1) as f64;
        modes.push((distance(req, video.Width()?, video.Height()?, fps), mode));
    }
    modes.sort_by_key(|m| m.0);
    for (_, mode) in modes {
        if source
            .SetFormatAsync(&mode)
            .and_then(|op| op.join())
            .is_ok()
        {
            return Ok(());
        }
    }
    bail!("Camera has no usable color mode")
}
pub fn run(
    req: &Request,
    clock: Clock,
    stop: &AtomicBool,
    mut emit: impl FnMut(Arc<Frame>),
) -> Result<()> {
    let _apt = Apartment::enter()?;
    let (_, group) = groups()?
        .into_iter()
        .find(|(cam, _)| req.id.is_empty() || cam.id == req.id)
        .context("Selected color camera is unavailable")?;
    let settings = MediaCaptureInitializationSettings::new()?;
    settings.SetSourceGroup(&group)?;
    settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
    settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
    let capture = MediaCapture::new()?;
    capture
        .InitializeWithSettingsAsync(&settings)?
        .join()
        .context("Camera access denied or device in use")?;
    let mut choices = Vec::new();
    for item in capture.FrameSources()? {
        let source = item.Value()?;
        let info = source.Info()?;
        if info.SourceKind()? == MediaFrameSourceKind::Color
            && matches!(
                info.MediaStreamType()?,
                MediaStreamType::VideoRecord | MediaStreamType::VideoPreview
            )
        {
            choices.push((
                info.MediaStreamType()? != MediaStreamType::VideoRecord,
                source,
            ));
        }
    }
    let (_, source) = choices
        .into_iter()
        .min_by_key(|m| m.0)
        .context("No RGB camera source")?;
    select_format(&source, req)?;
    let reader = capture
        .CreateFrameReaderWithSubtypeAsync(&source, &MediaEncodingSubtypes::Bgra8()?)?
        .join()?;
    reader.SetAcquisitionMode(MediaFrameReaderAcquisitionMode::Realtime)?;
    ensure!(
        reader.StartAsync()?.join()? == MediaFrameReaderStartStatus::Success,
        "Camera could not start"
    );
    let pool = Arc::new(ArrayQueue::new(5));
    let mut last = Instant::now();
    let result = loop {
        if stop.load(Ordering::Acquire) {
            break Ok(());
        }
        match reader.TryAcquireLatestFrame() {
            Ok(frame) => {
                let at = timestamp(&frame, clock);
                let bitmap = frame.VideoMediaFrame()?.SoftwareBitmap()?;
                let output = copy(&bitmap, at, &pool);
                bitmap.Close()?;
                frame.Close()?;
                emit(Arc::new(output?));
                last = Instant::now();
            }
            Err(_) if last.elapsed() < Duration::from_secs(5) => {
                thread::sleep(Duration::from_millis(2))
            }
            Err(_) => break Err(anyhow::anyhow!("No camera frames for 5 seconds")),
        }
    };
    reader.StopAsync()?.join()?;
    reader.Close()?;
    capture.Close()?;
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_and_stride() {
        let req = Request::default();
        assert!(distance(&req, 1280, 720, 29.97) < distance(&req, 1280, 720, 15.));
        let mut out = vec![];
        copy_bgra(&[3, 2, 1, 255, 0, 0, 6, 5, 4, 255], 6, -6, 1, 2, &mut out).unwrap();
        assert_eq!(out, [4, 5, 6, 1, 2, 3]);
        assert!(copy_bgra(&[], 0, 4, 1, 1, &mut out).is_err());
    }
}
