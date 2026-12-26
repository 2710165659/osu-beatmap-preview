<div align="center">

<img src="crates/osu-beatmap-preview-web/public/logo.svg" alt="osu! Beatmap Preview" width="112" height="112">

# osu! Beatmap Preview

[![Release](https://img.shields.io/github/v/release/2710165659/osu-beatmap-preview?color=FF6600)](https://github.com/2710165659/osu-beatmap-preview/releases)
[![License](https://img.shields.io/badge/License-MIT-2EA44F)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-stable-000000)](https://www.rust-lang.org/)

[中文](README.md) | [English](docs/README.en.md)

</div>

用 CLI 将 osu! 四模式的谱面和回放导出为 PNG、GIF 或 MP4，或在浏览器里实时播放、跳转和切换皮肤。

![四模式默认样式预览，展示 PNG 长图、分段 GIF、MP4、Mod 和自定义皮肤支持](docs/total.png)

## 功能

- **四模式谱面预览**：支持 osu!standard、osu!taiko、osu!catch、osu!mania，分别提供静态概览、分段动图和带音乐的视频。
- **回放预览**：读取本地 `.osr`、在线成绩或玩家成绩，还原光标、按键、判定与成绩 HUD；CLI 支持 PNG/GIF/MP4，Web 支持实时播放与跳转。
- **自定义皮肤**：四模式均可加载 Legacy 皮肤，也可优先使用谱面包里的贴图。Web 提供内置 Legacy 皮肤，支持播放中换肤。
- **Mod 与转谱**：支持难度、可见性、速度及模式专属 Mod；Standard 可转为 Taiko、Catch 或 Mania，具体范围见 [CLI 文档](crates/osu-beatmap-preview-cli/README.md#mod-支持)。
- **音画合成**：MP4 与 Web 支持背景图、背景视频、故事板和打击音，优先使用谱面自带音效。背景视频与故事板在 CLI 默认关闭，在 Web 页面默认开启。
- **本地与在线资源**：支持按谱面 ID 下载，或读取本地 `.osu`、`.osz`；外部谱面可搭配媒体包使用，回放按原始谱面的 MD5 校验。
- **单文件 CLI**：内嵌皮肤、字体及 H.264/AAC 编码器，运行无需 FFmpeg 或额外资源。Windows 自动尝试 NVENC/AMF，失败后使用 CPU 编码。

## 快速开始

从 [Releases](https://github.com/2710165659/osu-beatmap-preview/releases) 下载 CLI 或 Web 包，两者可独立使用。

### CLI 导出

CLI 提供 Windows x64、Linux x64、macOS Intel 和 Apple Silicon 产物。以下示例假定已将程序命名为 `osu-beatmap-preview-cli` 并加入 `PATH`；Linux/macOS 首次运行前需要添加执行权限。

```bash
# 在线谱面：Standard 默认 GIF，其他模式默认 PNG
osu-beatmap-preview-cli --bid=738063

# 用本地皮肤导出 GIF，优先使用谱面包里的同名贴图
osu-beatmap-preview-cli --osz-file=map.osz --bid=738063 --skin="My Skin.osk" --beatmap-skin --fmt=gif

# 从本地谱面包导出视频，多难度包用 --bid 选择
osu-beatmap-preview-cli --osz-file=map.osz --bid=738063 --fmt=mp4

# 回放：与谱面相同，Standard 默认 GIF，其他模式默认 PNG
osu-beatmap-preview-cli --type=osr --osr-file=play.osr --osu-file=map.osu
```

成功后 stdout 返回 JSON，`preview-img` 为产物绝对路径。参数、Mod、选段和配置见 [CLI 使用说明](crates/osu-beatmap-preview-cli/README.md)。

`--skin` 也接受皮肤目录。Standard 可按输出格式设置光标大小，默认随谱面圈大小缩放。自动光标、拖影、击打效果和可选的 Classic 补图资源见[皮肤配置](crates/osu-beatmap-preview-cli/README.md#皮肤配置)。

### Web 实时预览

Web 包需要 Node.js 18+ 和支持 WebGPU 或 WebGL 2 的浏览器。解压后在包目录运行：

```bash
node backend/server.js
```

访问 [http://127.0.0.1:8787](http://127.0.0.1:8787)，选择「谱面预览」或「回放预览」。在加载页或播放设置里点击「使用 Legacy 皮肤」，也可以打开本地 `.osk`。播放中可调节倍速、音量、分辨率和帧率。在线分享链接为 `/bids/<谱面ID>` 和 `/scores/<成绩ID>`。

在线回放下载与按 MD5 自动查谱需要部署者配置官方 API 凭据；本地回放搭配匹配的完整谱面包可离线使用。运行、认证及 HTTPS 部署见 [Web 站点说明](crates/osu-beatmap-preview-web/README.md)。

## 文档

| 文档 | 内容 |
| --- | --- |
| [CLI 使用说明](crates/osu-beatmap-preview-cli/README.md) | 下载、谱面与回放导出、参数、Mod、配置、缓存与日志 |
| [Web 站点说明](crates/osu-beatmap-preview-web/README.md) | 预览来源、分享链接、启动参数、后端接口与部署 |
| [WASM 使用说明](crates/osu-beatmap-preview-wasm/README.md) | 构建、JavaScript API、音频接入与宿主职责 |
| [批量渲染报告](docs/report.md) | 七组测试的耗时与资源占用，按[输出格式](docs/report.md#按输出格式)和[游戏模式](docs/report.md#按游戏模式)汇总 |
| [更新记录](CHANGELOG.md) | 各版本的主要变化 |
| [第三方声明](docs/THIRD_PARTY_NOTICES.md) | 编解码器、字体、音效及前端依赖的许可 |

## 从源码构建

CLI 需要稳定版 Rust 和可用的 C/C++ 编译环境：

```bash
git clone https://github.com/2710165659/osu-beatmap-preview.git
cd osu-beatmap-preview
cargo build --release
```

默认构建 CLI，产物为 `target/release/osu-beatmap-preview-cli`（Windows 加 `.exe`）。运行 Rust 测试：

```bash
cargo test --workspace --all-features --all-targets
```

在 Windows 上复测渲染性能时，先构建 Release 版 CLI，并确保 `ffprobe` 在 `PATH` 中。从仓库根目录运行 `pwsh -File scripts/batch_render_all.ps1`。脚本会重建各组输出目录并清理输出根目录下的散文件。报告写入 `%TEMP%/osu-beatmap-preview/outputs/batch-all/report.md`，加 `-UpdateDocs` 可同步到仓库。

Web 前端构建需要 Node.js 20.19+；WASM 还需要 `wasm32-unknown-unknown` 目标和与 `Cargo.lock` 一致的 `wasm-bindgen-cli`。完成 [WASM 构建准备](crates/osu-beatmap-preview-wasm/README.md#构建) 后运行：

```bash
cd crates/osu-beatmap-preview-web
npm install
npm run build:wasm
npm run build
npm test
npm start
```

Windows 可运行该目录的 `run_web.ps1` 完成安装依赖、构建和启动；Docker 用法见 [Web 站点说明](crates/osu-beatmap-preview-web/README.md#docker-部署)。

## 许可证

项目代码采用 [MIT License](LICENSE)。Web 内置的 Legacy 皮肤和可选的 Classic 资源仅供非商业使用。皮肤素材、编解码器、Torus 字体和回放提示音的许可见[第三方声明](docs/THIRD_PARTY_NOTICES.md)。
