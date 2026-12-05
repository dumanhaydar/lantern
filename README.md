# cinem-mlv

Tools for the MLV raw video files recorded by [cinem](https://github.com/dumanhaydar/cinem) (and Magic Lantern): a command-line exporter to Apple ProRes and a lightweight macOS player, built on one Rust engine with no external dependency.

**Status: work in progress.**

| Part | State |
|---|---|
| ProRes 4444 encoder, written from the public bitstream description | done, checked by decoding its output with FFmpeg |
| QuickTime (.mov) writer | done |
| MLV reader and lossless (LJ92) decompression | done, checked on files from the camera |
| Debayer and colour: Log by default, Rec.709 as an option | done |
| Removal of the sensor's focus pixels (EOS M) | done |
| `cinem-mlv` command-line exporter | works on Linux; macOS and Windows builds not tested yet |
| macOS player (Swift) on the Rust engine | to do |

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

## Layout

- `crates/core`: the engine (`cinem-mlv-core`), a Rust library with a C interface for the player.
- `crates/cli`: the `cinem-mlv` command-line tool.

## Checking the encoder

```
cargo run --release -p cinem-mlv-core --example synth -- test.mov source.yuv 2520 1080 4 2
ffmpeg -i test.mov -f rawvideo -pix_fmt yuv444p12le decoded.yuv
```

Comparing `source.yuv` and `decoded.yuv` gives about 65 dB PSNR at quantiser 2 on a 12-bit scale.

The encoder has been checked against FFmpeg's decoder only. Whether Apple's own decoders (QuickTime Player, Final Cut) accept the files is still being verified.

## Licence

GPL v2 or later, like [cinem](https://github.com/dumanhaydar/cinem). See [LICENSE](LICENSE). "ProRes" is a trademark of Apple Inc.; this project is not affiliated with or endorsed by Apple.
