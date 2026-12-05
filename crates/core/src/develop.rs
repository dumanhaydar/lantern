//! Développement d'une image : de la mosaïque de Bayer du capteur à une image
//! couleur prête à encoder.
//!
//! Étapes :
//! 1. niveaux : on retire le noir, on ramène le blanc à 1 ;
//! 2. balance des blancs, puis écrêtage à 1 pour garder des hautes lumières neutres ;
//! 3. dématriçage (Malvar, He et Cutler, 2004 : interpolation linéaire 5 x 5
//!    corrigée par le gradient des autres couleurs) ;
//! 4. couleur : du capteur vers l'espace de sortie, par la matrice du boîtier ;
//! 5. courbe : Log (ARRI LogC3, espace ARRI Wide Gamut 3) ou Rec.709 ;
//! 6. passage en Y'CbCr (coefficients Rec.709, plage vidéo) sur 12 bits.

use crate::mlv::RawInfo;
use crate::prores::ColorTags;

/// Rendu de l'image exportée.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// Image plate qui garde toute la dynamique : courbe ARRI LogC3 (EI 800),
    /// primaires ARRI Wide Gamut 3. À interpréter comme telle à l'étalonnage.
    Log,
    /// Image prête à voir : primaires Rec.709, gamma 2,4, hautes lumières adoucies.
    Rec709,
}

#[derive(Clone, Copy, Debug)]
pub struct DevelopParams {
    pub look: Look,
    /// Correction d'exposition, en diaphragmes.
    pub exposure: f32,
    /// Gains rouge, vert, bleu. `None` : ceux enregistrés par le boîtier.
    pub wb_gains: Option<[f32; 3]>,
}

impl Default for DevelopParams {
    fn default() -> Self {
        DevelopParams { look: Look::Log, exposure: 0.0, wb_gains: None }
    }
}

impl Look {
    /// Étiquettes couleur du fichier. Le format QuickTime ne sait pas désigner
    /// LogC3 ni Wide Gamut : les fichiers Log sont étiquetés Rec.709, comme le
    /// font la plupart des caméras, et s'interprètent à l'étalonnage.
    pub fn color_tags(self) -> ColorTags {
        ColorTags::REC709
    }
}

type M3 = [[f32; 3]; 3];

fn mul(a: &M3, b: &M3) -> M3 {
    let mut r = [[0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    r
}

fn inv(m: &M3) -> M3 {
    let (a, b, c) = (m[0][0] as f64, m[0][1] as f64, m[0][2] as f64);
    let (d, e, f) = (m[1][0] as f64, m[1][1] as f64, m[1][2] as f64);
    let (g, h, i) = (m[2][0] as f64, m[2][1] as f64, m[2][2] as f64);
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    let s = 1.0 / det;
    [
        [((e * i - f * h) * s) as f32, ((c * h - b * i) * s) as f32, ((b * f - c * e) * s) as f32],
        [((f * g - d * i) * s) as f32, ((a * i - c * g) * s) as f32, ((c * d - a * f) * s) as f32],
        [((d * h - e * g) * s) as f32, ((b * g - a * h) * s) as f32, ((a * e - b * d) * s) as f32],
    ]
}

/// Matrice RVB vers XYZ d'un espace défini par ses primaires et son blanc (xy).
fn rgb_to_xyz(prim: [[f64; 2]; 3], white: [f64; 2]) -> M3 {
    let xyz = |p: [f64; 2]| [p[0] / p[1], 1.0, (1.0 - p[0] - p[1]) / p[1]];
    let (r, g, b, w) = (xyz(prim[0]), xyz(prim[1]), xyz(prim[2]), xyz(white));
    let m: M3 = [
        [r[0] as f32, g[0] as f32, b[0] as f32],
        [r[1] as f32, g[1] as f32, b[1] as f32],
        [r[2] as f32, g[2] as f32, b[2] as f32],
    ];
    let mi = inv(&m);
    let s: Vec<f32> = (0..3)
        .map(|i| mi[i][0] * w[0] as f32 + mi[i][1] * w[1] as f32 + mi[i][2] * w[2] as f32)
        .collect();
    let mut out = m;
    for row in out.iter_mut() {
        for (j, v) in row.iter_mut().enumerate() {
            *v *= s[j];
        }
    }
    out
}

const D65: [f64; 2] = [0.3127, 0.3290];
const REC709: [[f64; 2]; 3] = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]];
const ARRI_WG3: [[f64; 2]; 3] = [[0.6840, 0.3130], [0.2210, 0.8480], [0.0861, -0.1020]];

