//! Lecture des fichiers MLV (Magic Lantern Video, version 2.0).
//!
//! Un MLV est une suite de blocs : quatre lettres, une taille, puis le contenu,
//! le tout en petit-boutiste. Les blocs utiles ici :
//! - `MLVI` : en-tête du fichier (nombre d'images, cadence, type de vidéo) ;
//! - `RAWI` : géométrie de l'image et niveaux du capteur ;
//! - `WBAL`, `IDNT`, `EXPO`, `LENS`, `RTCI` : métadonnées de la prise ;
//! - `VIDF` : une image, brute ou compressée sans perte ;
//! - `WAVI` et `AUDF` : format du son, puis le son en morceaux (PCM).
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

/// Format du son (bloc `WAVI`) : PCM entier, petit-boutiste, voies entrelacées.
#[derive(Clone, Debug)]
pub struct AudioInfo {
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    /// Octets par échantillon, toutes voies comprises.
    pub block_align: u16,
}

/// Morceau de son : son numéro d'ordre et sa place dans un fichier.
#[derive(Clone, Copy, Debug)]
struct AudioRef {
    number: u32,
    file: usize,
    offset: u64,
    size: usize,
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
    /// Morceau qui contient l'image : 0 pour le `.MLV`, 1 pour le `.M00`…
    file: usize,
    /// Position des données de l'image (après l'en-tête du bloc et son espace réservé).
    offset: u64,
    size: usize,
}

/// Un fichier MLV ouvert.
pub struct MlvFile {
    /// Le `.MLV` puis ses suites `.M00`, `.M01`… d'une même prise.
    files: Vec<File>,
    /// Nombre de morceaux lus (1 si la prise tient dans un seul fichier).
    pub chunks: usize,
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
    /// Son de la prise, s'il y en a.
    pub audio: Option<AudioInfo>,
    audio_chunks: Vec<AudioRef>,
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

/// Suites d'une prise trop longue pour un seul fichier (cartes en FAT32) :
/// `A.MLV` continue dans `A.M00`, `A.M01`… On s'arrête au premier absent, et
/// on écarte un fichier qui n'appartient pas à la même prise (autre `fileGuid`).
fn chunk_files(path: &Path, guid: u64) -> Vec<File> {
    let lower = path
        .extension()
        .and_then(|e| e.to_str())
        .map_or(false, |e| !e.chars().any(|c| c.is_ascii_uppercase()));
    let mut out = Vec::new();
    for n in 0..100 {
        let ext = if lower { format!("m{n:02}") } else { format!("M{n:02}") };
        let Ok(mut f) = File::open(path.with_extension(ext)) else { break };
        let mut head = [0u8; 24];
        if f.read_exact(&mut head).is_err() || &head[0..4] != b"MLVI" || u64le(&head, 16) != guid {
            break;
        }
        out.push(f);
    }
    out
}

/// Texte terminé par un zéro dans un champ de taille fixe.
fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

impl MlvFile {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, MlvError> {
        let path = path.as_ref();
        let mut first = File::open(path)?;
        let mut head = [0u8; 24];
        first.read_exact(&mut head).map_err(|_| MlvError::NotMlv)?;
        if &head[0..4] != b"MLVI" {
            return Err(MlvError::NotMlv);
        }
        let guid = u64le(&head, 16);
        let mut files = vec![first];
        files.extend(chunk_files(path, guid));

        let mut raw: Option<RawInfo> = None;
        let mut wb: Option<WhiteBalance> = None;
        let mut fps = (0u32, 0u32);
        let mut video_class = 0u16;
        let mut camera = String::new();
        let mut lens = String::new();
        let mut iso = 0u32;
        let mut shutter_us = 0u64;
        let mut frames: Vec<FrameRef> = Vec::new();
        let mut audio: Option<AudioInfo> = None;
        let mut audio_chunks: Vec<AudioRef> = Vec::new();

