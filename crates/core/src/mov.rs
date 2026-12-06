//! Écriture d'un fichier QuickTime (.mov) : une piste vidéo, et une piste de
//! son PCM 16 bits si la prise en a.
//!
//! Disposition : `ftyp`, puis `mdat` avec les images à la suite, puis `moov`
//! avec la table des images, écrit à la fermeture. Les images sont écrites au
//! fil de l'eau, rien n'est gardé en mémoire à part leurs tailles.

use std::io::{self, Seek, SeekFrom, Write};

use crate::prores::ColorTags;

/// Atome en cours de construction, en mémoire.
struct Atom {
    buf: Vec<u8>,
}

impl Atom {
    fn new(kind: &[u8; 4]) -> Self {
        let mut buf = Vec::with_capacity(64);
        buf.extend_from_slice(&[0, 0, 0, 0]);
        buf.extend_from_slice(kind);
        Atom { buf }
    }
    fn u8(&mut self, v: u8) -> &mut Self {
        self.buf.push(v);
        self
    }
    fn u16(&mut self, v: u16) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn u64(&mut self, v: u64) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(v);
        self
    }
    fn zeros(&mut self, n: usize) -> &mut Self {
        self.buf.resize(self.buf.len() + n, 0);
        self
    }
    fn child(&mut self, a: Atom) -> &mut Self {
        self.buf.extend_from_slice(&a.finish());
        self
    }
    /// Matrice de transformation identité.
    fn identity_matrix(&mut self) -> &mut Self {
        for v in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
            self.u32(v);
        }
        self
    }
    fn finish(mut self) -> Vec<u8> {
        let n = self.buf.len() as u32;
        self.buf[0..4].copy_from_slice(&n.to_be_bytes());
        self.buf
    }
}

/// Paramètres de la piste vidéo.
pub struct MovParams {
    pub width: u32,
    pub height: u32,
    /// Images par seconde = `fps_num / fps_den` (par exemple 24000 / 1001).
    pub fps_num: u32,
    pub fps_den: u32,
    pub color: ColorTags,
}

/// Son à joindre : PCM 16 bits petit-boutiste, voies entrelacées.
pub struct MovAudio {
    pub channels: u16,
    pub sample_rate: u32,
}

/// Écrit un fichier .mov ProRes 4444, image par image.
pub struct MovWriter<W: Write + Seek> {
    w: W,
    p: MovParams,
    mdat_pos: u64,
    pos: u64,
    sizes: Vec<u32>,
    offsets: Vec<u64>,
    /// Son déjà écrit : format, position dans le fichier, nombre d'échantillons.
    audio: Option<(MovAudio, u64, u32)>,
}

impl<W: Write + Seek> MovWriter<W> {
    pub fn new(mut w: W, p: MovParams) -> io::Result<Self> {
        assert!(p.fps_num > 0 && p.fps_den > 0);
        let mut ftyp = Atom::new(b"ftyp");
        ftyp.bytes(b"qt  ").u32(0x0000_0200).bytes(b"qt  ");
        let ftyp = ftyp.finish();
        w.write_all(&ftyp)?;

        // mdat avec taille sur 64 bits, complétée à la fermeture
        let mdat_pos = ftyp.len() as u64;
        w.write_all(&1u32.to_be_bytes())?;
        w.write_all(b"mdat")?;
        w.write_all(&0u64.to_be_bytes())?;

        Ok(MovWriter { w, p, mdat_pos, pos: mdat_pos + 16, sizes: Vec::new(), offsets: Vec::new(), audio: None })
    }

    /// Ajoute une image déjà encodée.
    pub fn write_frame(&mut self, data: &[u8]) -> io::Result<()> {
        self.w.write_all(data)?;
        self.offsets.push(self.pos);
        self.sizes.push(data.len() as u32);
        self.pos += data.len() as u64;
        Ok(())
    }

    /// Ajoute tout le son d'un bloc, après les images. Une seule fois.
    pub fn write_audio(&mut self, a: MovAudio, pcm: &[u8]) -> io::Result<()> {
        assert!(self.audio.is_none() && a.channels > 0 && a.sample_rate > 0);
        let align = 2 * a.channels as usize;
        let pcm = &pcm[..pcm.len() - pcm.len() % align];
        if pcm.is_empty() {
            return Ok(());
        }
        self.w.write_all(pcm)?;
        self.audio = Some((a, self.pos, (pcm.len() / align) as u32));
        self.pos += pcm.len() as u64;
        Ok(())
    }

