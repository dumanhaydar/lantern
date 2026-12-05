//! Encodeur Apple ProRes 4444, écrit d'après la description publique du flux
//! (SMPTE RDD 36). Images progressives, 4:4:4, sans canal alpha.
//!
//! Principe du flux :
//! - l'image est découpée en macroblocs de 16 x 16, regroupés en tranches d'au
//!   plus 8 macroblocs de large sur une ligne ;
//! - chaque plan d'une tranche est transformé par blocs de 8 x 8 (DCT), quantifié,
//!   puis codé : d'abord toutes les composantes continues, ensuite les autres
//!   coefficients, fréquence par fréquence à travers tous les blocs de la tranche ;
//! - le codage entropique mélange code de Rice et code exp-Golomb, la table
//!   utilisée dépendant de la valeur précédente.
//!
//! Les échantillons d'entrée sont sur 12 bits. Le flux ne déclare pas de
//! profondeur : un décodeur 10 bits arrondit, un décodeur 12 bits garde tout.

use std::f32::consts::PI;

/// Ordre de parcours des 64 coefficients d'un bloc (images progressives).
const SCAN: [u8; 64] = [
    0, 1, 8, 9, 2, 3, 10, 11, 16, 17, 24, 25, 18, 19, 26, 27, 4, 5, 12, 20, 13, 6, 7, 14, 21, 28,
    29, 22, 15, 23, 30, 31, 32, 33, 40, 48, 41, 34, 35, 42, 49, 56, 57, 50, 43, 36, 37, 44, 51, 58,
    59, 52, 45, 38, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Table de code de la première composante continue d'une tranche.
const FIRST_DC_CB: u8 = 0xB8;
/// Tables de code des composantes continues suivantes, selon le code précédent.
const DC_CB: [u8; 7] = [0x04, 0x28, 0x28, 0x4D, 0x4D, 0x70, 0x70];
/// Tables de code des longueurs de zéros, selon la longueur précédente.
const RUN_CB: [u8; 16] = [
    0x06, 0x06, 0x05, 0x05, 0x04, 0x29, 0x29, 0x29, 0x29, 0x28, 0x28, 0x28, 0x28, 0x28, 0x28, 0x4C,
];
/// Tables de code des niveaux, selon le niveau précédent.
const LEVEL_CB: [u8; 10] = [0x04, 0x0A, 0x05, 0x06, 0x04, 0x28, 0x28, 0x28, 0x28, 0x4C];

/// Matrice de quantification du profil 4444 : uniforme.
const QMAT: u8 = 4;

/// Étiquettes couleur écrites dans l'en-tête de l'image et dans le conteneur.
#[derive(Clone, Copy, Debug)]
pub struct ColorTags {
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
}

impl ColorTags {
    /// Rec.709 pour les trois.
    pub const REC709: ColorTags = ColorTags { primaries: 1, transfer: 1, matrix: 1 };
}

/// Écriture de bits, poids fort en premier.
struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    nbits: u32,
}

impl BitWriter {
    fn new() -> Self {
        BitWriter { out: Vec::with_capacity(4096), acc: 0, nbits: 0 }
    }

    #[inline]
    fn put(&mut self, n: u32, value: u32) {
        debug_assert!(n <= 32);
        if n == 0 {
            return;
        }
        let v = (value as u64) & ((1u64 << n) - 1);
        self.acc = (self.acc << n) | v;
        self.nbits += n;
        while self.nbits >= 8 {
            self.nbits -= 8;
            self.out.push((self.acc >> self.nbits) as u8);
        }
    }

    /// Complète le dernier octet par des zéros et rend les octets écrits.
    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            let pad = 8 - self.nbits;
            self.acc <<= pad;
            self.out.push(self.acc as u8);
            self.nbits = 0;
        }
        self.out
    }
}

/// Écrit `val` avec la table `codebook` : code de Rice pour les petites
/// valeurs, exp-Golomb au-delà d'un seuil.
#[inline]
fn put_vlc(bw: &mut BitWriter, codebook: u8, val: u32) {
    let switch_bits = (codebook & 3) as u32 + 1;
    let rice_order = (codebook >> 5) as u32;
    let exp_order = ((codebook >> 2) & 7) as u32;
    let switch_val = switch_bits << rice_order;

    if val >= switch_val {
        let v = val - switch_val + (1 << exp_order);
        let exponent = 31 - v.leading_zeros();
        // les zéros de préfixe peuvent dépasser 32 bits en théorie : par morceaux
        let mut zeros = exponent - exp_order + switch_bits;
        while zeros > 24 {
            bw.put(24, 0);
            zeros -= 24;
        }
        bw.put(zeros, 0);
        bw.put(exponent + 1, v);
    } else {
        let exponent = val >> rice_order;
        bw.put(exponent, 0);
        bw.put(1, 1);
        if rice_order > 0 {
            bw.put(rice_order, val);
        }
    }
}

