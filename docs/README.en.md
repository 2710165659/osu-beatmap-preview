<div align="center">

<img src="../crates/osu-beatmap-preview-web/public/logo.svg" alt="osu! Beatmap Preview" width="112" height="112">

# osu! Beatmap Preview

[![Release](https://img.shields.io/github/v/release/2710165659/osu-beatmap-preview?color=FF6600)](https://github.com/2710165659/osu-beatmap-preview/releases)
[![License](https://img.shields.io/badge/License-MIT-2EA44F)](../LICENSE)
[![Rust](https://img.shields.io/badge/Rust-stable-000000)](https://www.rust-lang.org/)

[中文](../README.md) | [English](README.en.md)

</div>

Export osu! beatmaps and replays from all four modes as PNG, GIF, or MP4 with the CLI. Play them in the browser to seek through a map or switch skins during playback.

![All four modes in the default style, with PNG overviews, segmented GIFs, MP4 videos, Mods, and custom skin support](total.png)

## Features

- **Four beatmap modes**: osu!standard, osu!taiko, osu!catch, and osu!mania, with static overviews, segmented animations, and videos with music.
- **Replay preview**: load local OSR files, online scores, or player scores to display cursor movement, input, judgements, and the score HUD. Export PNG/GIF/MP4 with the CLI or play interactively on the web.
- **Custom skins**: load Legacy skins in all four modes and optionally give beatmap textures priority. The web player includes a Legacy skin and supports switching skins during playback.
- **Mods and conversion**: adjust difficulty, visibility, speed, and mode-specific settings. Convert Standard maps to Taiko, Catch, or Mania. See the [CLI Mod reference](../crates/osu-beatmap-preview-cli/README.md#mod-支持) for supported combinations.
- **Media**: MP4 and web playback support backgrounds, background video, storyboards, and hitsounds, preferring samples supplied by the beatmap. Video and storyboards are disabled by default in the CLI and enabled by default in the web interface.
- **Local and online files**: download by beatmap ID, load local OSU/OSZ files, or pair an external beatmap with its media archive. Replays validate the original beatmap bytes against the recorded MD5.
- **Standalone CLI**: skins, fonts, H.264, and AAC are embedded. No FFmpeg or extra runtime resources are required. Windows tries NVENC/AMF and falls back to CPU encoding.

## Quick start

Download the CLI or web package from [Releases](https://github.com/2710165659/osu-beatmap-preview/releases). Each works independently.

### CLI export

Binaries are available for Windows x64, Linux x64, macOS Intel, and Apple Silicon. These examples assume the binary is named `osu-beatmap-preview-cli` and is on `PATH`. Linux/macOS users must first grant execute permission.

```bash
osu-beatmap-preview-cli --bid=738063
osu-beatmap-preview-cli --osz-file=map.osz --bid=738063 --skin="My Skin.osk" --beatmap-skin --fmt=gif
osu-beatmap-preview-cli --osz-file=map.osz --bid=738063 --fmt=mp4
osu-beatmap-preview-cli --type=osr --osr-file=play.osr --osu-file=map.osu
```

Beatmap and replay exports default to GIF for Standard and PNG for the other modes. Replay MP4 export requires a matching archive with audio. Successful requests return JSON on stdout with the absolute output path in `preview-img`.

`--skin` accepts a skin directory or an `.osk` file. Add `--beatmap-skin` to prefer matching textures in the beatmap archive. Standard scales the cursor with circle size by default. See [skin settings](../crates/osu-beatmap-preview-cli/README.md#皮肤配置) for per-format cursor size, hit effects, and optional Classic fallback textures.

See the [CLI guide](../crates/osu-beatmap-preview-cli/README.md) for parameters, segment selection, Mods, and configuration.

### Web playback

The release web package requires Node.js 18+ and a browser supporting WebGPU or WebGL 2. Unzip it and run:

```bash
node backend/server.js
```

Open [http://127.0.0.1:8787](http://127.0.0.1:8787) and choose beatmap or replay preview. Select the built-in Legacy skin or open a local `.osk` on the loading screen or in playback settings. Playback supports seeking, speed, volume, resolution, and frame-rate controls. Online share links use `/bids/<beatmapID>` and `/scores/<scoreID>`.

Online replay downloads and MD5-based beatmap lookups require official API credentials configured by the server operator. A local replay paired with a matching complete OSZ works offline. See the [web guide](../crates/osu-beatmap-preview-web/README.md) for credentials and HTTPS deployment.

## Documentation

| Document | Contents |
| --- | --- |
| [CLI guide](../crates/osu-beatmap-preview-cli/README.md) | Downloads, beatmap/replay export, parameters, Mods, configuration, caches, and logs |
| [Web guide](../crates/osu-beatmap-preview-web/README.md) | Input sources, share links, server options, endpoints, and deployment |
| [WASM guide](../crates/osu-beatmap-preview-wasm/README.md) | Building, JavaScript APIs, audio integration, and host responsibilities |
| [Batch rendering report](report.md) | Timings and resource use across seven suites by [output format](report.md#按输出格式) and [game mode](report.md#按游戏模式) |
| [Changelog](../CHANGELOG.md) | Main changes by version |
| [Third-party notices](THIRD_PARTY_NOTICES.md) | Codec, font, sound, and frontend licenses |

The detailed guides are written in Chinese.

## Build from source

The CLI requires stable Rust and a working C/C++ toolchain:

```bash
git clone https://github.com/2710165659/osu-beatmap-preview.git
cd osu-beatmap-preview
cargo build --release
cargo test --workspace --all-features --all-targets
```

The default workspace member is the CLI. Its output is `target/release/osu-beatmap-preview-cli` (`.exe` on Windows).

To run the Windows benchmarks, build the release CLI, put `ffprobe` on your `PATH`, and run `pwsh -File scripts/batch_render_all.ps1` from the repository root. This recreates the suite directories and deletes loose files in the output root. The report goes to `%TEMP%/osu-beatmap-preview/outputs/batch-all/report.md`. Add `-UpdateDocs` to copy it into the repository.

Frontend builds require Node.js 20.19+. For WASM, install the `wasm32-unknown-unknown` target and a `wasm-bindgen-cli` matching `Cargo.lock`, as described in the [WASM guide](../crates/osu-beatmap-preview-wasm/README.md#构建). Then run:

```bash
cd crates/osu-beatmap-preview-web
npm install
npm run build:wasm
npm run build
npm test
npm start
```

On Windows, `run_web.ps1` in that directory installs dependencies, builds, and starts the server. Docker deployment is covered in the [web guide](../crates/osu-beatmap-preview-web/README.md#docker-部署).

## License

Project code is licensed under [MIT](../LICENSE). The bundled web Legacy skin and optional Classic assets are for non-commercial use only. See the [third-party notices](THIRD_PARTY_NOTICES.md) for skin, codec, Torus font, and replay sound licenses.