    pub fn frame_count(&self) -> usize {
        self.sizes.len()
    }

    /// Écrit la table des images et termine le fichier.
    pub fn finish(mut self) -> io::Result<W> {
        let n = self.sizes.len() as u32;
        let timescale = self.p.fps_num;
        let duration = (n as u64 * self.p.fps_den as u64).min(u32::MAX as u64) as u32;

        // --- description de l'image ---
        let mut entry = Atom::new(b"ap4h"); // ProRes 4444
        entry.zeros(6).u16(1); // réservé, index de référence de données
        entry.u16(0).u16(0).bytes(b"appl"); // version, révision, fabricant
        entry.u32(0).u32(0x3FF); // qualité temporelle, qualité spatiale
        entry.u16(self.p.width as u16).u16(self.p.height as u16);
        entry.u32(0x0048_0000).u32(0x0048_0000); // 72 points par pouce
        entry.u32(0).u16(1); // taille des données, images par échantillon
        let name = b"Apple ProRes 4444";
        entry.u8(name.len() as u8).bytes(name).zeros(31 - name.len());
        entry.u16(24).u16(0xFFFF); // profondeur, pas de table de couleurs

        let mut fiel = Atom::new(b"fiel");
        fiel.u8(1).u8(0); // image progressive
        entry.child(fiel);

        let mut colr = Atom::new(b"colr");
        colr.bytes(b"nclc")
            .u16(self.p.color.primaries as u16)
            .u16(self.p.color.transfer as u16)
            .u16(self.p.color.matrix as u16);
        entry.child(colr);

        let mut pasp = Atom::new(b"pasp");
        pasp.u32(1).u32(1); // pixels carrés
        entry.child(pasp);

        let mut stsd = Atom::new(b"stsd");
        stsd.u32(0).u32(1).child(entry);

        let mut stts = Atom::new(b"stts");
        stts.u32(0).u32(1).u32(n).u32(self.p.fps_den);

        let mut stsc = Atom::new(b"stsc");
        stsc.u32(0).u32(1).u32(1).u32(1).u32(1);

        let mut stsz = Atom::new(b"stsz");
        stsz.u32(0).u32(0).u32(n);
        for &s in &self.sizes {
            stsz.u32(s);
        }

        let mut co64 = Atom::new(b"co64");
        co64.u32(0).u32(n);
        for &o in &self.offsets {
            co64.u64(o);
        }

        let mut stbl = Atom::new(b"stbl");
        stbl.child(stsd).child(stts).child(stsc).child(stsz).child(co64);

        // --- informations média ---
        let mut vmhd = Atom::new(b"vmhd");
        vmhd.u32(1).u16(0).u16(0).u16(0).u16(0);

        let mut minf = Atom::new(b"minf");
        minf.child(vmhd).child(data_handler()).child(data_info()).child(stbl);

        let mut mdhd = Atom::new(b"mdhd");
        mdhd.u32(0).u32(0).u32(0).u32(timescale).u32(duration).u16(0).u16(0);

        let mut mhlr = Atom::new(b"hdlr");
        mhlr.u32(0).bytes(b"mhlr").bytes(b"vide").zeros(12);
        let vname = b"VideoHandler";
        mhlr.u8(vname.len() as u8).bytes(vname);

        let mut mdia = Atom::new(b"mdia");
        mdia.child(mdhd).child(mhlr).child(minf);

        // --- piste ---
        let mut tkhd = Atom::new(b"tkhd");
        tkhd.u32(0x0000_000F); // piste active, dans le film, à l'aperçu, dans l'affiche
        tkhd.u32(0).u32(0).u32(1).u32(0).u32(duration);
        tkhd.zeros(8).u16(0).u16(0).u16(0).u16(0);
        tkhd.identity_matrix();
        tkhd.u32(self.p.width << 16).u32(self.p.height << 16);

        let mut trak = Atom::new(b"trak");
        trak.child(tkhd).child(mdia);

        // --- film ---
        let mut mvhd = Atom::new(b"mvhd");
        mvhd.u32(0).u32(0).u32(0).u32(timescale).u32(duration);
        mvhd.u32(0x0001_0000).u16(0x0100).zeros(10);
        mvhd.identity_matrix();
        mvhd.zeros(24).u32(3); // prochain numéro de piste

        let mut moov = Atom::new(b"moov");
        moov.child(mvhd).child(trak);
        if let Some((a, offset, samples)) = &self.audio {
            moov.child(audio_track(a, *offset, *samples, timescale));
        }

        self.w.write_all(&moov.finish())?;

        // taille réelle de mdat
        let mdat_size = self.pos - self.mdat_pos;
        self.w.seek(SeekFrom::Start(self.mdat_pos + 8))?;
        self.w.write_all(&mdat_size.to_be_bytes())?;
        self.w.seek(SeekFrom::End(0))?;
        self.w.flush()?;
        Ok(self.w)
    }
}