/// Entier signé vers code non signé : 0, -1, 1, -2, 2... -> 0, 1, 2, 3, 4...
#[inline]
fn signed_code(x: i32) -> u32 {
    ((x << 1) ^ (x >> 31)) as u32
}

/// DCT 8 x 8 orthonormée, séparable.
struct Dct {
    /// cos[u][x] = c(u) * cos((2x + 1) u pi / 16)
    t: [[f32; 8]; 8],
}

impl Dct {
    fn new() -> Self {
        let mut t = [[0f32; 8]; 8];
        for (u, row) in t.iter_mut().enumerate() {
            let c = if u == 0 { (1.0f32 / 8.0).sqrt() } else { (2.0f32 / 8.0).sqrt() };
            for (x, v) in row.iter_mut().enumerate() {
                *v = c * (((2 * x + 1) as f32) * (u as f32) * PI / 16.0).cos();
            }
        }
        Dct { t }
    }

    #[inline]
    fn forward(&self, block: &mut [f32; 64]) {
        let mut tmp = [0f32; 64];
        // lignes
        for y in 0..8 {
            let r = &block[y * 8..y * 8 + 8];
            for u in 0..8 {
                let t = &self.t[u];
                tmp[y * 8 + u] = r[0] * t[0]
                    + r[1] * t[1]
                    + r[2] * t[2]
                    + r[3] * t[3]
                    + r[4] * t[4]
                    + r[5] * t[5]
                    + r[6] * t[6]
                    + r[7] * t[7];
            }
        }
        // colonnes
        for x in 0..8 {
            for v in 0..8 {
                let t = &self.t[v];
                let mut s = 0f32;
                for y in 0..8 {
                    s += tmp[y * 8 + x] * t[y];
                }
                block[v * 8 + x] = s;
            }
        }
    }
}

/// Encodeur ProRes 4444 pour une taille d'image donnée.
pub struct ProresEncoder {
    pub width: usize,
    pub height: usize,
    mb_h: usize,
    qscale: u8,
    color: ColorTags,
    dct: Dct,
    /// (colonne du premier macrobloc, nombre de macroblocs) pour chaque tranche d'une ligne
    row_slices: Vec<(usize, usize)>,
    threads: usize,
}

/// Une image 4:4:4 en trois plans de `width * height` échantillons sur 12 bits
/// (0..=4095), dans l'ordre Y, Cb, Cr.
pub struct Frame444<'a> {
    pub y: &'a [u16],
    pub cb: &'a [u16],
    pub cr: &'a [u16],
}

impl ProresEncoder {
    /// `qscale` : pas de quantification, de 1 (qualité maximale, fichiers lourds)
    /// à 16 environ. 2 à 4 donne une image visuellement sans perte.
    pub fn new(width: usize, height: usize, qscale: u8, color: ColorTags) -> Self {
        assert!(width > 0 && height > 0 && width <= 65535 && height <= 65535);
        let mb_w = (width + 15) / 16;
        let mb_h = (height + 15) / 16;

        // tranches de 8 macroblocs, puis de taille décroissante en bout de ligne
        let mut row_slices = Vec::new();
        let mut x = 0;
        let mut n = 8;
        while x < mb_w {
            while mb_w - x < n {
                n >>= 1;
            }
            row_slices.push((x, n));
            x += n;
        }

        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        ProresEncoder {
            width,
            height,
            mb_h,
            qscale: qscale.clamp(1, 128),
            color,
            dct: Dct::new(),
            row_slices,
            threads,
        }
    }

    /// Nombre de fils d'exécution utilisés pour encoder les tranches.
    pub fn set_threads(&mut self, n: usize) {
        self.threads = n.max(1);
    }

