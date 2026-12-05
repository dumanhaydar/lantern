//! Affiche les informations d'un MLV et écrit une image en brut (u16 petit-boutiste).
//!   cargo run --release --example dump -- fichier.MLV [image] [sortie.raw]
use cinem_mlv_core::mlv::MlvFile;
use std::io::Write;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut m = MlvFile::open(&a[1]).expect("ouverture");
    println!("{} x {}, {} images, {}/{} i/s, compresse={}", m.raw.width, m.raw.height, m.frame_count(), m.fps_num, m.fps_den, m.compressed);
    println!("noir {} blanc {} bits {} motif {:?}", m.raw.black_level, m.raw.white_level, m.raw.bits_per_pixel, m.raw.cfa);
    println!("appareil \"{}\" objectif \"{}\" ISO {} obturation {} us", m.camera, m.lens, m.iso, m.shutter_us);
    println!("balance {:?}", m.wb);
    println!("matrice {:?}", m.raw.color_matrix);
    let idx: usize = a.get(2).map(|s| s.parse().unwrap()).unwrap_or(0);
    let mut raw = Vec::new();
    let t = std::time::Instant::now();
    m.read_frame(idx, &mut raw).expect("lecture de l'image");
    let dt = t.elapsed();
    let (mn, mx) = raw.iter().fold((u16::MAX, 0u16), |(a, b), &v| (a.min(v), b.max(v)));
    let mean = raw.iter().map(|&v| v as f64).sum::<f64>() / raw.len() as f64;
    println!("image {} : {} valeurs, min {} max {} moyenne {:.1}, decodee en {:.1} ms", idx, raw.len(), mn, mx, mean, dt.as_secs_f64() * 1e3);
    if let Some(out) = a.get(3) {
        let mut f = std::io::BufWriter::new(std::fs::File::create(out).unwrap());
        for v in &raw {
            f.write_all(&v.to_le_bytes()).unwrap();
        }
    }
    // toutes les images se décodent-elles ?
    let t = std::time::Instant::now();
    let mut bad = 0;
    for i in 0..m.frame_count() {
        if m.read_frame(i, &mut raw).is_err() {
            bad += 1;
        }
    }
    println!("{} images lues en {:.2} s, {} en erreur", m.frame_count(), t.elapsed().as_secs_f64(), bad);
}