/// Courbe ARRI LogC3, EI 800 : lumière de scène (0,18 = gris moyen) vers signal.
#[inline]
fn logc3(x: f32) -> f32 {
    const CUT: f32 = 0.010591;
    const A: f32 = 5.555556;
    const B: f32 = 0.052272;
    const C: f32 = 0.247190;
    const D: f32 = 0.385537;
    const E: f32 = 5.367655;
    const F: f32 = 0.092809;
    if x > CUT {
        C * (A * x + B).log10() + D
    } else {
        E * x + F
    }
}

/// Rec.709 prêt à voir : épaule douce au-dessus de 0,8 puis gamma 2,4.
#[inline]
fn rec709_curve(x: f32) -> f32 {
    let x = x.max(0.0);
    let y = if x > 0.8 { 0.8 + 0.2 * (1.0 - (-(x - 0.8) / 0.2).exp()) } else { x };
    y.powf(1.0 / 2.4)
}

/// Le gris moyen (18 %) se trouve environ trois diaphragmes sous la saturation
/// du capteur : une valeur capteur de 1 correspond à 1,42 en lumière de scène.
const SENSOR_TO_SCENE: f32 = 0.18 / 0.127;

/// Table de la courbe de sortie, indexée par la lumière de scène.
struct Curve {
    lut: Vec<f32>,
    scale: f32,
}

impl Curve {
    const MAX: f32 = 8.0;
    const N: usize = 1 << 16;

    fn new(look: Look) -> Self {
        // index proportionnel à la racine carrée : plus de finesse dans les ombres
        let lut = (0..=Self::N)
            .map(|i| {
                let t = i as f32 / Self::N as f32;
                let x = t * t * Self::MAX;
                match look {
                    Look::Log => logc3(x),
                    Look::Rec709 => rec709_curve(x),
                }
            })
            .collect();
        Curve { lut, scale: Self::N as f32 / Self::MAX.sqrt() }
    }

    #[inline]
    fn at(&self, x: f32) -> f32 {
        let t = (x.max(0.0).sqrt() * self.scale).min(Self::N as f32 - 1.0);
        let i = t as usize;
        let f = t - i as f32;
        self.lut[i] + (self.lut[i + 1] - self.lut[i]) * f
    }
}

/// Développeur d'images pour un fichier donné.
pub struct Developer {
    width: usize,
    height: usize,
    black: f32,
    range: f32,
    /// couleur du photosite pour (ligne & 1, colonne & 1) : 0 rouge, 1 vert, 2 bleu
    cfa: [u8; 4],
    gains: [f32; 3],
    /// capteur (après balance des blancs) vers l'espace de sortie, exposition comprise
    matrix: M3,
    curve: Curve,
    threads: usize,
}

/// Image développée : trois plans Y', Cb, Cr sur 12 bits.
pub struct Developed {
    pub y: Vec<u16>,
    pub cb: Vec<u16>,
    pub cr: Vec<u16>,
}

impl Developed {
    pub fn new(width: usize, height: usize) -> Self {
        let n = width * height;
        Developed { y: vec![0; n], cb: vec![0; n], cr: vec![0; n] }
    }
}

