//! cinem-mlv : export des fichiers MLV vers Apple ProRes 4444.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use cinem_mlv_core::develop::{DevelopParams, Developed, Developer, Look};
use cinem_mlv_core::focus::FocusMap;
use cinem_mlv_core::mlv::MlvFile;
use cinem_mlv_core::mov::{MovAudio, MovParams, MovWriter};
use cinem_mlv_core::prores::{Frame444, ProresEncoder};

const HELP: &str = "\
cinem-mlv : export des fichiers MLV vers Apple ProRes 4444

Usage :
  cinem-mlv export <fichier.MLV>... [options]
  cinem-mlv info <fichier.MLV>...
  cinem-mlv <fichier.MLV>...            (équivaut à export)

Options de l'export :
  -o, --output <chemin>    fichier .mov de sortie, ou dossier s'il y a plusieurs
                           fichiers. Par défaut : à côté du MLV, même nom.
      --look <log|rec709>  log (défaut) : image plate à étalonner, courbe ARRI
                           LogC3, espace ARRI Wide Gamut 3.
                           rec709 : image prête à voir.
      --exposure <n>       correction d'exposition en diaphragmes (défaut 0)
      --wb <r,g,b>         gains de balance des blancs (défaut : ceux du boîtier)
      --quality <1-16>     pas de quantification : 1 = le plus fidèle et le plus
                           lourd, 2 = défaut, 4 = plus léger
      --from <n>           première image à exporter (défaut 0)
      --to <n>             dernière image à exporter, comprise
      --threads <n>        nombre de fils d'exécution (défaut : tous les cœurs)
      --keep-focus-pixels  ne pas corriger les photosites de mise au point du capteur
  -y, --overwrite          remplacer un fichier de sortie existant
  -q, --quiet              ne rien afficher pendant l'export
  -h, --help               cette aide
";

struct Options {
    inputs: Vec<PathBuf>,
    output: Option<PathBuf>,
    look: Look,
    exposure: f32,
    wb: Option<[f32; 3]>,
    quality: u8,
    from: usize,
    to: Option<usize>,
    threads: Option<usize>,
    overwrite: bool,
    quiet: bool,
    keep_focus_pixels: bool,
}

fn fail<T>(msg: impl AsRef<str>) -> Result<T, String> {
    Err(msg.as_ref().to_string())
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        inputs: Vec::new(),
        output: None,
        look: Look::Log,
        exposure: 0.0,
        wb: None,
        quality: 2,
        from: 0,
        to: None,
        threads: None,
        overwrite: false,
        quiet: false,
        keep_focus_pixels: false,
    };
    let mut i = 0;
    let value = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).cloned().ok_or(format!("il manque une valeur après {name}"))
    };
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "-o" | "--output" => o.output = Some(PathBuf::from(value(&mut i, a)?)),
            "--look" => {
                o.look = match value(&mut i, a)?.as_str() {
                    "log" => Look::Log,
                    "rec709" | "709" => Look::Rec709,
                    v => return fail(format!("rendu inconnu : {v} (log ou rec709)")),
                }
            }
            "--exposure" => {
                o.exposure = value(&mut i, a)?.parse().map_err(|_| "exposition : nombre attendu")?;
            }
            "--wb" => {
                let v = value(&mut i, a)?;
                let p: Vec<f32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if p.len() != 3 || p.iter().any(|&g| g <= 0.0) {
                    return fail("balance des blancs : trois gains positifs attendus, par exemple 2.0,1.0,1.6");
                }
                o.wb = Some([p[0], p[1], p[2]]);
            }
            "--quality" => {
                o.quality = value(&mut i, a)?.parse().map_err(|_| "qualité : entier attendu")?;
                if !(1..=16).contains(&o.quality) {
                    return fail("qualité : de 1 à 16");
                }
            }
            "--from" => o.from = value(&mut i, a)?.parse().map_err(|_| "--from : entier attendu")?,
            "--to" => o.to = Some(value(&mut i, a)?.parse().map_err(|_| "--to : entier attendu")?),
            "--threads" => o.threads = Some(value(&mut i, a)?.parse().map_err(|_| "--threads : entier attendu")?),
            "-y" | "--overwrite" => o.overwrite = true,
            "-q" | "--quiet" => o.quiet = true,
            "--keep-focus-pixels" => o.keep_focus_pixels = true,
            _ if a.starts_with('-') && a.len() > 1 => return fail(format!("option inconnue : {a}")),
            _ => o.inputs.push(PathBuf::from(a)),
        }
        i += 1;
    }
    if o.inputs.is_empty() {
        return fail("aucun fichier MLV indiqué");
    }
    Ok(o)
}

