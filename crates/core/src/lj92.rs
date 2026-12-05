//! Décodeur JPEG sans perte (ITU-T T.81, procédé SOF3), tel que l'écrit le
//! boîtier dans les fichiers MLV compressés.
//!
//! Dans un MLV, une image de `largeur x hauteur` photosites est rangée comme un
//! JPEG de `largeur / 2` colonnes à deux composantes : les deux photosites
//! voisins d'une ligne. Les échantillons décodés, pris dans l'ordre, redonnent
//! donc directement la mosaïque de Bayer ligne par ligne.

use std::fmt;

#[derive(Debug)]
pub enum Lj92Error {
    /// Le flux ne commence pas par un marqueur de début d'image.
    NotJpeg,
    /// Marqueur ou table manquant, ou valeur hors des limites prises en charge.
    Unsupported(&'static str),
    /// Données tronquées ou incohérentes.
    Corrupt(&'static str),
}

impl fmt::Display for Lj92Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Lj92Error::NotJpeg => write!(f, "pas un flux JPEG"),
            Lj92Error::Unsupported(s) => write!(f, "JPEG sans perte non pris en charge : {s}"),
            Lj92Error::Corrupt(s) => write!(f, "JPEG sans perte corrompu : {s}"),
        }
    }
}

impl std::error::Error for Lj92Error {}

/// Table de Huffman dépliée : pour chaque préfixe de 16 bits, la longueur du
/// code (0 = invalide) et la catégorie de différence.
struct Huffman {
    lut: Vec<u16>, // (longueur << 8) | categorie
}

impl Huffman {
    fn new(counts: &[u8; 16], symbols: &[u8]) -> Result<Self, Lj92Error> {
        let mut lut = vec![0u16; 1 << 16];
        let mut code: u32 = 0;
        let mut k = 0usize;
        for len in 1..=16u32 {
            for _ in 0..counts[(len - 1) as usize] {
                let sym = *symbols.get(k).ok_or(Lj92Error::Corrupt("table de Huffman"))?;
                k += 1;
                let first = (code << (16 - len)) as usize;
                let n = 1usize << (16 - len);
                if first + n > lut.len() {
                    return Err(Lj92Error::Corrupt("table de Huffman"));
                }
                let entry = ((len as u16) << 8) | sym as u16;
                for e in &mut lut[first..first + n] {
                    *e = entry;
                }
                code += 1;
            }
            code <<= 1;
        }
        Ok(Huffman { lut })
    }
}

/// Lecture de bits, poids fort en premier, dans des données déjà débarrassées
/// des octets de bourrage.
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u64,
    nbits: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader { data, pos: 0, acc: 0, nbits: 0 }
    }

    #[inline]
    fn refill(&mut self) {
        while self.nbits <= 56 {
            let b = if self.pos < self.data.len() { self.data[self.pos] } else { 0 };
            self.pos += 1;
            self.acc |= (b as u64) << (56 - self.nbits);
            self.nbits += 8;
        }
    }

    #[inline]
    fn peek16(&mut self) -> u32 {
        if self.nbits < 32 {
            self.refill();
        }
        (self.acc >> 48) as u32
    }

    #[inline]
    fn skip(&mut self, n: u32) {
        self.acc <<= n;
        self.nbits -= n;
    }

    #[inline]
    fn read(&mut self, n: u32) -> u32 {
        if self.nbits < 32 {
            self.refill();
        }
        let v = (self.acc >> (64 - n)) as u32;
        self.skip(n);
        v
    }

    /// Vrai si on a lu au-delà de la fin des données (à 8 octets près).
    fn overrun(&self) -> bool {
        self.pos > self.data.len() + 8
    }
}

/// Image décodée : `height` lignes de `width * components` échantillons.
pub struct Lj92Image {
    pub width: usize,
    pub height: usize,
    pub components: usize,
    pub precision: u8,
    pub data: Vec<u16>,
}

