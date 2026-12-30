//! Native realtime color capture. Preview and inference share immutable frames.
use anyhow::{Result, ensure};
use common::{Clock, Ms};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, atomic::AtomicBool};
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::cameras;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::cameras;

#[derive(Clone, Debug)]
pub struct Camera {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}
impl Default for Request {
    fn default() -> Self {
        Self {
            id: String::new(),
            width: 1280,
            height: 720,
            fps: 30,
        }
    }
}

#[derive(Debug)]
pub struct Frame {
    pub at: Ms,
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    #[cfg(windows)]
    pool: Option<Arc<crossbeam_queue::ArrayQueue<Vec<u8>>>>,
}
impl Frame {
    pub fn from_rgb(at: Ms, width: usize, height: usize, rgb: Vec<u8>) -> Result<Self> {
        ensure!(
            width > 0
                && height > 0
                && width.checked_mul(height).and_then(|n| n.checked_mul(3)) == Some(rgb.len()),
            "Invalid RGB frame"
        );
        Ok(Self {
            at,
            width,
            height,
            rgb,
            #[cfg(windows)]
            pool: None,
        })
    }
    #[inline]
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }
    /// Bilinear sampling for affine-warped crops, with explicit border color.
    #[inline]
    pub fn sample(&self, x: f32, y: f32, border: f32) -> [f32; 3] {
        if !(x >= 0. && y >= 0. && x < self.width as f32 && y < self.height as f32) {
            return [border; 3];
        }
        let (ix, iy) = (x as usize, y as usize);
        let x1 = (ix + 1).min(self.width - 1);
        let y1 = (iy + 1).min(self.height - 1);
        let a = self.pixel(ix, iy);
        let b = self.pixel(x1, iy);
        let c = self.pixel(ix, y1);
        let d = self.pixel(x1, y1);
        let dx = x - ix as f32;
        let dy = y - iy as f32;
        std::array::from_fn(|i| {
            (a[i] as f32 * (1. - dx) + b[i] as f32 * dx) * (1. - dy)
                + (c[i] as f32 * (1. - dx) + d[i] as f32 * dx) * dy
        })
    }
}
#[cfg(windows)]
impl Drop for Frame {
    fn drop(&mut self) {
        if let Some(pool) = &self.pool {
            let _ = pool.push(std::mem::take(&mut self.rgb));
        }
    }
}
pub fn run(
    req: &Request,
    clock: Clock,
    stop: &AtomicBool,
    emit: impl FnMut(Arc<Frame>),
) -> Result<()> {
    ensure!(
        (1..=120).contains(&req.fps) && req.width > 0 && req.height > 0,
        "Invalid camera mode"
    );
    #[cfg(windows)]
    return win::run(req, clock, stop, emit);
    #[cfg(target_os = "linux")]
    return linux::run(req, clock, stop, emit);
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn cameras() -> Result<Vec<Camera>> {
    Ok(vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpolates_and_pads() {
        let frame = Frame::from_rgb(
            0,
            2,
            2,
            vec![0, 20, 40, 60, 80, 100, 120, 140, 160, 180, 200, 220],
        )
        .unwrap();
        assert_eq!(frame.sample(0.5, 0.5, 0.), [90., 110., 130.]);
        assert_eq!(frame.sample(-1., 1., 110.), [110.; 3]);
        assert!(Frame::from_rgb(0, 1280, 720, vec![0; 30]).is_err());
    }
}
