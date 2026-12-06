<p align="center"><img src="player/icon/Lantern-logo.png" width="160" alt="Lantern"></p>

# Lantern


Tools for the MLV raw video files recorded by [cinem](https://github.com/dumanhaydar/cinem) (and Magic Lantern): **Lantern**, a lightweight macOS player that also exports to Apple ProRes, and **`lantern`**, the same exporter on the command line. Both are built on one Rust engine with no external dependency.

![Lantern playing a clip in Rec.709, with the file information shown](docs/lantern-rec709.png)

![The same frame in Log, for grading](docs/lantern-log.png)

<sub>Synthetic test clip.</sub>

## Install

For Mac with Apple Silicon, macOS 12 or later. Everything is signed and notarized by Apple.

- **Disk image**: download `Lantern-<version>.dmg` from the [releases page](https://github.com/dumanhaydar/lantern/releases), open it and drag Lantern to Applications. To also get the command-line tool, choose Lantern > Installer l'outil en ligne de commande (the menus are in French): it links `/usr/local/bin/lantern` to the copy inside the app, so it follows the app's updates.
- **Command-line tool only**: `lantern-cli-<version>-macos-arm64.zip` on the same page holds the `lantern` binary.
- **Homebrew**:

  ```
  brew tap dumanhaydar/lantern https://github.com/dumanhaydar/lantern
  brew install --cask dumanhaydar/lantern/lantern     # the app, and the lantern command
  brew install --cask dumanhaydar/lantern/lantern-cli # the command only
  ```

**Status: work in progress.**

| Part | State |
|---|---|
| ProRes 4444 encoder, written from the public bitstream description | done, checked by decoding its output with FFmpeg |
| QuickTime (.mov) writer | done |
| MLV reader and lossless (LJ92) decompression | done, checked on files from the camera |
| Debayer and colour: Log by default, Rec.709 as an option | done |
| Removal of the sensor's focus pixels (EOS M) | done |
| `lantern` command-line exporter | done on macOS; builds on Linux, Windows not tested yet |
| Spanned files (`.M00`, `.M01`…) | done: read with the `.MLV` they continue |
| Sound (`WAVI`, `AUDF`, 16-bit PCM) | done, checked on a made-up clip only: played in sync, written to the export |
| C interface of the engine (`include/cinem_mlv.h`) | done, checked from a C program |
| Lantern, the macOS player (Swift) on the Rust engine | done, checked on files from the camera: real-time playback at 23.976 fps in 2520 x 1080 |

## Export

```
lantern export clip.MLV                    # clip.mov next to it, Log, ProRes 4444
lantern export clip.MLV --look rec709      # ready-to-watch image
lantern export *.MLV -o exports/           # several files into a folder
lantern info clip.MLV
lantern --help
```

The default image is flat, for grading: **ARRI LogC3 curve (EI 800), ARRI Wide Gamut 3 primaries**. Tell your grading software to interpret the clips that way (in DaVinci Resolve: input colour space "ARRI LogC3"). The QuickTime format cannot name these, so the files are tagged Rec.709, as most cameras do for log footage.

A clip split by the camera into `clip.MLV`, `clip.M00`, `clip.M01`… is read as one: give the `.MLV`. If the clip has sound, the `.mov` gets a PCM sound track, cut to the exported frames.

`--look rec709` gives a contrasted Rec.709 image, gamma 2.4, with a soft highlight roll-off.

Other options: `--exposure` (stops), `--wb r,g,b`, `--quality` (1 = heaviest and most faithful, 2 = default, 4 = lighter), `--from` / `--to`, `--threads`.

## Build

Needs a Rust toolchain ([rustup.rs](https://rustup.rs)). No other dependency.

```
cargo build --release
./target/release/lantern --help
```

## Lantern, the macOS player

A small viewer in the spirit of QuickTime Player: double-click an MLV, press space. The image fills the window and the controls float over it, fading out while playing. File > Export to ProRes 4444 (cmd-E) writes a .mov in Log or Rec.709, with a progress sheet that can be cancelled. Lantern plays the clip's sound in sync and registers itself for .mlv files: they get their own icon, a preview when you press space in the Finder, and a thumbnail.

To build it yourself you need Rust and the Xcode command line tools (`xcode-select --install`), not Xcode itself.

```
./player/build.sh
open player/build/Lantern.app --args /path/to/clip.MLV
cp -R player/build/Lantern.app /Applications/     # then "Open with" works from the Finder
```

| Key | Action |
|---|---|
| space | play / pause |
| left, right | previous / next frame (with shift: 10 frames) |
| L | Rec.709 / Log |
| I | file information |
| F, double-click | full screen |
| cmd-E | export to ProRes 4444 |

While playing, frames are decoded ahead on several threads at half size. When stopped, the frame is redrawn at full size with the complete debayer. Files can also be dropped on the window.

## Layout

- `crates/core`: the engine (`cinem-mlv-core`), a Rust library with a C interface for the player.
- `crates/cli`: the `lantern` command-line tool.
- `include/cinem_mlv.h`: the C interface of the engine.
- `player`: Lantern, the macOS player (Swift, AppKit), its icon, and its build and release scripts.

`player/release.sh` builds the public version: Apple Silicon only, signed with a Developer ID certificate, notarized by Apple: the disk image, the command-line zip, and the Homebrew casks pointing to them (`Casks/` at the root of this repository, which is its own Homebrew tap).

## Checking the encoder

```
cargo run --release -p cinem-mlv-core --example synth -- test.mov source.yuv 2520 1080 4 2
ffmpeg -i test.mov -f rawvideo -pix_fmt yuv444p12le decoded.yuv
```

Comparing `source.yuv` and `decoded.yuv` gives about 65 dB PSNR at quantiser 2 on a 12-bit scale.

The encoder has been checked against FFmpeg's decoder only. Whether Apple's own decoders (QuickTime Player, Final Cut) accept the files is still being verified.

## Licence

GPL v2 or later, like [cinem](https://github.com/dumanhaydar/cinem). See [LICENSE](LICENSE). "ProRes" is a trademark of Apple Inc.; this project is not affiliated with or endorsed by Apple.
