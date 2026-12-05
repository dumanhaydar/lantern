//! Lecture des fichiers MLV (Magic Lantern Video, version 2.0).
//!
//! Un MLV est une suite de blocs : quatre lettres, une taille, puis le contenu,
//! le tout en petit-boutiste. Les blocs utiles ici :
//! - `MLVI` : en-tête du fichier (nombre d'images, cadence, type de vidéo) ;
//! - `RAWI` : géométrie de l'image et niveaux du capteur ;
//! - `WBAL`, `IDNT`, `EXPO`, `LENS`, `RTCI` : métadonnées de la prise ;
//! - `VIDF` : une image, brute ou compressée sans perte.
//!
//! À l'ouverture, le fichier est parcouru une fois pour repérer la position de
//! chaque image. Les images sont ensuite lues à la demande.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::lj92;

#[derive(Debug)]
pub enum MlvError {
    Io(io::Error),
    /// Le fichier ne commence pas par un en-tête MLV.
    NotMlv,
    /// Le fichier est lisible mais son contenu n'est pas pris en charge.
    Unsupported(String),
    /// Structure incohérente.
    Corrupt(String),
    Lj92(lj92::Lj92Error),
}

impl fmt::Display for MlvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MlvError::Io(e) => write!(f, "lecture impossible : {e}"),
            MlvError::NotMlv => write!(f, "ce n'est pas un fichier MLV"),
            MlvError::Unsupported(s) => write!(f, "MLV non pris en charge : {s}"),
            MlvError::Corrupt(s) => write!(f, "MLV corrompu : {s}"),
            MlvError::Lj92(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for MlvError {}

impl From<io::Error> for MlvError {
    fn from(e: io::Error) -> Self {
        MlvError::Io(e)
    }
}

impl From<lj92::Lj92Error> for MlvError {
    fn from(e: lj92::Lj92Error) -> Self {
        MlvError::Lj92(e)
    }
}

/// Bit de `video_class` : images compressées en JPEG sans perte.
const VIDEO_CLASS_LJ92: u16 = 0x20;
/// Bits de `video_class` non pris en charge (LZMA, images différentielles).
const VIDEO_CLASS_LZMA: u16 = 0x10;
const VIDEO_CLASS_DELTA: u16 = 0x40;

/// Géométrie de l'image et niveaux du capteur (bloc `RAWI`).
#[derive(Clone, Debug)]
pub struct RawInfo {
    /// Taille de l'image enregistrée, en photosites.
    pub width: usize,
    pub height: usize,
    pub bits_per_pixel: u32,
    pub black_level: u32,
    pub white_level: u32,
    /// Motif de Bayer, un octet par photosite d'un carré 2 x 2, de haut en bas
    /// et de gauche à droite : 0 = rouge, 1 = vert, 2 = bleu.
    pub cfa: [u8; 4],
    /// Matrice XYZ vers capteur (lumière du jour), 3 x 3.
    pub color_matrix: [f32; 9],
}

/// Balance des blancs réglée sur le boîtier (bloc `WBAL`).
#[derive(Clone, Debug)]
pub struct WhiteBalance {
    pub mode: u32,
    pub kelvin: u32,
    /// Gains à appliquer aux canaux rouge, vert et bleu.
    pub gains: [f32; 3],
}

/// Position d'une image dans le fichier.
#[derive(Clone, Copy, Debug)]
struct FrameRef {
    number: u32,
    /// Position des données de l'image (après l'en-tête du bloc et son espace réservé).
    offset: u64,
    size: usize,
}

/// Un fichier MLV ouvert.
pub struct MlvFile {
    file: File,
    pub raw: RawInfo,
    pub wb: Option<WhiteBalance>,
    /// Images par seconde = `fps_num / fps_den`.
    pub fps_num: u32,
    pub fps_den: u32,
    pub camera: String,
    pub iso: u32,
    pub shutter_us: u64,
    pub lens: String,
    pub compressed: bool,
    frames: Vec<FrameRef>,
    buf: Vec<u8>,
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i32le(b: &[u8], o: usize) -> i32 {
    u32le(b, o) as i32
}
fn u64le(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

/// Texte terminé par un zéro dans un champ de taille fixe.
fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

impl MlvFile {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, MlvError> {
        let mut file = File::open(path)?;
        let file_len = file.metadata()?.len();

        let mut head = [0u8; 16];
        file.read_exact(&mut head).map_err(|_| MlvError::NotMlv)?;
        if &head[0..4] != b"MLVI" {
            return Err(MlvError::NotMlv);
        }

        let mut raw: Option<RawInfo> = None;
        let mut wb: Option<WhiteBalance> = None;
        let mut fps = (0u32, 0u32);
        let mut video_class = 0u16;
        let mut camera = String::new();
        let mut lens = String::new();
        let mut iso = 0u32;
        let mut shutter_us = 0u64;
        let mut frames: Vec<FrameRef> = Vec::new();

        let mut off = 0u64;
        let mut hdr = [0u8; 8];
        while off + 8 <= file_len {
            file.seek(SeekFrom::Start(off))?;
            file.read_exact(&mut hdr)?;
            let kind = [hdr[0], hdr[1], hdr[2], hdr[3]];
            let size = u32le(&hdr, 4) as u64;
            if size < 8 || off + size > file_len {
                // fin de fichier tronquée (prise interrompue) : on garde ce qui précède
                break;
            }

            match &kind {
                b"VIDF" => {
                    // en-tête de 32 octets, dont le numéro de l'image et l'espace réservé avant les données
                    let mut b = [0u8; 24];
                    file.read_exact(&mut b)?;
                    let number = u32le(&b, 8);
                    let space = u32le(&b, 20) as u64;
                    if 32 + space <= size {
                        frames.push(FrameRef {
                            number,
                            offset: off + 32 + space,
                            size: (size - 32 - space) as usize,
                        });
                    }
                }
                b"MLVI" | b"RAWI" | b"WBAL" | b"IDNT" | b"EXPO" | b"LENS" => {
                    let mut b = vec![0u8; size as usize];
                    file.seek(SeekFrom::Start(off))?;
                    file.read_exact(&mut b)?;
                    match &kind {
                        b"MLVI" if b.len() >= 52 => {
                            video_class = u16le(&b, 32);
                            fps = (u32le(&b, 44), u32le(&b, 48));
                        }
                        b"RAWI" if b.len() >= 180 => {
                            let ri = &b[20..];
                            let cfa = u32le(ri, 76);
                            let mut cm = [0f32; 9];
                            for (k, v) in cm.iter_mut().enumerate() {
                                let num = i32le(ri, 84 + 8 * k) as f32;
                                let den = i32le(ri, 88 + 8 * k) as f32;
                                *v = if den != 0.0 { num / den } else { 0.0 };
                            }
                            raw = Some(RawInfo {
                                width: u16le(&b, 16) as usize,
                                height: u16le(&b, 18) as usize,
                                bits_per_pixel: u32le(ri, 24),
                                black_level: u32le(ri, 28),
                                white_level: u32le(ri, 32),
                                cfa: [cfa as u8, (cfa >> 8) as u8, (cfa >> 16) as u8, (cfa >> 24) as u8],
                                color_matrix: cm,
                            });
                        }
                        b"WBAL" if b.len() >= 36 => {
                            // les trois valeurs sont des diviseurs sur une base de 1024
                            let d = [u32le(&b, 24), u32le(&b, 28), u32le(&b, 32)];
                            if d.iter().all(|&v| v > 0) {
                                wb = Some(WhiteBalance {
                                    mode: u32le(&b, 16),
                                    kelvin: u32le(&b, 20),
                                    gains: [1024.0 / d[0] as f32, 1024.0 / d[1] as f32, 1024.0 / d[2] as f32],
                                });
                            }
                        }
                        b"IDNT" if b.len() >= 48 => camera = cstr(&b[16..48]),
                        b"EXPO" if b.len() >= 40 => {
                            iso = u32le(&b, 20);
                            shutter_us = u64le(&b, 32);
                        }
                        b"LENS" if b.len() >= 64 => lens = cstr(&b[32..64]),
                        _ => {}
                    }
                }
                _ => {}
            }
            off += size;
        }

        let raw = raw.ok_or_else(|| MlvError::Corrupt("bloc RAWI absent".into()))?;
        if raw.width == 0 || raw.height == 0 || raw.white_level <= raw.black_level {
            return Err(MlvError::Corrupt("géométrie ou niveaux du capteur".into()));
        }
        if video_class & (VIDEO_CLASS_LZMA | VIDEO_CLASS_DELTA) != 0 {
            return Err(MlvError::Unsupported("compression LZMA ou images différentielles".into()));
        }
        if fps.0 == 0 || fps.1 == 0 {
            fps = (24000, 1001);
        }
        frames.sort_by_key(|f| f.number);
        frames.dedup_by_key(|f| f.number);

        Ok(MlvFile {
            file,
            raw,
            wb,
            fps_num: fps.0,
            fps_den: fps.1,
            camera,
            iso,
            shutter_us,
            lens,
            compressed: video_class & VIDEO_CLASS_LJ92 != 0,
            frames,
            buf: Vec::new(),
        })
    }

    /// Nombre d'images lisibles.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Lit les octets de l'image `index` tels qu'ils sont dans le fichier
    /// (compressés ou non). Le décodage se fait ensuite avec [`decode_packed`],
    /// sans toucher au fichier : plusieurs images peuvent être décodées en parallèle.
    pub fn read_packed(&mut self, index: usize, buf: &mut Vec<u8>) -> Result<(), MlvError> {
        let fr = *self
            .frames
            .get(index)
            .ok_or_else(|| MlvError::Corrupt(format!("image {index} absente")))?;
        buf.resize(fr.size, 0);
        self.file.seek(SeekFrom::Start(fr.offset))?;
        self.file.read_exact(buf)?;
        Ok(())
    }

    /// Lit l'image `index` (0 = première) et rend la mosaïque de Bayer,
    /// `width * height` valeurs, ligne par ligne.
    pub fn read_frame(&mut self, index: usize, out: &mut Vec<u16>) -> Result<(), MlvError> {
        let mut buf = std::mem::take(&mut self.buf);
        let r = self.read_packed(index, &mut buf).and_then(|_| decode_packed(&self.raw, self.compressed, &buf, out));
        self.buf = buf;
        r
    }
}

/// Décode les octets d'une image en mosaïque de Bayer, `width * height` valeurs.
pub fn decode_packed(raw: &RawInfo, compressed: bool, buf: &[u8], out: &mut Vec<u16>) -> Result<(), MlvError> {
    let n = raw.width * raw.height;
    if compressed {
        let img = lj92::decode(buf)?;
        if img.data.len() != n {
            return Err(MlvError::Corrupt(format!(
                "image compressée de {} x {} x {}, attendu {} x {}",
                img.width, img.height, img.components, raw.width, raw.height
            )));
        }
        *out = img.data;
    } else {
        // image brute : valeurs de `bits_per_pixel` bits, rangées à la suite,
        // poids fort en premier dans des mots de 16 bits petit-boutistes
        let bpp = raw.bits_per_pixel as usize;
        if !(8..=16).contains(&bpp) || buf.len() * 8 < n * bpp {
            return Err(MlvError::Corrupt("taille de l'image brute".into()));
        }
        out.clear();
        out.reserve(n);
        let mask = (1u32 << bpp) - 1;
        let mut acc = 0u32;
        let mut nbits = 0usize;
        let mut p = 0usize;
        while out.len() < n {
            while nbits < bpp {
                let w = if p + 1 < buf.len() { u16::from_le_bytes([buf[p], buf[p + 1]]) } else { 0 };
                p += 2;
                acc = (acc << 16) | w as u32;
                nbits += 16;
            }
            nbits -= bpp;
            out.push(((acc >> nbits) & mask) as u16);
        }
    }
    Ok(())
}
