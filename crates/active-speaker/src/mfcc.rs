//! Matches python_speech_features.mfcc defaults used by Light-ASD.
//! 25 ms rectangular frames, 10 ms hop, 512 FFT, 26 filters, 13 cepstra.
use super::SAMPLES;
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::{f64::consts::PI, sync::Arc};

pub struct Mfcc {
    fft: Arc<dyn Fft<f64>>,
    work: Vec<Complex<f64>>,
    filters: Vec<Vec<(usize, f64)>>,
    dct: [[f64; 26]; 13],
    signal: Vec<f64>,
}
impl Default for Mfcc {
    fn default() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(512);
        let work = vec![Complex::default(); fft.get_inplace_scratch_len()];
        let bins: [usize; 28] = std::array::from_fn(|i| {
            let hz = 700. * ((1. + 8000. / 700.0_f64).powf(i as f64 / 27.) - 1.);
            (513. * hz / 16000.).floor() as usize
        });
        let filters = bins
            .windows(3)
            .map(|p| {
                let (l, c, r) = (p[0], p[1], p[2]);
                (l..r)
                    .map(|i| {
                        (
                            i,
                            if i < c {
                                (i - l) as f64 / (c - l) as f64
                            } else {
                                (r - i) as f64 / (r - c) as f64
                            },
                        )
                    })
                    .collect()
            })
            .collect();
        let dct = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                let lift = 1. + 11. * (PI * i as f64 / 22.).sin();
                lift * (2.0_f64 / 26.).sqrt() * (PI * i as f64 * (j as f64 + 0.5) / 26.).cos()
            })
        });
        Self {
            fft,
            work,
            filters,
            dct,
            signal: vec![0.; SAMPLES],
        }
    }
}
impl Mfcc {
    pub fn compute(&mut self, mono: &[f32], output: &mut [f32; 1300]) {
        assert_eq!(mono.len(), SAMPLES);
        let mut previous = 0.;
        for (src, dst) in mono.iter().zip(&mut self.signal) {
            let x = (f64::from(*src) * 32768.).clamp(-32768., 32767.).round();
            *dst = x - 0.97 * previous;
            previous = x;
        }
        let mut data = [Complex::default(); 512];
        for (n, row) in output.as_chunks_mut::<13>().0.iter_mut().enumerate() {
            for (dst, s) in data[..400].iter_mut().zip(&self.signal[n * 160..]) {
                *dst = Complex::new(*s, 0.);
            }
            data[400..].fill(Complex::default());
            self.fft.process_with_scratch(&mut data, &mut self.work);
            let power: [f64; 257] = std::array::from_fn(|k| data[k].norm_sqr() / 512.);
            row[0] = power.iter().sum::<f64>().max(f64::EPSILON).ln() as f32;
            let log_mel: [f64; 26] = std::array::from_fn(|k| {
                self.filters[k]
                    .iter()
                    .map(|(i, f)| power[*i] * f)
                    .sum::<f64>()
                    .max(f64::EPSILON)
                    .ln()
            });
            for (v, coeff) in row.iter_mut().zip(&self.dct).skip(1) {
                *v = log_mel.iter().zip(coeff).map(|(a, b)| a * b).sum::<f64>() as f32;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_reference_for_integer_signal() {
        let mut out = [0.; 1300];
        let signal: Vec<f32> = (0..SAMPLES)
            .map(|i| ((((i * 214013 + 2531011) >> 3) % 25600) as f32 - 12800.) / 32768.)
            .collect();
        Mfcc::default().compute(&signal, &mut out);
        let expected = [
            22.42433, -30.09404, -17.19157, -18.05335, -18.4296, -10.83259, 6.27662, 14.3116,
            17.85208, 12.28522, -6.50063, -28.24802, -23.76676,
        ];
        for (a, b) in out.iter().zip(expected) {
            assert!((a - b).abs() < 0.0001, "{a} {b}");
        }
        assert!((out[1299] + 25.92859).abs() < 0.0001);
    }
}