impl Developer {
    pub fn new(raw: &RawInfo, camera_gains: Option<[f32; 3]>, p: &DevelopParams) -> Self {
        let cm = &raw.color_matrix;
        let xyz_to_cam: M3 = [[cm[0], cm[1], cm[2]], [cm[3], cm[4], cm[5]], [cm[6], cm[7], cm[8]]];

        // Rec.709 linéaire vers capteur, lignes normalisées : le blanc du capteur
        // équilibré correspond au blanc de l'espace de sortie
        let mut rgb_to_cam = mul(&xyz_to_cam, &rgb_to_xyz(REC709, D65));
        for row in rgb_to_cam.iter_mut() {
            let s: f32 = row.iter().sum();
            for v in row.iter_mut() {
                *v /= s;
            }
        }
        let cam_to_709 = inv(&rgb_to_cam);

        let mut gains = p.wb_gains.or(camera_gains).unwrap_or_else(|| {
            // à défaut : balance pour la lumière du jour, tirée de la matrice
            let w = rgb_to_xyz(REC709, D65);
            let white = [w[0][0] + w[0][1] + w[0][2], w[1][0] + w[1][1] + w[1][2], w[2][0] + w[2][1] + w[2][2]];
            let cam: Vec<f32> =
                (0..3).map(|i| xyz_to_cam[i][0] * white[0] + xyz_to_cam[i][1] * white[1] + xyz_to_cam[i][2] * white[2]).collect();
            [cam[1] / cam[0], 1.0, cam[1] / cam[2]]
        });
        // le plus petit gain vaut 1 : aucun canal n'est atténué avant l'écrêtage
        let min = gains.iter().cloned().fold(f32::MAX, f32::min).max(1e-6);
        for g in gains.iter_mut() {
            *g /= min;
        }

        let exposure = SENSOR_TO_SCENE * 2f32.powf(p.exposure);
        let to_out = match p.look {
            Look::Rec709 => cam_to_709,
            Look::Log => {
                let m709_to_awg = mul(&inv(&rgb_to_xyz(ARRI_WG3, D65)), &rgb_to_xyz(REC709, D65));
                mul(&m709_to_awg, &cam_to_709)
            }
        };
        let mut matrix = to_out;
        for row in matrix.iter_mut() {
            for v in row.iter_mut() {
                *v *= exposure;
            }
        }

        Developer {
            width: raw.width,
            height: raw.height,
            black: raw.black_level as f32,
            range: (raw.white_level - raw.black_level) as f32,
            cfa: raw.cfa,
            gains,
            matrix,
            curve: Curve::new(p.look),
            threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        }
    }

    pub fn set_threads(&mut self, n: usize) {
        self.threads = n.max(1);
    }

    #[inline]
    fn color_at(&self, y: usize, x: usize) -> usize {
        self.cfa[(y & 1) * 2 + (x & 1)] as usize
    }

    /// Développe une mosaïque de Bayer en Y'CbCr 12 bits.
    pub fn develop(&self, bayer: &[u16], out: &mut Developed) {
        let (w, h) = (self.width, self.height);
        assert!(bayer.len() >= w * h && out.y.len() >= w * h);

        // --- 1 et 2 : niveaux, balance, écrêtage, dans un plan bordé de 2 photosites ---
        let pw = w + 4;
        let ph = h + 4;
        let mut plane = vec![0f32; pw * ph];
        let inv_range = 1.0 / self.range;
        for y in 0..h {
            let row = &bayer[y * w..y * w + w];
            let dst = &mut plane[(y + 2) * pw + 2..(y + 2) * pw + 2 + w];
            let g0 = self.gains[self.color_at(y, 0)];
            let g1 = self.gains[self.color_at(y, 1)];
            for (x, (d, &v)) in dst.iter_mut().zip(row.iter()).enumerate() {
                let g = if x & 1 == 0 { g0 } else { g1 };
                *d = ((v as f32 - self.black) * inv_range * g).min(1.0);
            }
        }
        // bords : miroir par pas de 2, pour garder la couleur de chaque photosite
        for y in 2..h + 2 {
            let r = y * pw;
            plane[r] = plane[r + 4];
            plane[r + 1] = plane[r + 3];
            plane[r + w + 2] = plane[r + w];
            plane[r + w + 3] = plane[r + w - 1];
        }
        for k in 0..pw {
            plane[k] = plane[4 * pw + k];
            plane[pw + k] = plane[3 * pw + k];
            plane[(h + 2) * pw + k] = plane[h * pw + k];
            plane[(h + 3) * pw + k] = plane[(h - 1) * pw + k];
        }

        // --- 3 à 6, par bandes de lignes en parallèle ---
        let plane = &plane;
        let nthreads = self.threads.min(h).max(1);
        let rows_per = (h + nthreads - 1) / nthreads;
        let ys = out.y[..w * h].chunks_mut(rows_per * w);
        let cbs = out.cb[..w * h].chunks_mut(rows_per * w);
        let crs = out.cr[..w * h].chunks_mut(rows_per * w);
        std::thread::scope(|scope| {
            for (band, ((oy, ocb), ocr)) in ys.zip(cbs).zip(crs).enumerate() {
                scope.spawn(move || self.develop_rows(plane, band * rows_per, oy, ocb, ocr));
            }
        });
    }

