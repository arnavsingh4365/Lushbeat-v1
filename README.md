# Lushbeat

A fast desktop music player (Rust, CPU-rendered glass UI) for your local library and YouTube Music.

## Features
- **Home** with your YouTube Music playlists, recently streamed songs and your library
- **Sign in**: Settings → Choose cookies.txt (export it from a browser signed in at music.youtube.com). Your playlists and Liked songs then appear on Home. Sign out deletes the file.
- **Equalizer**: 10 bands + preamp, presets, live response curve
- **Automix**: equal-power crossfade between songs (1–12 s) and autoplay of similar songs when a YouTube queue ends
- **Addons**: lossless/FLAC toggle, cubic high-quality resampling, quality badges (FLAC / Hi-Res / bit depth / sample rate)
- Streaming needs `yt-dlp` (one-click install on the YouTube Music page)

Settings live in `%APPDATA%\Lushbeat\config.txt` (migrated from the old `Laya` folder).
Treat `yt-cookies.txt` like a password: it gives access to your Google account session.

## Build
`cargo build --release` → `target/release/lushbeat.exe`. On GitHub: push, then Actions → "Build Windows" → download artifact `lushbeat-windows`.

Dev helpers: `lushbeat --screenshot out.png [--page stream|library|search|settings] [--np] [--signed]`, `lushbeat --bench`.
