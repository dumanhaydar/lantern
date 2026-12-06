//! Interface C du moteur, pour les applications qui ne sont pas écrites en Rust
//! (le lecteur macOS en Swift). L'en-tête correspondant est `include/cinem_mlv.h`.
//!
//! Un fichier ouvert peut servir depuis plusieurs fils à la fois : la lecture
//! sur disque est protégée par un verrou, le décodage et le rendu se font sans.

use std::ffi::{c_char, c_int, CStr};
use std::sync::{Mutex, RwLock};

use crate::develop::{DevelopParams, Developer, Look};
use crate::focus::FocusMap;
use crate::mlv::{decode_packed, MlvFile, RawInfo, WhiteBalance};

pub struct CinemMlv {
    file: Mutex<MlvFile>,
    raw: RawInfo,
    wb: Option<WhiteBalance>,
    compressed: bool,
    frames: usize,
    focus: Option<FocusMap>,
    developer: RwLock<Developer>,
    info: CinemMlvInfo,
}

/// Renseignements sur le fichier. Les textes sont en UTF-8, terminés par un zéro.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CinemMlvInfo {
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub iso: u32,
    pub shutter_us: u32,
    pub kelvin: u32,
    pub bits_per_pixel: u32,
    pub compressed: u32,
    pub focus_pixels: u32,
    pub camera: [c_char; 64],
    pub lens: [c_char; 64],
}

fn copy_text(dst: &mut [c_char], s: &str) {
    let mut n = s.len().min(dst.len() - 1);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    for (d, b) in dst.iter_mut().zip(s.as_bytes()[..n].iter()) {
        *d = *b as c_char;
    }
    dst[n] = 0;
}

unsafe fn set_err(err: *mut c_char, len: usize, msg: &str) {
    if err.is_null() || len == 0 {
        return;
    }
    let dst = std::slice::from_raw_parts_mut(err, len);
    copy_text(dst, msg);
}

fn make_developer(raw: &RawInfo, wb: &Option<WhiteBalance>, look: c_int, exposure: f32) -> Developer {
    let params = DevelopParams {
        look: if look == 0 { Look::Log } else { Look::Rec709 },
        exposure,
        wb_gains: None,
    };
    let mut dev = Developer::new(raw, wb.as_ref().map(|w| w.gains), &params);
    // le lecteur rend déjà plusieurs images à la fois : peu de fils par image
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    dev.set_threads(cores.min(4));
    dev
}

/// Ouvre un fichier MLV. Rend un pointeur nul en cas d'échec, avec la raison
/// dans `err` (au plus `err_len` octets). `look` : 0 = Log, 1 = Rec.709.
///
/// # Safety
/// `path` doit être une chaîne C valide ; `err` doit pointer sur `err_len` octets, ou être nul.
#[no_mangle]
pub unsafe extern "C" fn cinem_mlv_open(path: *const c_char, look: c_int, err: *mut c_char, err_len: usize) -> *mut CinemMlv {
    if path.is_null() {
        set_err(err, err_len, "chemin absent");
        return std::ptr::null_mut();
    }
    let path = match CStr::from_ptr(path).to_str() {
        Ok(p) => p.to_owned(),
        Err(_) => {
            set_err(err, err_len, "chemin illisible");
            return std::ptr::null_mut();
        }
    };
    let r = std::panic::catch_unwind(|| -> Result<CinemMlv, String> {
        let mut mlv = MlvFile::open(&path).map_err(|e| e.to_string())?;
        // la recherche des photosites de mise au point ne doit pas empêcher la lecture
        let focus = FocusMap::detect(&mut mlv).unwrap_or(None);
        let mut info = CinemMlvInfo {
            width: mlv.raw.width as u32,
            height: mlv.raw.height as u32,
            frames: mlv.frame_count() as u32,
            fps_num: mlv.fps_num,
            fps_den: mlv.fps_den.max(1),
            iso: mlv.iso,
            shutter_us: mlv.shutter_us.min(u32::MAX as u64) as u32,
            kelvin: mlv.wb.as_ref().map(|w| w.kelvin).unwrap_or(0),
            bits_per_pixel: mlv.raw.bits_per_pixel,
            compressed: mlv.compressed as u32,
            focus_pixels: focus.is_some() as u32,
            camera: [0; 64],
            lens: [0; 64],
        };
        copy_text(&mut info.camera, &mlv.camera);
        copy_text(&mut info.lens, &mlv.lens);
        Ok(CinemMlv {
            raw: mlv.raw.clone(),
            wb: mlv.wb.clone(),
            compressed: mlv.compressed,
            frames: mlv.frame_count(),
            developer: RwLock::new(make_developer(&mlv.raw, &mlv.wb, look, 0.0)),
            focus,
            info,
            file: Mutex::new(mlv),
        })
    });
    match r {
        Ok(Ok(h)) => Box::into_raw(Box::new(h)),
        Ok(Err(e)) => {
            set_err(err, err_len, &e);
            std::ptr::null_mut()
        }
        Err(_) => {
            set_err(err, err_len, "erreur interne à l'ouverture");
            std::ptr::null_mut()
        }
    }
}

