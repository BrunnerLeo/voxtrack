use super::{Detection, Rect};
use anyhow::{Result, ensure};
use common::Backend;
use inference::{
    Model,
    ort::{self, environment::Environment, value::TensorRef},
};
use std::path::Path;
use video_capture::Frame;

const SIDE: usize = 640;
const PLANE: usize = SIDE * SIDE;
pub struct Detector {
    model: Model,
    bgr: Vec<f32>,
}
impl Detector {
    pub fn load(env: &Environment, path: &Path, provider: Backend) -> Result<Self> {
        Ok(Self {
            model: Model::load(env, path, provider)?,
            bgr: vec![0.; PLANE * 3],
        })
    }
    pub fn adapter(&self) -> Option<&str> {
        self.model.adapter()
    }
    pub fn label(&self) -> &'static str {
        self.model.label()
    }
    pub fn detect(&mut self, frame: &Frame, threshold: f32) -> Result<Vec<Detection>> {
        let ratio = frame.width.max(frame.height) as f32 / SIDE as f32;
        let width = (frame.width as f32 / ratio).round().min(SIDE as f32) as usize;
        let height = (frame.height as f32 / ratio).round().min(SIDE as f32) as usize;
        self.bgr.fill(0.);
        let (b, g_r) = self.bgr.split_at_mut(PLANE);
        let (g, r) = g_r.split_at_mut(PLANE);
        for y in 0..height {
            let fy = ((y as f32 + 0.5) * ratio - 0.5).max(0.);
            for x in 0..width {
                let rgb = frame.sample(((x as f32 + 0.5) * ratio - 0.5).max(0.), fy, 0.);
                let i = y * SIDE + x;
                r[i] = rgb[0];
                g[i] = rgb[1];
                b[i] = rgb[2];
            }
        }
        let size = [frame.width as f32, frame.height as f32];
        let input = &self.bgr[..];
        self.model.run(|session| {
            let x = TensorRef::from_array_view(([1usize, 3, SIDE, SIDE], input))?;
            let result = session.run(ort::inputs![x])?;
            ensure!(result.len() == 12, "YuNet needs 12 outputs");
            let mut candidates = Vec::new();
            for (level, stride) in [8, 16, 32].into_iter().enumerate() {
                let c = result[level].try_extract_tensor::<f32>()?.1;
                let o = result[level + 3].try_extract_tensor::<f32>()?.1;
                let boxes = result[level + 6].try_extract_tensor::<f32>()?.1;
                let points = result[level + 9].try_extract_tensor::<f32>()?.1;
                let n = SIDE / stride;
                ensure!(
                    c.len() == n * n
                        && o.len() == n * n
                        && boxes.len() == n * n * 4
                        && points.len() == n * n * 10,
                    "Unexpected YuNet shapes"
                );
                let scale = stride as f32 * ratio;
                for i in 0..n * n {
                    let score = (c[i].clamp(0., 1.) * o[i].clamp(0., 1.)).sqrt();
                    if !score.is_finite() || score < threshold {
                        continue;
                    }
                    let col = (i % n) as f32;
                    let row = (i / n) as f32;
                    let w = boxes[i * 4 + 2].exp() * scale;
                    let h = boxes[i * 4 + 3].exp() * scale;
                    let x = (col + boxes[4 * i]) * scale - w / 2.;
                    let y = (row + boxes[4 * i + 1]) * scale - h / 2.;
                    if !(w >= 16.
                        && h >= 16.
                        && w < size[0] * 1.3
                        && h < size[1] * 1.3
                        && x + w / 2. > 0.
                        && y + h / 2. > 0.
                        && x + w / 2. < size[0]
                        && y + h / 2. < size[1])
                    {
                        continue;
                    }
                    let rect = Rect { x, y, w, h };
                    let landmarks = std::array::from_fn(|j| {
                        [
                            (col + points[i * 10 + 2 * j]) * scale,
                            (row + points[i * 10 + 2 * j + 1]) * scale,
                        ]
                    });
                    candidates.push(Detection {
                        rect,
                        landmarks,
                        score,
                    });
                }
            }
            Ok(nms(candidates))
        })
    }
}
fn nms(mut candidates: Vec<Detection>) -> Vec<Detection> {
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut faces: Vec<Detection> = Vec::new();
    for candidate in candidates {
        if faces.iter().all(|d| d.rect.iou(candidate.rect) < 0.3) {
            faces.push(candidate);
            if faces.len() == 24 {
                break;
            }
        }
    }
    faces
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nms_retains_best_face() {
        let a = Detection {
            rect: Rect {
                x: 0.,
                y: 0.,
                w: 20.,
                h: 25.,
            },
            score: 0.82,
            ..Default::default()
        };
        let mut b = a.clone();
        b.score = 0.95;
        let hits = nms(vec![a, b]);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].score, 0.95);
    }
}
