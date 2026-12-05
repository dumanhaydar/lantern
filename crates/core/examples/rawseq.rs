//! Écrit plusieurs images brutes à la suite (u16 petit-boutiste), pour analyse.
//!   cargo run --release --example rawseq -- fichier.MLV sortie.raw debut nombre pas
use cinem_mlv_core::mlv::MlvFile;
use std::io::Write;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut m = MlvFile::open(&a[1]).unwrap();
    let (s, n, step): (usize, usize, usize) = (a[3].parse().unwrap(), a[4].parse().unwrap(), a[5].parse().unwrap());
    let mut f = std::io::BufWriter::new(std::fs::File::create(&a[2]).unwrap());
    let mut raw = Vec::new();
    for k in 0..n {
        m.read_frame(s + k * step, &mut raw).unwrap();
        for v in &raw { f.write_all(&v.to_le_bytes()).unwrap(); }
    }
}