        for (index, file) in files.iter_mut().enumerate() {
            let file_len = file.metadata()?.len();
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
                                file: index,
                                offset: off + 32 + space,
                                size: (size - 32 - space) as usize,
                            });
                        }
                    }
                    b"AUDF" => {
                        // en-tête de 24 octets : numéro du morceau, espace réservé avant les données
                        let mut b = [0u8; 16];
                        file.read_exact(&mut b)?;
                        let number = u32le(&b, 8);
                        let space = u32le(&b, 12) as u64;
                        if 24 + space <= size {
                            audio_chunks.push(AudioRef {
                                number,
                                file: index,
                                offset: off + 24 + space,
                                size: (size - 24 - space) as usize,
                            });
                        }
                    }
                    b"MLVI" | b"RAWI" | b"WBAL" | b"IDNT" | b"EXPO" | b"LENS" | b"WAVI" => {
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
                            b"WAVI" if b.len() >= 32 => {
                                // seul le PCM entier (format 1) est connu
                                let (format, channels, bits) = (u16le(&b, 16), u16le(&b, 18), u16le(&b, 30));
                                if format == 1 && channels > 0 && bits > 0 && bits % 8 == 0 {
                                    audio = Some(AudioInfo {
                                        channels,
                                        sample_rate: u32le(&b, 20),
                                        bits_per_sample: bits,
                                        block_align: channels * bits / 8,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                off += size;
            }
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
        audio_chunks.sort_by_key(|a| a.number);
        audio_chunks.dedup_by_key(|a| a.number);
        if audio.as_ref().map_or(true, |a| a.sample_rate == 0) {
            audio = None;
        }
        if audio.is_none() {
            audio_chunks.clear();
        }

        Ok(MlvFile {
            chunks: files.len(),
            files,
            raw,
            wb,
            fps_num: fps.0,
            fps_den: fps.1,
            camera,
            iso,
            shutter_us,
            lens,
            compressed: video_class & VIDEO_CLASS_LJ92 != 0,
            audio,
            audio_chunks,
            frames,
            buf: Vec::new(),
        })
    }

    /// Taille du son en octets, coupée à un échantillon entier.
    pub fn audio_len(&self) -> usize {
        let total: usize = self.audio_chunks.iter().map(|a| a.size).sum();
        let align = self.audio.as_ref().map_or(1, |a| a.block_align.max(1) as usize);
        total - total % align
    }

    /// Lit tout le son de la prise, morceaux mis bout à bout dans l'ordre :
    /// PCM entrelacé, petit-boutiste, au format de [`AudioInfo`]. Vide sans son.
    pub fn read_audio(&mut self) -> Result<Vec<u8>, MlvError> {
        let mut out = Vec::with_capacity(self.audio_len());
        for a in &self.audio_chunks {
            let file = &mut self.files[a.file];
            file.seek(SeekFrom::Start(a.offset))?;
            let start = out.len();
            out.resize(start + a.size, 0);
            file.read_exact(&mut out[start..])?;
        }
        out.truncate(self.audio_len());
        Ok(out)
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
        let file = &mut self.files[fr.file];
        file.seek(SeekFrom::Start(fr.offset))?;
        file.read_exact(buf)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Bloc MLV : type, taille totale, horodatage, puis le contenu.
    fn block(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(kind);
        b.extend_from_slice(&((16 + body.len()) as u32).to_le_bytes());
        b.extend_from_slice(&0u64.to_le_bytes());
        b.extend_from_slice(body);
        b
    }

    /// En-tête `MLVI` d'un morceau de fichier.
    fn mlvi(guid: u64, file_num: u16) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"MLVI");
        b.extend_from_slice(&52u32.to_le_bytes());
        b.extend_from_slice(b"v2.0\0\0\0\0");
        b.extend_from_slice(&guid.to_le_bytes());
        b.extend_from_slice(&file_num.to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes()); // nombre de morceaux, souvent 0
        b.extend_from_slice(&0u32.to_le_bytes()); // drapeaux
        b.extend_from_slice(&1u16.to_le_bytes()); // vidéo brute
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&24000u32.to_le_bytes());
        b.extend_from_slice(&1001u32.to_le_bytes());
        b
    }

    fn rawi() -> Vec<u8> {
        let mut body = vec![0u8; 164];
        body[0..2].copy_from_slice(&4u16.to_le_bytes()); // largeur
        body[2..4].copy_from_slice(&2u16.to_le_bytes()); // hauteur
        let ri = &mut body[4..];
        ri[24..28].copy_from_slice(&14u32.to_le_bytes());
        ri[28..32].copy_from_slice(&2048u32.to_le_bytes());
        ri[32..36].copy_from_slice(&15000u32.to_le_bytes());
        block(b"RAWI", &body)
    }

    /// Image `number` dont les données sont `n` octets valant `number`.
    fn vidf(number: u32, n: usize) -> Vec<u8> {
        let mut body = vec![0u8; 16];
        body[0..4].copy_from_slice(&number.to_le_bytes());
        body.extend(std::iter::repeat(number as u8).take(n));
        block(b"VIDF", &body)
    }

    fn write(path: &Path, parts: &[Vec<u8>]) {
        let mut f = File::create(path).unwrap();
        for p in parts {
            f.write_all(p).unwrap();
        }
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("cinem-mlv-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lit_les_morceaux_m00_m01_dans_l_ordre_des_images() {
        let d = scratch("morceaux");
        let guid = 0x1234_5678_9abc_def0;
        write(
            &d.join("A.MLV"),
            &[mlvi(guid, 0), rawi(), vidf(0, 12), vidf(2, 12)],
        );
        write(&d.join("A.M00"), &[mlvi(guid, 1), vidf(1, 12), vidf(3, 12)]);
        write(&d.join("A.M01"), &[mlvi(guid, 2), vidf(4, 12)]);
        // morceau d'une autre prise, au même nom : ignoré
        write(&d.join("A.M02"), &[mlvi(guid + 1, 3), vidf(5, 12)]);

        let mut m = MlvFile::open(d.join("A.MLV")).unwrap();
        assert_eq!(m.frame_count(), 5);
        assert_eq!(m.chunks, 3);
        let mut buf = Vec::new();
        for i in 0..5 {
            m.read_packed(i, &mut buf).unwrap();
            assert_eq!(buf, vec![i as u8; 12], "image {i}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    fn wavi() -> Vec<u8> {
        let mut body = vec![0u8; 16];
        body[0..2].copy_from_slice(&1u16.to_le_bytes());
        body[2..4].copy_from_slice(&2u16.to_le_bytes());
        body[4..8].copy_from_slice(&48000u32.to_le_bytes());
        body[8..12].copy_from_slice(&192000u32.to_le_bytes());
        body[12..14].copy_from_slice(&4u16.to_le_bytes());
        body[14..16].copy_from_slice(&16u16.to_le_bytes());
        block(b"WAVI", &body)
    }

    /// Morceau de son `number` : `n` octets valant `number`, après 4 octets réservés.
    fn audf(number: u32, n: usize) -> Vec<u8> {
        let mut body = vec![0u8; 8];
        body[0..4].copy_from_slice(&number.to_le_bytes());
        body[4..8].copy_from_slice(&4u32.to_le_bytes());
        body.extend([0xEE; 4]);
        body.extend(std::iter::repeat(number as u8 + 1).take(n));
        block(b"AUDF", &body)
    }

    #[test]
    fn son_remis_dans_l_ordre_a_travers_les_morceaux() {
        let d = scratch("son");
        write(&d.join("D.MLV"), &[mlvi(5, 0), rawi(), wavi(), audf(0, 8), vidf(0, 12), audf(2, 8)]);
        write(&d.join("D.M00"), &[mlvi(5, 1), audf(1, 8), vidf(1, 12), audf(3, 6)]);
        let mut m = MlvFile::open(d.join("D.MLV")).unwrap();
        let a = m.audio.clone().unwrap();
        assert_eq!((a.channels, a.sample_rate, a.bits_per_sample, a.block_align), (2, 48000, 16, 4));
        // 8 + 8 + 8 + 6 = 30 octets, coupés à 28 (échantillons de 4 octets)
        assert_eq!(m.audio_len(), 28);
        let mut want = vec![1u8; 8];
        want.extend([2u8; 8]);
        want.extend([3u8; 8]);
        want.extend([4u8; 4]);
        assert_eq!(m.read_audio().unwrap(), want);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn un_fichier_seul_reste_un_seul_morceau() {
        let d = scratch("seul");
        write(
            &d.join("B.mlv"),
            &[mlvi(7, 0), rawi(), vidf(0, 12), vidf(1, 12)],
        );
        let m = MlvFile::open(d.join("B.mlv")).unwrap();
        assert_eq!((m.frame_count(), m.chunks), (2, 1));
        assert!(m.audio.is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn extension_en_minuscules() {
        let d = scratch("minuscules");
        write(&d.join("C.mlv"), &[mlvi(9, 0), rawi(), vidf(0, 12)]);
        write(&d.join("C.m00"), &[mlvi(9, 1), vidf(1, 12)]);
        let m = MlvFile::open(d.join("C.mlv")).unwrap();
        assert_eq!((m.frame_count(), m.chunks), (2, 2));
        let _ = std::fs::remove_dir_all(&d);
    }
}
