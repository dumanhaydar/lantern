//! Fabrique un petit film de synthèse pour vérifier l'encodeur avec un décodeur
//! indépendant. Écrit aussi les images source en brut (yuv444p12le).
//!
//!   cargo run --release --example synth -- sortie.mov source.yuv [largeur hauteur images qscale]
use cinem_mlv_core::mov::{MovParams, MovWriter};
use cinem_mlv_core::prores::{ColorTags, Frame444, ProresEncoder};
use std::fs::File;
use std::io::{BufWriter, Write};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let out = &a[1];
    let raw = &a[2];
    let w: usize = a.get(3).map(|s| s.parse().unwrap()).unwrap_or(2520);
    let h: usize = a.get(4).map(|s| s.parse().unwrap()).unwrap_or(1080);
    let n: usize = a.get(5).map(|s| s.parse().unwrap()).unwrap_or(4);
    let q: u8 = a.get(6).map(|s| s.parse().unwrap()).unwrap_or(2);

    let enc = ProresEncoder::new(w, h, q, ColorTags::REC709);
    let params = MovParams { width: w as u32, height: h as u32, fps_num: 24000, fps_den: 1001, color: ColorTags::REC709 };
    let mut mov = MovWriter::new(BufWriter::new(File::create(out).unwrap()), params).unwrap();
    let mut rawf = BufWriter::new(File::create(raw).unwrap());

    let mut seed = 0x1234_5678u32;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let t0 = std::time::Instant::now();
    let mut bytes = 0usize;
    for f in 0..n {
        let mut y = vec![0u16; w * h];
        let mut cb = vec![0u16; w * h];
        let mut cr = vec![0u16; w * h];
        for j in 0..h {
            for i in 0..w {
                let k = j * w + i;
                // dégradés, mire à bords francs, cercles et un peu de bruit
                let g = (i * 3000 / w + 500) as i32;
                let bars = if (i / 97 + j / 61 + f) % 2 == 0 { 300 } else { -300 };
                let dx = i as f32 - w as f32 / 2.0;
                let dy = j as f32 - h as f32 / 2.0;
                let ring = (((dx * dx + dy * dy).sqrt() / 23.0 + f as f32).sin() * 400.0) as i32;
                let noise = (rnd() % 41) as i32 - 20;
                y[k] = (g + bars + ring + noise).clamp(256, 3760) as u16;
                cb[k] = (2048 + (j as i32 * 1200 / h as i32 - 600) + ring / 2 + noise / 2).clamp(256, 3840) as u16;
                cr[k] = (2048 + (i as i32 * 1400 / w as i32 - 700) - bars / 2 + noise / 2).clamp(256, 3840) as u16;
            }
        }
        let frame = enc.encode(&Frame444 { y: &y, cb: &cb, cr: &cr });
        bytes += frame.len();
        mov.write_frame(&frame).unwrap();
        for p in [&y, &cb, &cr] {
            for v in p.iter() {
                rawf.write_all(&v.to_le_bytes()).unwrap();
            }
        }
    }
    let dt = t0.elapsed().as_secs_f64();
    mov.finish().unwrap();
    eprintln!("{} images {}x{} q={} : {:.1} Mo/image, {:.2} s/image (synthese comprise)", n, w, h, q, bytes as f64 / n as f64 / 1e6, dt / n as f64);
}
