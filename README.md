# cinem-mlv

Tools for the MLV raw video files recorded by [cinem](https://github.com/dumanhaydar/cinem) (and Magic Lantern): **Lantern**, a lightweight macOS player that also exports to Apple ProRes, and a command-line exporter, built on one Rust engine with no external dependency.

**Download Lantern** for Mac (Apple Silicon, macOS 12 or later) from the [releases page](https://github.com/dumanhaydar/cinem-mlv/releases). It is signed and notarized by Apple: open the disk image and drag Lantern to Applications.

**Status: work in progress.**

| Part | State |
|---|---|
| ProRes 4444 encoder, written from the public bitstream description | done, checked by decoding its output with FFmpeg |
| QuickTime (.mov) writer | done |
| MLV reader and lossless (LJ92) decompression | done, checked on files from the camera |
| Debayer and colour: Log by default, Rec.709 as an option | done |
| Removal of the sensor's focus pixels (EOS M) | done |
| `cinem-mlv` command-line exporter | works on Linux; macOS and Windows builds not tested yet |
| C interface of the engine (`include/cinem_mlv.h`) | done, checked from a C program |
| Lantern, the macOS player (Swift) on the Rust engine | done, checked on files from the camera: real-time playback at 23.976 fps in 2520 x 1080 |

## Export

```
cinem-mlv export clip.MLV                    # clip.mov next to it, Log, ProRes 4444
cinem-mlv export clip.MLV --look rec709      # ready-to-watch image
cinem-mlv export *.MLV -o exports/           # several files into a folder
cinem-mlv info clip.MLV
cinem-mlv --help
```

The default image is flat, for grading: **ARRI LogC3 curve (EI 800), ARRI Wide Gamut 3 primaries**. Tell your grading software to interpret the clips that way (in DaVinci Resolve: input colour space "ARRI LogC3"). The QuickTime format cannot name these, so the files are tagged Rec.709, as most cameras do for log footage.

`--look rec709` gives a contrasted Rec.709 image, gamma 2.4, with a soft highlight roll-off.

Other options: `--exposure` (stops), `--wb r,g,b`, `--quality` (1 = heaviest and most faithful, 2 = default, 4 = lighter), `--from` / `--to`, `--threads`.

## Build

Needs a Rust toolchain ([rustup.rs](https://rustup.rs)). No other dependency.

```
cargo build --release
./target/release/cinem-mlv --help
```

## Lantern, the macOS player

A small viewer in the spirit of QuickTime Player: double-click an MLV, press space. The image fills the window and the controls float over it, fading out while playing. File > Export to ProRes 4444 (cmd-E) writes a .mov in Log or Rec.709, with a progress sheet that can be cancelled. Lantern registers itself for .mlv files.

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
- `crates/cli`: the `cinem-mlv` command-line tool.
- `include/cinem_mlv.h`: the C interface of the engine.
- `player`: Lantern, the macOS player (Swift, AppKit), its icon, and its build and release scripts.

`player/release.sh` builds the public version: Apple Silicon only, signed with a Developer ID certificate, in a disk image notarized by Apple.

## Checking the encoder

```
cargo run --release -p cinem-mlv-core --example synth -- test.mov source.yuv 2520 1080 4 2
ffmpeg -i test.mov -f rawvideo -pix_fmt yuv444p12le decoded.yuv
```

Comparing `source.yuv` and `decoded.yuv` gives about 65 dB PSNR at quantiser 2 on a 12-bit scale.

The encoder has been checked against FFmpeg's decoder only. Whether Apple's own decoders (QuickTime Player, Final Cut) accept the files is still being verified.

## Licence

GPL v2 or later, like [cinem](https://github.com/dumanhaydar/cinem). See [LICENSE](LICENSE). "ProRes" is a trademark of Apple Inc.; this project is not affiliated with or endorsed by Apple.