/// Décode un flux JPEG sans perte complet.
pub fn decode(jpeg: &[u8]) -> Result<Lj92Image, Lj92Error> {
    if jpeg.len() < 4 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return Err(Lj92Error::NotJpeg);
    }

    let mut tables: [Option<Huffman>; 4] = [None, None, None, None];
    let mut sof: Option<(u8, usize, usize, usize)> = None; // précision, hauteur, largeur, composantes
    let mut i = 2usize;

    // --- marqueurs jusqu'au début des données ---
    let (predictor, point_transform, comp_table, scan_start) = loop {
        if i + 4 > jpeg.len() {
            return Err(Lj92Error::Corrupt("fin avant le début des données"));
        }
        if jpeg[i] != 0xFF {
            return Err(Lj92Error::Corrupt("marqueur attendu"));
        }
        let marker = jpeg[i + 1];
        let len = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
        if len < 2 || i + 2 + len > jpeg.len() {
            return Err(Lj92Error::Corrupt("longueur de segment"));
        }
        let body = &jpeg[i + 4..i + 2 + len];
        match marker {
            0xC4 => {
                // une ou plusieurs tables de Huffman
                let mut p = 0usize;
                while p + 17 <= body.len() {
                    let id = (body[p] & 0x0F) as usize;
                    if id >= 4 {
                        return Err(Lj92Error::Unsupported("numéro de table"));
                    }
                    let mut counts = [0u8; 16];
                    counts.copy_from_slice(&body[p + 1..p + 17]);
                    let total: usize = counts.iter().map(|&c| c as usize).sum();
                    if p + 17 + total > body.len() {
                        return Err(Lj92Error::Corrupt("table de Huffman"));
                    }
                    tables[id] = Some(Huffman::new(&counts, &body[p + 17..p + 17 + total])?);
                    p += 17 + total;
                }
            }
            0xC3 => {
                if body.len() < 6 {
                    return Err(Lj92Error::Corrupt("en-tête d'image"));
                }
                let precision = body[0];
                let height = u16::from_be_bytes([body[1], body[2]]) as usize;
                let width = u16::from_be_bytes([body[3], body[4]]) as usize;
                let comps = body[5] as usize;
                if !(2..=16).contains(&precision) || width == 0 || height == 0 || comps == 0 || comps > 4 {
                    return Err(Lj92Error::Unsupported("dimensions ou précision"));
                }
                sof = Some((precision, height, width, comps));
            }
            0xDA => {
                let ns = *body.first().ok_or(Lj92Error::Corrupt("en-tête de balayage"))? as usize;
                if ns == 0 || ns > 4 || body.len() < 1 + 2 * ns + 3 {
                    return Err(Lj92Error::Corrupt("en-tête de balayage"));
                }
                let mut ct = [0usize; 4];
                for (k, slot) in ct.iter_mut().enumerate().take(ns) {
                    *slot = (body[2 + 2 * k] >> 4) as usize;
                }
                let predictor = body[1 + 2 * ns];
                let pt = body[3 + 2 * ns] & 0x0F;
                break (predictor, pt, ct, i + 2 + len);
            }
            0xC0..=0xC2 | 0xC5..=0xCF => {
                return Err(Lj92Error::Unsupported("ce n'est pas un JPEG sans perte"));
            }
            _ => {}
        }
        i += 2 + len;
    };

    let (precision, height, width, comps) = sof.ok_or(Lj92Error::Corrupt("en-tête d'image absent"))?;
    if !(1..=7).contains(&predictor) {
        return Err(Lj92Error::Unsupported("prédicteur"));
    }
    if point_transform != 0 {
        return Err(Lj92Error::Unsupported("transformation de point"));
    }
    let mut huff: Vec<&Huffman> = Vec::with_capacity(comps);
    for &id in comp_table.iter().take(comps) {
        huff.push(tables.get(id).and_then(|t| t.as_ref()).ok_or(Lj92Error::Corrupt("table de Huffman absente"))?);
    }

    // --- données : on retire le bourrage (FF 00 -> FF) et on s'arrête au marqueur suivant ---
    let scan = &jpeg[scan_start..];
    let mut clean = Vec::with_capacity(scan.len());
    let mut p = 0usize;
    while p < scan.len() {
        let b = scan[p];
        if b == 0xFF {
            match scan.get(p + 1) {
                Some(0x00) => {
                    clean.push(0xFF);
                    p += 2;
                }
                // marqueur (fin d'image en général) ou fin des données : on s'arrête
                _ => break,
            }
        } else {
            clean.push(b);
            p += 1;
        }
    }

    let row_len = width * comps;
    let mut out = vec![0u16; row_len * height];
    let mut br = BitReader::new(&clean);
    let half = 1i32 << (precision - 1);

    for y in 0..height {
        for x in 0..width {
            for c in 0..comps {
                // --- différence ---
                let e = huff[c].lut[br.peek16() as usize];
                let len = (e >> 8) as u32;
                if len == 0 {
                    return Err(Lj92Error::Corrupt("code de Huffman inconnu"));
                }
                br.skip(len);
                let ssss = (e & 0xFF) as u32;
                let diff: i32 = match ssss {
                    0 => 0,
                    16 => 32768,
                    1..=15 => {
                        let bits = br.read(ssss) as i32;
                        if bits < (1 << (ssss - 1)) {
                            bits - (1 << ssss) + 1
                        } else {
                            bits
                        }
                    }
                    _ => return Err(Lj92Error::Corrupt("catégorie de différence")),
                };

                // --- prédiction ---
                let idx = y * row_len + x * comps + c;
                let pred: i32 = if y == 0 && x == 0 {
                    half
                } else if y == 0 {
                    out[idx - comps] as i32
                } else if x == 0 {
                    out[idx - row_len] as i32
                } else {
                    let ra = out[idx - comps] as i32; // gauche
                    let rb = out[idx - row_len] as i32; // dessus
                    let rc = out[idx - row_len - comps] as i32; // dessus à gauche
                    match predictor {
                        1 => ra,
                        2 => rb,
                        3 => rc,
                        4 => ra + rb - rc,
                        5 => ra + ((rb - rc) >> 1),
                        6 => rb + ((ra - rc) >> 1),
                        _ => (ra + rb) >> 1,
                    }
                };
                out[idx] = (pred + diff) as u16;
            }
        }
        if br.overrun() {
            return Err(Lj92Error::Corrupt("données tronquées"));
        }
    }

    Ok(Lj92Image { width, height, components: comps, precision, data: out })
}
