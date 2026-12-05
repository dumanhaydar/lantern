//! Correction des photosites de mise au point du capteur.
//!
//! Le capteur de l'EOS M réserve des photosites rouges et bleus à l'autofocus.
//! Ils ne mesurent pas la même chose que leurs voisins et apparaissent comme
//! une trame régulière de points colorés dans l'image brute.
//!
//! Leur disposition est périodique : 12 photosites par pavé de 24 colonnes sur
//! 60 lignes (relevé sur des fichiers du boîtier). Seul le décalage du pavé
//! dépend du cadre enregistré. Il est retrouvé à l'ouverture du fichier, en
//! cherchant où ce motif s'écarte le plus de son voisinage sur quelques images.
//! Les photosites trouvés sont ensuite remplacés, dans chaque image, par
//! l'interpolation de leurs voisins de même couleur.

use crate::mlv::{MlvError, MlvFile};

const PY: usize = 60;
const PX: usize = 24;

/// Positions (ligne, colonne) des photosites de mise au point dans un pavé.
const PATTERN: [(usize, usize); 12] = [
    (3, 23),
    (6, 0),
    (18, 12),
    (20, 6),
    (21, 11),
    (25, 5),
    (33, 23),
    (36, 0),
    (48, 12),
    (50, 18),
    (51, 11),
    (55, 17),
];

/// Carte des photosites à corriger, pour un fichier donné.
#[derive(Clone)]
pub struct FocusMap {
    /// `marked[(y % 60) * 24 + (x % 24)]`
    marked: Vec<bool>,
    /// Écart moyen mesuré sur le motif, relatif au voisinage (pour information).
    pub strength: f32,
}

impl FocusMap {
    /// Cherche le motif dans le fichier. `None` s'il n'apparaît pas nettement :
    /// autre capteur, ou scène trop sombre pour le mesurer.
    pub fn detect(mlv: &mut MlvFile) -> Result<Option<FocusMap>, MlvError> {
        let (w, h) = (mlv.raw.width, mlv.raw.height);
        let total = mlv.frame_count();
        if total == 0 || w < 2 * PX || h < 2 * PY {
            return Ok(None);
        }

        // moyenne de quelques images réparties dans la prise : le bruit s'efface,
        // les photosites de mise au point restent
        let samples = total.min(12);
        let mut mean = vec![0f32; w * h];
        let mut frame = Vec::new();
        let mut used = 0;
        for k in 0..samples {
            let index = k * total / samples;
            if mlv.read_frame(index, &mut frame).is_err() {
                continue;
            }
            for (m, &v) in mean.iter_mut().zip(frame.iter()) {
                *m += v as f32;
            }
            used += 1;
        }
        if used == 0 {
            return Ok(None);
        }
        let black = mlv.raw.black_level as f32;
        for m in mean.iter_mut() {
            *m = *m / used as f32 - black;
        }

        // écart de chaque photosite à ses quatre voisins de même couleur, mesuré
        // seulement là où l'image est assez claire et unie, puis médiane par
        // position dans le pavé
        let mut values: Vec<Vec<f32>> = vec![Vec::new(); PY * PX];
        for y in 4..h - 4 {
            for x in 4..w - 4 {
                let i = y * w + x;
                let mut n = [mean[i - 2], mean[i + 2], mean[i - 2 * w], mean[i + 2 * w]];
                n.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let med = 0.5 * (n[1] + n[2]);
                if med > 40.0 && (n[3] - n[0]) < 0.25 * med {
                    values[(y % PY) * PX + (x % PX)].push((mean[i] - med) / med);
                }
            }
        }
        let mut table = vec![0f32; PY * PX];
        for (t, v) in table.iter_mut().zip(values.iter_mut()) {
            if v.len() >= 24 {
                let mid = v.len() / 2;
                v.select_nth_unstable_by(mid, |a, b| a.partial_cmp(b).unwrap());
                *t = v[mid];
            }
        }

        // décalage du pavé : celui où le motif s'écarte le plus de son voisinage
        let score = |oy: usize, ox: usize| -> f32 {
            PATTERN.iter().map(|&(py, px)| table[((py + oy) % PY) * PX + (px + ox) % PX]).sum::<f32>() / PATTERN.len() as f32
        };
        let mut best = (0usize, 0usize, f32::MIN);
        let mut second = f32::MIN;
        for oy in 0..PY {
            for ox in 0..PX {
                let s = score(oy, ox);
                if s > best.2 {
                    second = best.2;
                    best = (oy, ox, s);
                } else if s > second {
                    second = s;
                }
            }
        }

        // Le motif doit ressortir nettement : au moins 1,5 % d'écart moyen. Une
        // partie du motif se répète toutes les 30 lignes, si bien qu'un décalage de
        // 30 lignes en retrouve les deux tiers : on demande seulement que le
        // meilleur décalage dépasse le suivant d'un quart.
        if best.2 < 0.015 || best.2 < 1.25 * second.max(0.0) {
            return Ok(None);
        }

        let mut marked = vec![false; PY * PX];
        for &(py, px) in PATTERN.iter() {
            marked[((py + best.0) % PY) * PX + (px + best.1) % PX] = true;
        }
        Ok(Some(FocusMap { marked, strength: best.2 }))
    }

    /// Remplace les photosites de mise au point par l'interpolation de leurs
    /// voisins de même couleur, dans la direction où l'image varie le moins.
    pub fn fix(&self, bayer: &mut [u16], width: usize, height: usize) {
        for y in 0..height {
            let row_marks = &self.marked[(y % PY) * PX..(y % PY) * PX + PX];
            if !row_marks.iter().any(|&m| m) {
                continue;
            }
            for (px, &m) in row_marks.iter().enumerate() {
                if !m {
                    continue;
                }
                let mut x = px;
                while x < width {
                    let i = y * width + x;
                    let left = if x >= 2 { Some(bayer[i - 2] as i32) } else { None };
                    let right = if x + 2 < width { Some(bayer[i + 2] as i32) } else { None };
                    let up = if y >= 2 { Some(bayer[i - 2 * width] as i32) } else { None };
                    let down = if y + 2 < height { Some(bayer[i + 2 * width] as i32) } else { None };
                    let v = match (left, right, up, down) {
                        (Some(l), Some(r), Some(u), Some(d)) => {
                            if (l - r).abs() <= (u - d).abs() {
                                (l + r + 1) / 2
                            } else {
                                (u + d + 1) / 2
                            }
                        }
                        (Some(l), Some(r), _, _) => (l + r + 1) / 2,
                        (_, _, Some(u), Some(d)) => (u + d + 1) / 2,
                        _ => left.or(right).or(up).or(down).unwrap_or(bayer[i] as i32),
                    };
                    bayer[i] = v as u16;
                    x += PX;
                }
            }
        }
    }
}