fn info(paths: &[PathBuf]) -> Result<(), String> {
    for p in paths {
        let m = MlvFile::open(p).map_err(|e| format!("{} : {e}", p.display()))?;
        let fps = m.fps_num as f64 / m.fps_den as f64;
        println!("{}", p.display());
        println!("  image        {} x {}", m.raw.width, m.raw.height);
        println!("  images       {} ({:.2} s à {:.3} i/s)", m.frame_count(), m.frame_count() as f64 / fps, fps);
        println!("  données      {}", if m.compressed { "compressées sans perte" } else { "brutes" });
        println!("  niveaux      noir {}, blanc {}", m.raw.black_level, m.raw.white_level);
        if !m.camera.is_empty() {
            println!("  appareil     {}", m.camera);
        }
        if !m.lens.is_empty() {
            println!("  objectif     {}", m.lens);
        }
        if m.iso > 0 {
            println!("  ISO          {}", m.iso);
        }
        if m.shutter_us > 0 {
            println!("  obturation   1/{:.0} s", 1e6 / m.shutter_us as f64);
        }
        if let Some(wb) = &m.wb {
            println!("  balance      {} K (gains {:.2}, {:.2}, {:.2})", wb.kelvin, wb.gains[0], wb.gains[1], wb.gains[2]);
        }
    }
    Ok(())
}

fn output_path(input: &Path, o: &Options) -> PathBuf {
    let name = input.file_stem().map(|s| s.to_os_string()).unwrap_or_default();
    let mut file = PathBuf::from(name);
    file.set_extension("mov");
    match &o.output {
        Some(out) if out.is_dir() || o.inputs.len() > 1 => out.join(file),
        Some(out) => out.clone(),
        None => input.with_file_name(file),
    }
}

