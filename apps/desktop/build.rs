use std::{env, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Ink app tile with the five strokes of the VoxTrack logomark. The outer
    // strokes carry the four speaker track colors used in the transcript.
    const STROKES: [[u8; 4]; 5] = [
        [143, 168, 255, 255],
        [79, 207, 181, 255],
        [238, 241, 236, 255],
        [227, 185, 79, 255],
        [224, 139, 211, 255],
    ];
    let mut image = image::RgbaImage::new(512, 512);
    for (x, y, p) in image.enumerate_pixels_mut() {
        let u = (x as f32 + 0.5) / 512.;
        let v = (y as f32 + 0.5) / 512.;
        let d = |(a, b): (f32, f32)| (a.max(0.)).hypot(b.max(0.));
        if d(((u - 0.5).abs() - 0.26, (v - 0.5).abs() - 0.26)) > 0.235 {
            continue;
        }
        let mut color = [35, 42, 39, 255];
        for (i, len) in [0.07, 0.18, 0.285, 0.15, 0.075].iter().enumerate() {
            let cx = 0.204 + i as f32 * 0.148;
            if (u - cx).hypot(((v - 0.5).abs() - len).max(0.)) < 0.043 {
                color = STROKES[i];
            }
        }
        *p = image::Rgba(color);
    }
    let small = image::imageops::resize(&image, 256, 256, image::imageops::FilterType::Lanczos3);
    small.save(out.join("voxtrack.png")).unwrap();
    let ico = out.join("voxtrack.ico");
    small.save(&ico).unwrap();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico.to_str().unwrap())
            .set("FileDescription", "VoxTrack local transcription")
            .set("ProductName", "VoxTrack")
            .set("OriginalFilename", "VoxTrack.exe");
        res.compile()
            .expect("Windows SDK resource compiler is required");
    }
}