    /// Rendu rapide pour l'affichage : une image BGRA 8 bits à demi-taille, un
    /// pixel par carré de quatre photosites (rouge, moyenne des deux verts, bleu).
    /// `out` reçoit `(height / 2)` lignes de `stride` octets.
    pub fn preview_half_bgra(&self, bayer: &[u16], out: &mut [u8], stride: usize) {
        let (w, h) = (self.width, self.height);
        let (ow, oh) = (w / 2, h / 2);
        assert!(bayer.len() >= w * h && stride >= ow * 4 && out.len() >= stride * oh);
        let inv_range = 1.0 / self.range;
        let m = &self.matrix;
        // position de chaque couleur dans le carré 2 x 2
        let mut pos = [[0usize; 2]; 3];
        let mut greens = 0;
        for (k, &c) in self.cfa.iter().enumerate() {
            match c {
                0 => pos[0][0] = k,
                2 => pos[2][0] = k,
                _ => {
                    pos[1][greens.min(1)] = k;
                    greens += 1;
                }
            }
        }
        let off = |k: usize| (k / 2) * w + (k % 2);
        let (o_r, o_g1, o_g2, o_b) = (off(pos[0][0]), off(pos[1][0]), off(pos[1][1]), off(pos[2][0]));
        let (gr, gg, gb) = (self.gains[0] * inv_range, self.gains[1] * inv_range * 0.5, self.gains[2] * inv_range);
        let black = self.black;

        let nthreads = self.threads.min(oh).max(1);
        let rows_per = (oh + nthreads - 1) / nthreads;
        std::thread::scope(|scope| {
            for (band, chunk) in out[..stride * oh].chunks_mut(rows_per * stride).enumerate() {
                scope.spawn(move || {
                    for (ry, line) in chunk.chunks_mut(stride).enumerate() {
                        let y = band * rows_per + ry;
                        let base = 2 * y * w;
                        for x in 0..ow {
                            let p = base + 2 * x;
                            let r = ((bayer[p + o_r] as f32 - black) * gr).min(1.0);
                            let g = ((bayer[p + o_g1] as f32 + bayer[p + o_g2] as f32 - 2.0 * black) * gg).min(1.0);
                            let b = ((bayer[p + o_b] as f32 - black) * gb).min(1.0);
                            let lr = self.curve.at(m[0][0] * r + m[0][1] * g + m[0][2] * b);
                            let lg = self.curve.at(m[1][0] * r + m[1][1] * g + m[1][2] * b);
                            let lb = self.curve.at(m[2][0] * r + m[2][1] * g + m[2][2] * b);
                            let px = &mut line[x * 4..x * 4 + 4];
                            px[0] = (lb * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                            px[1] = (lg * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                            px[2] = (lr * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                            px[3] = 255;
                        }
                    }
                });
            }
        });
    }

    /// Rendu pleine taille pour l'affichage : dématriçage complet, BGRA 8 bits.
    /// `out` reçoit `height` lignes de `stride` octets.
    pub fn render_bgra(&self, bayer: &[u16], out: &mut [u8], stride: usize) {
        let (w, h) = (self.width, self.height);
        assert!(stride >= w * 4 && out.len() >= stride * h);
        let mut img = Developed::new(w, h);
        self.develop(bayer, &mut img);
        // retour de Y'CbCr 12 bits vers R'V'B' 8 bits
        for y in 0..h {
            let line = &mut out[y * stride..y * stride + w * 4];
            for x in 0..w {
                let k = y * w + x;
                let yy = (img.y[k] as f32 - 256.0) / 3504.0;
                let cb = (img.cb[k] as f32 - 2048.0) / 3584.0;
                let cr = (img.cr[k] as f32 - 2048.0) / 3584.0;
                let r = yy + 1.5748 * cr;
                let b = yy + 1.8556 * cb;
                let g = (yy - 0.2126 * r - 0.0722 * b) / 0.7152;
                let px = &mut line[x * 4..x * 4 + 4];
                px[0] = (b * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                px[1] = (g * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                px[2] = (r * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                px[3] = 255;
            }
        }
    }

    fn develop_rows(&self, plane: &[f32], y0: usize, oy: &mut [u16], ocb: &mut [u16], ocr: &mut [u16]) {
        let w = self.width;
        let pw = w + 4;
        let m = &self.matrix;
        let rows = oy.len() / w;

        for ry in 0..rows {
            let y = y0 + ry;
            let c = (y + 2) * pw + 2; // photosite (y, 0) dans le plan bordé
            for x in 0..w {
                let p = c + x;
                let v = |dy: isize, dx: isize| plane[(p as isize + dy * pw as isize + dx) as usize];
                let center = v(0, 0);
                let col = self.color_at(y, x);

                // croix à distance 2, voisins directs et diagonales
                let cross2 = v(-2, 0) + v(2, 0) + v(0, -2) + v(0, 2);
                let (r, g, b);
                if col == 1 {
                    // photosite vert : la couleur des voisins de gauche et de droite
                    let horiz = v(0, -1) + v(0, 1);
                    let vert = v(-1, 0) + v(1, 0);
                    let diag = v(-1, -1) + v(-1, 1) + v(1, -1) + v(1, 1);
                    let along_h = (5.0 * center + 4.0 * horiz - diag - (v(0, -2) + v(0, 2)) + 0.5 * (v(-2, 0) + v(2, 0))) / 8.0;
                    let along_v = (5.0 * center + 4.0 * vert - diag - (v(-2, 0) + v(2, 0)) + 0.5 * (v(0, -2) + v(0, 2))) / 8.0;
                    g = center;
                    if self.color_at(y, x + 1) == 0 {
                        r = along_h;
                        b = along_v;
                    } else {
                        r = along_v;
                        b = along_h;
                    }
                } else {
                    let direct = v(-1, 0) + v(1, 0) + v(0, -1) + v(0, 1);
                    let diag = v(-1, -1) + v(-1, 1) + v(1, -1) + v(1, 1);
                    g = (4.0 * center + 2.0 * direct - cross2) / 8.0;
                    let other = (6.0 * center + 2.0 * diag - 1.5 * cross2) / 8.0;
                    if col == 0 {
                        r = center;
                        b = other;
                    } else {
                        r = other;
                        b = center;
                    }
                }

                // couleur de sortie (linéaire), puis courbe
                let lr = self.curve.at(m[0][0] * r + m[0][1] * g + m[0][2] * b);
                let lg = self.curve.at(m[1][0] * r + m[1][1] * g + m[1][2] * b);
                let lb = self.curve.at(m[2][0] * r + m[2][1] * g + m[2][2] * b);

                // Y'CbCr Rec.709, plage vidéo, 12 bits
                let yy = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
                let cb = (lb - yy) / 1.8556;
                let cr = (lr - yy) / 1.5748;
                let k = ry * w + x;
                oy[k] = (256.0 + 3504.0 * yy + 0.5).clamp(16.0, 4079.0) as u16;
                ocb[k] = (2048.0 + 3584.0 * cb + 0.5).clamp(16.0, 4079.0) as u16;
                ocr[k] = (2048.0 + 3584.0 * cr + 0.5).clamp(16.0, 4079.0) as u16;
            }
        }
    }
}