fn export_one(input: &Path, o: &Options) -> Result<(), String> {
    let mut mlv = MlvFile::open(input).map_err(|e| format!("{} : {e}", input.display()))?;
    let total = mlv.frame_count();
    if total == 0 {
        return fail(format!("{} : aucune image", input.display()));
    }
    let first = o.from.min(total - 1);
    let last = o.to.unwrap_or(total - 1).min(total - 1);
    if last < first {
        return fail("--to est avant --from");
    }
    let count = last - first + 1;

    let out_path = output_path(input, o);
    if out_path.exists() && !o.overwrite {
        return fail(format!("{} existe déjà (ajouter -y pour le remplacer)", out_path.display()));
    }
    if let Some(dir) = out_path.parent() {
        if !dir.as_os_str().is_empty() && !dir.exists() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
        }
    }

    let (w, h) = (mlv.raw.width, mlv.raw.height);
    // photosites de mise au point du capteur : repérés une fois, corrigés dans chaque image
    let focus = if o.keep_focus_pixels { None } else { FocusMap::detect(&mut mlv).map_err(|e| e.to_string())? };
    let params = DevelopParams { look: o.look, exposure: o.exposure, wb_gains: o.wb };
    let mut dev = Developer::new(&mlv.raw, mlv.wb.as_ref().map(|w| w.gains), &params);
    let mut enc = ProresEncoder::new(w, h, o.quality, o.look.color_tags());
    if let Some(n) = o.threads {
        dev.set_threads(n);
        enc.set_threads(n);
    }

    let file = File::create(&out_path).map_err(|e| format!("{} : {e}", out_path.display()))?;
    let mov_params = MovParams {
        width: w as u32,
        height: h as u32,
        fps_num: mlv.fps_num,
        fps_den: mlv.fps_den,
        color: o.look.color_tags(),
    };
    let mut mov = MovWriter::new(BufWriter::with_capacity(1 << 22, file), mov_params).map_err(|e| e.to_string())?;

    if !o.quiet {
        eprintln!(
            "{} -> {}  ({} x {}, {} images, rendu {})",
            input.display(),
            out_path.display(),
            w,
            h,
            count,
            if o.look == Look::Log { "Log" } else { "Rec.709" }
        );
        match &focus {
            Some(map) => eprintln!("  photosites de mise au point : trouvés (écart moyen {:.1} %), corrigés", map.strength * 100.0),
            None if o.keep_focus_pixels => {}
            None => eprintln!("  photosites de mise au point : motif non trouvé, aucune correction"),
        }
    }

    let start = Instant::now();
    let mut bayer = Vec::new();
    let mut img = Developed::new(w, h);
    let mut bytes = 0u64;
    let mut skipped = 0usize;
    let mut last_good: Option<Vec<u8>> = None;
    for (k, index) in (first..=last).enumerate() {
        let frame = match mlv.read_frame(index, &mut bayer) {
            Ok(()) => {
                if let Some(map) = &focus {
                    map.fix(&mut bayer, w, h);
                }
                dev.develop(&bayer, &mut img);
                enc.encode(&Frame444 { y: &img.y, cb: &img.cb, cr: &img.cr })
            }
            Err(e) => {
                // image illisible : on répète la précédente pour garder la durée
                skipped += 1;
                match &last_good {
                    Some(prev) => prev.clone(),
                    None => return fail(format!("image {index} illisible : {e}")),
                }
            }
        };
        mov.write_frame(&frame).map_err(|e| format!("écriture : {e}"))?;
        bytes += frame.len() as u64;
        last_good = Some(frame);

        if !o.quiet && (k % 4 == 3 || k + 1 == count) {
            let done = k + 1;
            let fps = done as f64 / start.elapsed().as_secs_f64();
            eprint!("\r  {done}/{count} images, {fps:.1} i/s   ");
            let _ = std::io::stderr().flush();
        }
    }
    if let Some(a) = mlv.audio.clone() {
        if a.bits_per_sample == 16 {
            // le son des images exportées seulement, calé sur leur début
            let pcm = mlv.read_audio().map_err(|e| format!("son : {e}"))?;
            let at = |frame: usize| {
                let sample = frame as u64 * mlv.fps_den as u64 * a.sample_rate as u64 / mlv.fps_num as u64;
                ((sample * a.block_align as u64) as usize).min(pcm.len())
            };
            let part = &pcm[at(first)..at(last + 1)];
            mov.write_audio(MovAudio { channels: a.channels, sample_rate: a.sample_rate }, part)
                .map_err(|e| format!("écriture du son : {e}"))?;
            if !o.quiet {
                eprintln!("\n  son : {} voie(s), {} Hz", a.channels, a.sample_rate);
            }
        } else if !o.quiet {
            eprintln!("\n  son en {} bits non pris en charge : export sans son", a.bits_per_sample);
        }
    }
    mov.finish().map_err(|e| format!("écriture : {e}"))?;

    if !o.quiet {
        let secs = start.elapsed().as_secs_f64();
        eprintln!(
            "\r  {count} images en {secs:.1} s ({:.1} i/s), {:.0} Mo{}",
            count as f64 / secs,
            bytes as f64 / 1e6,
            if skipped > 0 { format!(", {skipped} image(s) illisible(s) remplacée(s)") } else { String::new() }
        );
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return Ok(());
    }
    match args[0].as_str() {
        "info" => {
            let o = parse(&args[1..])?;
            info(&o.inputs)
        }
        cmd => {
            let rest = if cmd == "export" { &args[1..] } else { &args[..] };
            let o = parse(rest)?;
            if o.output.is_some() && o.inputs.len() > 1 {
                let out = o.output.as_ref().unwrap();
                if out.exists() && !out.is_dir() {
                    return fail("avec plusieurs fichiers, --output doit être un dossier");
                }
            }
            let mut errors = 0;
            for input in &o.inputs {
                if let Err(e) = export_one(input, &o) {
                    eprintln!("erreur : {e}");
                    errors += 1;
                }
            }
            if errors > 0 {
                fail(format!("{errors} fichier(s) en erreur"))
            } else {
                Ok(())
            }
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erreur : {e}");
            ExitCode::FAILURE
        }
    }
}
