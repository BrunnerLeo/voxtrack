use super::{Camera, Frame, Request};
use anyhow::Result;
use common::Clock;
use nokhwa::{
    pixel_format::RgbFormat,
    utils::{
        ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
        Resolution,
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub fn cameras() -> Result<Vec<Camera>> {
    Ok(nokhwa::query(ApiBackend::Video4Linux)?
        .into_iter()
        .map(|c| Camera {
            id: c.index().as_string(),
            name: c.human_name(),
        })
        .collect())
}
pub fn run(
    req: &Request,
    clock: Clock,
    stop: &AtomicBool,
    mut emit: impl FnMut(Arc<Frame>),
) -> Result<()> {
    let index = CameraIndex::Index(if req.id.is_empty() {
        0
    } else {
        req.id.parse()?
    });
    let mode = CameraFormat::new(
        Resolution::new(req.width, req.height),
        FrameFormat::MJPEG,
        req.fps,
    );
    let format = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(mode));
    let mut cam = nokhwa::Camera::new(index, format)?;
    cam.open_stream()?;
    while !stop.load(Ordering::Acquire) {
        let data = cam.frame()?;
        let at = clock.now();
        let image = data.decode_image::<RgbFormat>()?;
        emit(Arc::new(Frame::from_rgb(
            at,
            image.width() as usize,
            image.height() as usize,
            image.into_raw(),
        )?));
    }
    cam.stop_stream()?;
    Ok(())
}
