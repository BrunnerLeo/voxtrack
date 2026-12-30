//! Secondary cue for distinguishing two visually active tracks in one audio window.
//!
//! Compare changes between pairs of audio frames to changes between the same
//! pairs of lower-face crops. A score measures dependence, not speaking probability.
//! It cannot establish speech or identity on its own.
use super::{FRAMES, PLANE, SIDE};

type Matrix = [[f32; FRAMES]; FRAMES];

#[derive(Clone, Copy, Debug, Default)]
pub struct Synchrony {
    pub correlation: f32,
    pub residual: f32,
}

fn distances<const N: usize>(features: &[[f32; N]; FRAMES]) -> Matrix {
    let n = FRAMES as f32;
    let mut m = [[0.; FRAMES]; FRAMES];
    let mut sum = [0.; FRAMES];
    for (i, x) in features.iter().enumerate() {
        for (j, y) in features[..i].iter().enumerate() {
            let d = x
                .iter()
                .zip(y)
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f32>()
                .sqrt();
            m[i][j] = d;
            m[j][i] = d;
            sum[i] += d;
            sum[j] += d;
        }
    }
    // U-center the pairwise distances. Omit the zero diagonal.
    let global = sum.iter().sum::<f32>() / ((n - 1.) * (n - 2.));
    for (i, row) in m.iter_mut().enumerate() {
        for (j, d) in row.iter_mut().enumerate() {
            if i != j {
                *d += global - (sum[i] + sum[j]) / (n - 2.);
            }
        }
    }
    m
}

fn remove_lag(m: &mut Matrix) {
    // Smooth time series tend to look similar at nearby instants even if
    // unrelated. Subtract the baseline at each temporal separation.
    let mut baseline = [0.; FRAMES];
    for (i, row) in m.iter().enumerate() {
        for (j, d) in row[..i].iter().enumerate() {
            baseline[i - j] += d;
        }
    }
    for (k, v) in baseline.iter_mut().enumerate() {
        *v /= (FRAMES - k) as f32;
    }
    for (i, row) in m.iter_mut().enumerate() {
        for (j, d) in row.iter_mut().enumerate() {
            *d -= baseline[i.abs_diff(j)];
        }
    }
}

fn compare(a: &Matrix, v: &Matrix) -> Option<f32> {
    let mut aa = 0.;
    let mut vv = 0.;
    let mut av = 0.;
    for i in 1..FRAMES {
        for j in 0..i {
            let x = a[i][j];
            let y = v[i][j];
            let before = if j > 0 { a[i - 1][j - 1] } else { 0. };
            let after = if i + 1 < FRAMES { a[i + 1][j + 1] } else { 0. };
            aa += x * x;
            vv += y * y;
            av += (before + x + after) * y;
        }
    }
    if aa <= 0.01 || vv <= 0.01 {
        return None;
    }
    let value = av / (3. * (aa * vv).sqrt());
    value.is_finite().then_some(value.clamp(-1., 1.))
}

pub(super) fn estimate(mfcc: &[f32; 1300], video: &[f32]) -> Option<Synchrony> {
    let mut acoustic = [[0.; 13]; FRAMES];
    let mut visual = [[0.; 120]; FRAMES];
    for (i, frame) in video.as_chunks::<PLANE>().0.iter().enumerate() {
        for slice in mfcc[52 * i..52 * i + 52].as_chunks::<13>().0 {
            for (dst, s) in acoustic[i].iter_mut().zip(slice) {
                *dst += s * 0.25;
            }
        }
        // Pool the center of the lower face in 4x4 blocks. The inputs come
        // from the same clock and crop sampler as Light-ASD.
        for y in 0..40 {
            let row = (y + 44) * SIDE + 32;
            for (x, block) in frame[row..row + 48].as_chunks::<4>().0.iter().enumerate() {
                visual[i][(y / 4) * 12 + x] += block.iter().sum::<f32>() / 16.;
            }
        }
    }
    let mut a = distances(&acoustic);
    let mut v = distances(&visual);
    let correlation = compare(&a, &v)?;
    remove_lag(&mut a);
    remove_lag(&mut v);
    let residual = compare(&a, &v)?;
    Some(Synchrony {
        correlation,
        residual,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distances_are_symmetric_centered_and_ignore_global_brightness() {
        let series: [[f32; 2]; FRAMES] = std::array::from_fn(|i| [3. * i as f32, (i % 7) as f32]);
        let m = distances(&series);
        assert_eq!(m, distances(&series.map(|[x, y]| [x + 40., y + 65.])));
        for (i, row) in m.iter().enumerate() {
            assert_eq!(row[i], 0.);
            assert!(row.iter().sum::<f32>().abs() < 0.001);
            for (j, v) in row.iter().enumerate() {
                assert_eq!(*v, m[j][i]);
            }
        }
        let mut removed = m;
        remove_lag(&mut removed);
        for k in 0..FRAMES {
            assert!((k..FRAMES).map(|i| removed[i][i - k]).sum::<f32>().abs() < 0.001);
        }
    }

    #[test]
    fn silent_static_and_permuted_cues_do_not_support_a_tie_break() {
        let mut video = vec![128.; FRAMES * PLANE];
        let signal: [f32; FRAMES] = std::array::from_fn(|i| ((i / 3 * 17 + 2) % 11) as f32);
        let mut audio: [f32; 1300] = std::array::from_fn(|i| signal[i / 52]);
        assert!(estimate(&audio, &video).is_none());
        for (i, frame) in video.as_chunks_mut::<PLANE>().0.iter_mut().enumerate() {
            frame.fill(signal[i] * 10.);
        }
        let matched = estimate(&audio, &video).unwrap();
        // Independently computed from the 25x25 scalar distance matrices.
        assert!((matched.correlation - 0.445934).abs() < 0.0001);
        assert!((matched.residual - 0.319403).abs() < 0.0001);
        audio = std::array::from_fn(|i| signal[((i / 52) * 7) % FRAMES]);
        let permuted = estimate(&audio, &video).unwrap();
        assert!(matched.correlation > permuted.correlation + 0.3);
        assert!(matched.residual > permuted.residual + 0.3);
        assert!(estimate(&[0.; 1300], &video).is_none());
    }
}