/// Ferme le fichier. Aucun rendu ne doit être en cours.
///
/// # Safety
/// `h` doit venir de `cinem_mlv_open` et ne plus servir ensuite.
#[no_mangle]
pub unsafe extern "C" fn cinem_mlv_close(h: *mut CinemMlv) {
    if !h.is_null() {
        drop(Box::from_raw(h));
    }
}

/// # Safety
/// `h` et `out` doivent être valides.
#[no_mangle]
pub unsafe extern "C" fn cinem_mlv_info(h: *const CinemMlv, out: *mut CinemMlvInfo) -> c_int {
    if h.is_null() || out.is_null() {
        return -1;
    }
    *out = (*h).info;
    0
}

/// Change le rendu : `look` 0 = Log, 1 = Rec.709 ; `exposure` en diaphragmes.
///
/// # Safety
/// `h` doit être valide.
#[no_mangle]
pub unsafe extern "C" fn cinem_mlv_set_look(h: *mut CinemMlv, look: c_int, exposure: f32) -> c_int {
    if h.is_null() {
        return -1;
    }
    let h = &*h;
    let dev = make_developer(&h.raw, &h.wb, look, exposure);
    match h.developer.write() {
        Ok(mut d) => {
            *d = dev;
            0
        }
        Err(_) => -1,
    }
}

thread_local! {
    static PACKED: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static BAYER: std::cell::RefCell<Vec<u16>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Rend l'image `frame` en BGRA 8 bits (octets B, V, R, A ; A = 255).
/// `half` non nul : demi-taille, rapide, `width/2` x `height/2`. Sinon pleine
/// taille avec dématriçage complet. `out` reçoit des lignes de `stride` octets.
/// Rend 0 si tout va bien, un nombre négatif sinon.
///
/// # Safety
/// `h` doit être valide et `out` pointer sur `len` octets.
#[no_mangle]
pub unsafe extern "C" fn cinem_mlv_render(h: *const CinemMlv, frame: u32, half: c_int, out: *mut u8, stride: usize, len: usize) -> c_int {
    if h.is_null() || out.is_null() {
        return -1;
    }
    let h = &*h;
    let (w, hh) = (h.raw.width, h.raw.height);
    let (ow, oh) = if half != 0 { (w / 2, hh / 2) } else { (w, hh) };
    if (frame as usize) >= h.frames || stride < ow * 4 || len < stride * oh {
        return -2;
    }
    let out = std::slice::from_raw_parts_mut(out, len);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), ()> {
        PACKED.with(|p| {
            BAYER.with(|b| {
                let mut packed = p.borrow_mut();
                let mut bayer = b.borrow_mut();
                {
                    let mut f = h.file.lock().map_err(|_| ())?;
                    f.read_packed(frame as usize, &mut packed).map_err(|_| ())?;
                }
                decode_packed(&h.raw, h.compressed, &packed, &mut bayer).map_err(|_| ())?;
                if let Some(fm) = &h.focus {
                    fm.fix(&mut bayer, w, hh);
                }
                let dev = h.developer.read().map_err(|_| ())?;
                if half != 0 {
                    dev.preview_half_bgra(&bayer, out, stride);
                } else {
                    dev.render_bgra(&bayer, out, stride);
                }
                Ok(())
            })
        })
    }));
    match r {
        Ok(Ok(())) => 0,
        Ok(Err(())) => -3,
        Err(_) => -4,
    }
}

/// Format du son, voir `cinem_mlv_audio_info`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CinemMlvAudio {
    pub channels: u32,
    pub sample_rate: u32,
    pub bits_per_sample: u32,
    pub bytes: u64,
}

/// Rend 0 et remplit `out` si la prise a du son, 1 sinon, un nombre négatif en cas d'erreur.
///
/// # Safety
/// `h` et `out` doivent être valides.
#[no_mangle]
pub unsafe extern "C" fn cinem_mlv_audio_info(h: *const CinemMlv, out: *mut CinemMlvAudio) -> c_int {
    if h.is_null() || out.is_null() {
        return -1;
    }
    let Ok(f) = (*h).file.lock() else { return -1 };
    match &f.audio {
        Some(a) => {
            *out = CinemMlvAudio {
                channels: a.channels as u32,
                sample_rate: a.sample_rate,
                bits_per_sample: a.bits_per_sample as u32,
                bytes: f.audio_len() as u64,
            };
            0
        }
        None => 1,
    }
}

/// Copie tout le son de la prise dans `out`, qui doit pouvoir en contenir
/// `bytes` octets (voir `cinem_mlv_audio_info`). Rend 0 si tout va bien.
///
/// # Safety
/// `h` doit être valide et `out` pointer sur `len` octets.
#[no_mangle]
pub unsafe extern "C" fn cinem_mlv_audio_read(h: *const CinemMlv, out: *mut u8, len: usize) -> c_int {
    if h.is_null() || out.is_null() {
        return -1;
    }
    let Ok(mut f) = (*h).file.lock() else { return -1 };
    match f.read_audio() {
        Ok(pcm) if pcm.len() <= len => {
            std::ptr::copy_nonoverlapping(pcm.as_ptr(), out, pcm.len());
            0
        }
        Ok(_) => -2,
        Err(_) => -3,
    }
}
