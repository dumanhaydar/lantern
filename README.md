# cinem-mlv

Tools for the MLV raw video files recorded by [cinem](https://github.com/dumanhaydar/cinem) (and Magic Lantern): a command-line exporter to Apple ProRes and a lightweight macOS player, built on one Rust engine with no external dependency.

**Status: work in progress.** What exists today:

| Part | State |
|---|---|
| ProRes 4444 encoder (Rust, written from the public bitstream description) | done, checked by decoding its output with FFmpeg |
| QuickTime (.mov) writer | done |
| MLV reader, lossless decompression | to do |
| Debayer and colour (Log by default, Rec.709 as an option) | to do |
| `cinem-mlv` command-line exporter (macOS, Linux, Windows) | to do |
| macOS player (Swift) on the Rust engine | to do |

## Layout

- `crates/core`: the engine (`cinem-mlv-core`), a Rust library with a C interface for the player.
- `crates/cli`: the `cinem-mlv` command-line tool.

## Checking the encoder

```
cargo run --release -p cinem-mlv-core --example synth -- test.mov source.yuv 2520 1080 4 2
ffmpeg -i test.mov -f rawvideo -pix_fmt yuv444p12le decoded.yuv
```

Comparing `source.yuv` and `decoded.yuv` gives about 65 dB PSNR at quantiser 2 on a 12-bit scale.

## Licence

MIT. See [LICENSE](LICENSE). "ProRes" is a trademark of Apple Inc.; this project is not affiliated with or endorsed by Apple.
