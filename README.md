# 🎬 vidpress — Video Compressor

A fast, ergonomic CLI video compressor written in Rust, powered by FFmpeg.

## TLDR
[Download the executable](https://drive.google.com/file/d/1yINFkKSq3TA1Hop7dcG3rPC8dD1GMfZB/view?usp=drive_link
)

## Requirements

- **FFmpeg** installed on your system
  - macOS: `brew install ffmpeg`
  - Ubuntu/Debian: `sudo apt install ffmpeg`
  - Windows: [ffmpeg.org/download](https://ffmpeg.org/download.html) or `choco install ffmpeg`

## Build

```bash
cargo build --release
# Binary: ./target/release/vidpress
```

Or install globally:
```bash
cargo install --path .
```

---

## Usage

### Compress a video

```bash
vidpress compress -i input.mp4
# Output: input_compressed.mp4 (same folder, medium preset)
```

**With options:**
```bash
vidpress compress \
  -i input.mp4 \
  -o output.mp4 \
  --preset high \
  --codec h265 \
  --resolution 1280x720 \
  --crf 26
```

| Flag | Description | Default |
|------|-------------|---------|
| `-i` | Input file (required) | — |
| `-o` | Output file | `<name>_compressed.<ext>` |
| `-p, --preset` | `low` / `medium` / `high` / `lossless` | `medium` |
| `-c, --codec` | `h264` / `h265` / `vp9` / `av1` | `h264` |
| `-r, --resolution` | e.g. `1280x720`, `1920x1080` | original |
| `--crf` | Quality (0–51, lower = better) | codec default |
| `--bitrate` | e.g. `1M`, `500k` (overrides CRF) | — |
| `--no-audio` | Strip audio track | false |

---

### Inspect a file

```bash
vidpress info -i video.mp4
```

Shows format, size, duration, bitrate, and all stream details.

---

### Batch compress a directory

```bash
vidpress batch -d ./videos/
# Outputs to ./videos/compressed/
```

```bash
vidpress batch -d ./videos/ -o ./output/ --preset low --codec h265
```

---

## Codecs

| Codec | Flag | Extension | Notes |
|-------|------|-----------|-------|
| H.264 | `h264` | `.mp4` | Widest compatibility |
| H.265/HEVC | `h265` | `.mp4` | ~40% smaller than H.264 |
| VP9 | `vp9` | `.webm` | Open codec, great for web |
| AV1 | `av1` | `.webm` | Best compression, slow to encode |

## Presets

| Preset | CRF offset | Speed | Use case |
|--------|-----------|-------|----------|
| `low` | +10 | Fastest | Sharing/upload |
| `medium` | 0 | Balanced | General use |
| `high` | -6 | Slow | Archiving |
| `lossless` | -23 | Slowest | Near-lossless |