    /// Code un plan d'une tranche et rend ses octets.
    /// `chroma` : dans un macrobloc 4:4:4, les blocs de chrominance sont rangés
    /// par colonnes (haut, bas, puis colonne suivante), ceux de luminance par lignes.
    fn encode_plane(&self, plane: &[u16], mb_x: usize, mb_y: usize, mb_count: usize, chroma: bool) -> Vec<u8> {
        let nblocks = mb_count * 4;
        let mut coefs = vec![0i32; nblocks * 64];
        let step = (QMAT as f32) * (self.qscale as f32);
        let (w, h) = (self.width, self.height);

        let mut blk = [0f32; 64];
        for mb in 0..mb_count {
            for b in 0..4 {
                let (ox, oy) = if chroma { (b >> 1, b & 1) } else { (b & 1, b >> 1) };
                let bx = (mb_x + mb) * 16 + ox * 8;
                let by = mb_y * 16 + oy * 8;
                // hors de l'image : on répète le dernier pixel de la ligne ou de la colonne
                for y in 0..8 {
                    let sy = (by + y).min(h - 1);
                    let row = &plane[sy * w..sy * w + w];
                    for x in 0..8 {
                        let sx = (bx + x).min(w - 1);
                        blk[y * 8 + x] = row[sx] as f32;
                    }
                }
                self.dct.forward(&mut blk);

                let out = &mut coefs[(mb * 4 + b) * 64..(mb * 4 + b) * 64 + 64];
                // composante continue : le niveau moyen (2048 sur 12 bits) est retiré
                out[0] = ((blk[0] - 16384.0) / step).round() as i32;
                for i in 1..64 {
                    out[i] = (blk[i] / step).round() as i32;
                }
            }
        }

        let mut bw = BitWriter::new();

        // composantes continues : la première, puis les écarts
        let mut prev_dc = coefs[0];
        put_vlc(&mut bw, FIRST_DC_CB, signed_code(prev_dc));
        let mut codebook = 5usize;
        let mut sign = 0i32;
        for b in 1..nblocks {
            let dc = coefs[b * 64];
            let mut delta = dc - prev_dc;
            let new_sign = delta >> 31;
            delta = (delta ^ sign) - sign;
            let code = signed_code(delta);
            put_vlc(&mut bw, DC_CB[codebook], code);
            codebook = (code as usize).min(6);
            sign = new_sign;
            prev_dc = dc;
        }

        // autres coefficients : fréquence par fréquence, à travers tous les blocs
        let mut prev_run = 4usize;
        let mut prev_level = 2usize;
        let mut run = 0u32;
        for &pos in SCAN.iter().skip(1) {
            let pos = pos as usize;
            for b in 0..nblocks {
                let v = coefs[b * 64 + pos];
                if v != 0 {
                    put_vlc(&mut bw, RUN_CB[prev_run], run);
                    prev_run = (run as usize).min(15);
                    let abs = v.unsigned_abs();
                    put_vlc(&mut bw, LEVEL_CB[prev_level], abs - 1);
                    prev_level = (abs as usize).min(9);
                    bw.put(1, (v < 0) as u32);
                    run = 0;
                } else {
                    run += 1;
                }
            }
        }
        bw.finish()
    }

    /// Code une tranche complète (en-tête et trois plans).
    fn encode_slice(&self, f: &Frame444, mb_x: usize, mb_y: usize, mb_count: usize) -> Vec<u8> {
        let y = self.encode_plane(f.y, mb_x, mb_y, mb_count, false);
        let u = self.encode_plane(f.cb, mb_x, mb_y, mb_count, true);
        let v = self.encode_plane(f.cr, mb_x, mb_y, mb_count, true);
        assert!(y.len() < 65536 && u.len() < 65536, "tranche trop grosse");

        let mut s = Vec::with_capacity(6 + y.len() + u.len() + v.len());
        s.push(6 << 3); // taille de l'en-tête de tranche, en octets, sur les 5 bits de poids fort
        s.push(self.qscale);
        s.extend_from_slice(&(y.len() as u16).to_be_bytes());
        s.extend_from_slice(&(u.len() as u16).to_be_bytes());
        s.extend_from_slice(&y);
        s.extend_from_slice(&u);
        s.extend_from_slice(&v);
        assert!(s.len() < 65536, "tranche trop grosse");
        s
    }