fn data_handler() -> Atom {
    let mut dhlr = Atom::new(b"hdlr");
    dhlr.u32(0).bytes(b"dhlr").bytes(b"alis").zeros(12);
    let dname = b"DataHandler";
    dhlr.u8(dname.len() as u8).bytes(dname);
    dhlr
}

fn data_info() -> Atom {
    let mut alis = Atom::new(b"alis");
    alis.u32(1); // les données sont dans ce fichier
    let mut dref = Atom::new(b"dref");
    dref.u32(0).u32(1).child(alis);
    let mut dinf = Atom::new(b"dinf");
    dinf.child(dref);
    dinf
}

/// Piste de son : tous les échantillons en un seul bloc de données.
/// `movie_timescale` : unité de temps du film, pour la durée de la piste.
fn audio_track(a: &MovAudio, offset: u64, samples: u32, movie_timescale: u32) -> Atom {
    let align = 2 * a.channels as u32;

    let mut entry = Atom::new(b"sowt"); // PCM 16 bits petit-boutiste
    entry.zeros(6).u16(1); // réservé, index de référence de données
    entry.u16(0).u16(0).u32(0); // version 0, révision, fabricant
    entry.u16(a.channels).u16(16);
    entry.u16(0).u16(0); // compression, taille de paquet
    entry.u32(a.sample_rate.min(0xFFFF) << 16); // cadence en virgule fixe 16.16

    let mut stsd = Atom::new(b"stsd");
    stsd.u32(0).u32(1).child(entry);
    let mut stts = Atom::new(b"stts");
    stts.u32(0).u32(1).u32(samples).u32(1);
    let mut stsc = Atom::new(b"stsc");
    stsc.u32(0).u32(1).u32(1).u32(samples).u32(1);
    let mut stsz = Atom::new(b"stsz");
    stsz.u32(0).u32(align).u32(samples);
    let mut co64 = Atom::new(b"co64");
    co64.u32(0).u32(1).u64(offset);
    let mut stbl = Atom::new(b"stbl");
    stbl.child(stsd).child(stts).child(stsc).child(stsz).child(co64);

    let mut smhd = Atom::new(b"smhd");
    smhd.u32(0).u16(0).u16(0); // balance centrée
    let mut minf = Atom::new(b"minf");
    minf.child(smhd).child(data_handler()).child(data_info()).child(stbl);

    let mut mdhd = Atom::new(b"mdhd");
    mdhd.u32(0).u32(0).u32(0).u32(a.sample_rate).u32(samples).u16(0x7FFF).u16(0);
    let mut mhlr = Atom::new(b"hdlr");
    mhlr.u32(0).bytes(b"mhlr").bytes(b"soun").zeros(12);
    let sname = b"SoundHandler";
    mhlr.u8(sname.len() as u8).bytes(sname);
    let mut mdia = Atom::new(b"mdia");
    mdia.child(mdhd).child(mhlr).child(minf);

    let duration = (samples as u64 * movie_timescale as u64 / a.sample_rate as u64).min(u32::MAX as u64) as u32;
    let mut tkhd = Atom::new(b"tkhd");
    tkhd.u32(0x0000_000F);
    tkhd.u32(0).u32(0).u32(2).u32(0).u32(duration);
    tkhd.zeros(8).u16(0).u16(1); // couche, groupe de pistes de son
    tkhd.u16(0x0100).u16(0); // volume plein
    tkhd.identity_matrix();
    tkhd.u32(0).u32(0);

    let mut trak = Atom::new(b"trak");
    trak.child(tkhd).child(mdia);
    trak
}