    /// Encode une image et rend l'échantillon complet, tel qu'il se range dans
    /// le fichier QuickTime.
    pub fn encode(&self, f: &Frame444) -> Vec<u8> {
        let n = self.width * self.height;
        assert!(f.y.len() >= n && f.cb.len() >= n && f.cr.len() >= n);

        // liste des tranches, dans l'ordre du flux
        let mut jobs = Vec::with_capacity(self.mb_h * self.row_slices.len());
        for mb_y in 0..self.mb_h {
            for &(mb_x, cnt) in &self.row_slices {
                jobs.push((mb_x, mb_y, cnt));
            }
        }

        // encodage des tranches en parallèle : elles sont indépendantes
        let nthreads = self.threads.min(jobs.len()).max(1);
        let mut slices: Vec<Vec<u8>> = vec![Vec::new(); jobs.len()];
        if nthreads == 1 {
            for (i, &(x, y, c)) in jobs.iter().enumerate() {
                slices[i] = self.encode_slice(f, x, y, c);
            }
        } else {
            let chunk = (jobs.len() + nthreads - 1) / nthreads;
            std::thread::scope(|scope| {
                for (jc, sc) in jobs.chunks(chunk).zip(slices.chunks_mut(chunk)) {
                    scope.spawn(move || {
                        for (j, s) in jc.iter().zip(sc.iter_mut()) {
                            *s = self.encode_slice(f, j.0, j.1, j.2);
                        }
                    });
                }
            });
        }

        let slices_len: usize = slices.iter().map(|s| s.len()).sum();
        let mut out = Vec::with_capacity(8 + 148 + 8 + 2 * slices.len() + slices_len);

        // --- atome de l'image ---
        out.extend_from_slice(&[0, 0, 0, 0]); // taille totale, complétée à la fin
        out.extend_from_slice(b"icpf");

        // --- en-tête de l'image (148 octets) ---
        out.extend_from_slice(&148u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes()); // version 1 : 4:4:4
        out.extend_from_slice(b"cnem"); // identifiant de l'encodeur
        out.extend_from_slice(&(self.width as u16).to_be_bytes());
        out.extend_from_slice(&(self.height as u16).to_be_bytes());
        out.push(0xC0); // 4:4:4, image progressive
        out.push(0);
        out.push(self.color.primaries);
        out.push(self.color.transfer);
        out.push(self.color.matrix);
        out.push(0x40); // format source 4:4:4, pas de canal alpha
        out.push(0);
        out.push(0x03); // les deux matrices de quantification suivent
        out.extend_from_slice(&[QMAT; 64]); // luminance
        out.extend_from_slice(&[QMAT; 64]); // chrominance

        // --- en-tête du plan d'image ---
        let pic_start = out.len();
        out.push(8 << 3); // taille de cet en-tête
        out.extend_from_slice(&[0, 0, 0, 0]); // taille du plan d'image, complétée plus bas
        out.extend_from_slice(&(slices.len() as u16).to_be_bytes());
        out.push(0x30); // tranches de 2^3 macroblocs de large, 2^0 de haut

        // --- table des tailles de tranches, puis les tranches ---
        for s in &slices {
            out.extend_from_slice(&(s.len() as u16).to_be_bytes());
        }
        for s in &slices {
            out.extend_from_slice(s);
        }

        let pic_size = (out.len() - pic_start) as u32;
        out[pic_start + 1..pic_start + 5].copy_from_slice(&pic_size.to_be_bytes());
        let total = out.len() as u32;
        out[0..4].copy_from_slice(&total.to_be_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlc_petites_valeurs() {
        // table 0x04 : ordre de Rice 0, exp-Golomb d'ordre 1, bascule après 1 bit
        let mut bw = BitWriter::new();
        put_vlc(&mut bw, 0x04, 0); // "1"
        let b = bw.finish();
        assert_eq!(b, vec![0x80]);
    }

    #[test]
    fn code_signe() {
        assert_eq!(signed_code(0), 0);
        assert_eq!(signed_code(-1), 1);
        assert_eq!(signed_code(1), 2);
        assert_eq!(signed_code(-2), 3);
    }

    #[test]
    fn tranches_en_bout_de_ligne() {
        // 158 macroblocs : 19 tranches de 8, puis 4 et 2
        let e = ProresEncoder::new(2520, 1080, 2, ColorTags::REC709);
        let total: usize = e.row_slices.iter().map(|s| s.1).sum();
        assert_eq!(total, 158);
        assert_eq!(e.row_slices.last().unwrap().1, 2);
    }
}
