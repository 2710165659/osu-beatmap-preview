# Changelog

记录各版本面向用户的主要变化。

---

## [1.7.0] - 2026.12.26

### Added

- 四模式谱面与回放预览支持自定义 Legacy 皮肤。CLI 可读取皮肤目录或 `.osk`，Web 可在播放中切换皮肤（#13）。
- 支持优先使用谱面包内的皮肤贴图，CLI 可通过资源 DLL 补齐缺失的 Classic 素材（#13）。
- Web 提供内置 Legacy 皮肤，可在加载页或播放设置中直接选用。
- Standard 可按输出格式设置光标大小，默认根据应用 Mod 后的圈大小调整光标和拖影（#13）。
- Standard 支持分别开关击打动画和击打闪光（#13）。
- Taiko 新增 Kiai 动画（#13）。
- Web 可在播放中切换 Standard 的击打动画和闪光，以及 Mania 的击打闪光。

### Changed

- 统一 Standard 滑条的轨迹、边框与颜色绘制（#13）。
- Standard 光标的旋转、按下放大、拖影与回放烟雾效果跟随皮肤设置和贴图。
- 四模式的 CPU 与 WGPU 渲染共享皮肤绘制逻辑，按模式、输出格式与回放需求解码贴图。
- Mania 整谱长图复用音符采样结果，减少重复计算。

### Fixed

- 修复 Standard 滑条头提前消失及回放与谱面预览淡出时机不一致的问题（#13）。
- 修复 Standard 引导线和转盘动画显示异常、转速文字错位的问题。
- 修复四模式回放判定的位置、动画和遮挡问题，以及血条、评级和连击数显示异常。
- 修复 Taiko 转盘动画和判定层级异常。
- 修复 Catch 接果位置偏移和漏果特效显示错误。
- 修复 Standard 转 Mania 时部分音符分配偏差，以及 Mania 双舞台布局和长条击打光效异常。
- 减少 Web 加载和切换预览时的卡顿，避免重复选择同一皮肤时重新解包。

### Contributors

- `-Spring Night-`（#13）。

---

## [1.6.2] - 2026.12.05

### Changed

- CLI 加载包含多个难度的 OSZ 时，未指定 `--bid` 或指定 ID 不匹配的错误信息会列出可选难度名称、文件名及谱面 ID。

### Fixed

- 修复 Catch 首条红线之前的滑条时长计算错误，以及由此导致的后续香蕉位置与游戏不一致的问题。
- 修复 Catch PNG 整谱导出时，小数毫秒的滑条尾果可能被裁掉的问题。

---

## [1.6.1] - 2026.11.18

### Added

- Web 预览新增 WebGL 2 渲染后端，WebGPU 不可用时自动回退，并支持播放中切换可用后端。
- Web 播放页新增全屏与暂停控制。

### Changed

- Web 音频在共享缓冲或 AudioWorklet 不可用时自动尝试兼容输出，改善不同浏览器与部署环境下的播放兼容性。

### Fixed

- 修复 CLI 使用 `--bid` 预览缺失有效 `BeatmapID` 的旧版谱面时被拒绝的问题（#11）。
- 修复 Web 谱面 ID 校验问题及后台下载的媒体资源功能失效的问题。
- 修复 Web 拖动进度条时意外选中页面内容的问题。

### Contributors

- `yaowan233`（#11）。

---

## [1.6.0] - 2026.11.11

回放预览基本完成。

### Added

- Standard 回放预览新增 Smoke 烟雾效果，并支持 Aspire 谱面的回放绘制。
- 扩展 Taiko、Catch、Mania 回放的 Mod 支持，新增 Catch Mirror、Taiko 与 Catch Relax，以及三模式的 No-Fail、Sudden-Death、Perfect 和 Mania Easy、Hard-Rock 支持。
- Mania GIF、MP4 与实时预览新增 Fade-In（FI）支持。

### Changed

- Taiko PNG 物件间距支持 `auto`、`most` 与固定 BPM 三种策略，默认使用 `most`，按谱面物件范围内持续时间最长的 BPM 排版。
- Catch PNG 回放预览区分普通移动与 Dash 轨迹颜色，并将轨迹绘制在接盘上方。
- CLI 回放结果 JSON 的成绩与判定统计并列显示重算值和原记录值，缺失的原记录以 `-` 表示。
- 回放文件字段校验与 lazer 对齐，改善旧版回放及扩展元数据的兼容性；失败判定遵循 lazer 回放规则。

### Fixed

- 修复旧谱面非正滑条长度的解析与 Taiko 转换兼容问题（#10）。
- 修复 Taiko 滚奏重叠时遗漏正常击打判定的问题（#10）。
- 修复 Standard 回放预览将同侧键盘与鼠标输入拆分显示的问题。

### Contributors

- `yaowan233`（#10）。

---

## [1.5.7] - 2026.11.07

### Added

- Taiko PNG 回放预览新增击打早晚与错误击打标记。

### Changed

- 回放预览默认输出格式与谱面预览一致：Standard 为 GIF，其他模式为 PNG。
- 指定谱面查询玩家回放时，省略 `--mode` 默认使用谱面原生模式。
- 统一 Taiko、Catch、Mania PNG 回放预览的配色与样式，Taiko、Catch 同时显示时间标签与准确率、评级。
- 优化 Mania PNG 回放导出性能。

### Fixed

- 修复回放参数错误提示不准确的问题，明确指出缺失、互斥或不适用的参数。
- 修复未启用 `replay` 功能时的编译错误。

---

## [1.5.6] - 2026.11.07

### Added

- Taiko、Mania 回放新增 PNG 时间轴导出，显示真实按键、分级判定与成绩快照，四模式均支持 PNG/GIF/MP4 回放导出。

### Changed

- 回放查询的 `--mode` 支持 `std`、`standard`、`fruit`、`ctb`、`catch` 别名。
- README 与 Web 页面使用统一的项目 Logo。

### Fixed

- 修复 Catch 在 HR 下的物件随机偏移与游戏不一致，导致回放判定错误的问题。

---

## [1.5.5] - 2026.11.03

### Added

- Mania 回放预览支持 GIF、MP4 与 Web 实时预览，显示按键、连击与判定反馈，并支持配置连击与判定位置。
- Catch 回放新增 PNG 分列时间轴导出，显示接盘轨迹、漏接标记、成绩快照与香蕉接取情况。

### Changed

- Mania GIF 默认采用 2×2 网格，默认关闭 SV 标签，关闭时不再为标签预留空间。
- 优化 Catch 回放中盘上物件的渲染性能。

### Fixed

- 修复 Catch 接盘被盘上及下落物件遮挡的问题。

---

## [1.5.4] - 2026.10.30

### Added

- Mania GIF、MP4 与 Web 实时预览新增击打闪光效果，支持通过 `SHOW_HIT_FLASH` 配置开关。

### Changed

- Linux 构建与发布环境固定为 Ubuntu 24.04。

---

## [1.5.3] - 2026.10.29

### Added

- Taiko 回放预览支持 `CL`（Classic），并支持 GIF 导出。
- Catch 回放预览支持 GIF、MP4 与 Web 实时预览。

### Changed

- 将 `AT` 的显示效果改为独立配置：Standard 自动光标、Catch 自动接盘默认关闭，Taiko 击打按键与 Note 击飞效果默认开启。
- 更新 Catch 接盘样式，增加 Note 堆叠与随 Combo 散开效果。
- Taiko PNG 按完整小节自适应排版，每行保持四小节，超长小节连续拆分显示（#9）。

### Contributors

- `yaowan233`（#9）。

---

## [1.5.2] - 2026.10.24

### Added

- 新增 Taiko 回放预览，支持 Web 实时预览与 CLI MP4 导出。
- Standard 回放新增 PNG 快照网格导出。
- Taiko 新增 `AT`（Autoplay），支持自动击打按键与 Note 击飞效果。
- Mania 新增 `MR`（Mirror）镜像 Mod（#8）。

### Changed

- Standard MR 支持扩展至 PNG/GIF/MP4 导出。
- Taiko GIF 默认采用 2×2 布局，调整 MP4 与实时预览的轨道位置以贴近游戏表现。
- 简化渲染配置，将间距、配色等固定样式移入代码常量。
- 优化 CPU 与 WGPU 渲染、GIF 编码及背景视频和故事板的处理性能。
- Web 在加载谱面前检查 WebGPU 支持情况，仅在不可用时显示提示。

### Fixed

- 修复 Standard 回放预览未隐藏 Great 判定效果的问题。
- 修复变速 Mod 导致打击音音高异常的问题。
- 修复 Taiko GIF 在 `HD`、`FL` 下闪烁的问题。
- 修复 Web 普通谱面预览可选择不影响画面的回放专用 Mod 的问题。

### Contributors

- `yaowan233`（#8）。

---

## [1.5.1] - 2026.10.18

### Changed

- CPU 与 WGPU 共用 Standard 渲染组装逻辑，统一 CLI 导出与 Web 预览的表现。
- 移除四模式 MP4 中未使用的 `BLACK_OPAQUE` 及 Standard MP4 的 `CANVAS_BACKGROUND_COLOR` 配置项。

### Fixed

- 修复 Standard 回放预览的 HUD 未随输出缩放倍率调整的问题。
- 修复 Standard 回放预览 Note 叠加错误的问题。

---

## [1.5.0] - 2026.10.18

### Added

- 增加主模式的回放预览，其他三模式将会陆续上线。

### Changed

- CLI 本地谱面输入使用 `--osu-file` 和 `--osz-file`，支持独立输入或组合使用。
- 重构项目代码，整理模块与目录结构。

### Fixed

- 修复随机选段使用固定种子，导致每次选择相同时间点的问题。
- 修复四模式 GIF 的 Preview 标签变灰的问题。
- 修复复制或重新下载同一程序后重复渲染的问题，输出缓存改用编译时构建时间。

---

## [1.4.2] - 2026.10.13

### Added

- Catch 新增 `AT`，支持自动接盘、Dash 拖尾和香蕉雨路线。

### Changed

- Catch `FL` 光圈跟随接盘位置。
- 调整 Taiko 转盘显示：PNG 新增击打次数和时长，GIF、MP4 与实时预览更新转盘样式和配色（#7）。

### Fixed

- 修正 Taiko 判定圆显示（#7）。
- 修复部分故事板缩放和颜色命令结束后显示异常的问题。

### Contributors

- `yaowan233`（#7）。

---

## [1.4.1] - 2026.10.10

### Added

- Standard 新增 `AT`（Autoplay），支持显示自动光标。

### Changed

- Standard 转盘改为 Argon 样式，移除休息段文字提示。
- 优化极端滑条谱面、背景视频和故事板的渲染性能。

### Fixed

- 修复部分滑条形状和滑条中途停顿效果错误。
- 修复 Aspire 谱面的音频混合与音画不同步问题。
- 修复 Taiko `HD` / `FL` 下音符颜色变灰，以及 `HD` 跳过滑条和转盘的问题。

---

## [1.4.0] - 2026.10.04

### Added

- 故事板支持：四模式 `mp4` 新增 `ENABLE_STORYBOARD` 配置项（默认关闭），网页「画面」新增「故事板」开关（默认开启）。
- 背景视频支持：四模式 `mp4` 新增 `ENABLE_BACKGROUND_VIDEO` 配置项（默认关闭），网页「画面」新增「背景视频」开关（默认开启）。
- Web「画面」新增「背景暗化」滑杆（0–100%，默认 70%）与「谱面打击音」开关。
- Web 预览新增实时帧率显示，「帧率显示」可开关（默认开启）。
- 四模式新增 `FL`，Taiko / Mania 新增 `HD`：覆盖 GIF、MP4 与实时预览（Standard 的 PNG 也支持 `FL`），Mania 的 `HD` 与 `FL` 互斥（#6）。
- 四模式新增 `NC`（Nightcore）与 `DC`（Daycore）：速度同 `DT`/`HT`，音乐固定按 `1.5x` / `0.75x` 变调（同游戏的 `ModNightcore` / `ModDaycore`），`NC` 叠加 kick / clap / hat / finish 节拍鼓点。

### Changed

- Web「画面」设置重组：倍速改为 0.1x–3x 连续滑杆，背景视频、故事板、谱面打击音、帧率显示收进「其他」一行。
- `DT`/`HT` 改为保调变速（只变速不变调），网页倍速 chips 仍与游戏一致变调。
- Web 可选 Mod 清单与 core 支持矩阵统一（WASM 新增 `supportedMods`），与 GIF/MP4 的校验同源。
- 批量渲染脚本重组到 `scripts/` 目录，报告列统一并生成 `results.csv` 与 `report.md`。

### Fixed

- 修复 Web 预览偶尔黑屏的问题。
- 修复 Catch `HD` 在 Kiai 区段随 BPM 闪烁的问题，改为持续保留淡淡轮廓（#6）。

### Contributors

- `yaowan233`（#6）。

---

## [1.3.4] - 2026.09.30

### Added

- Catch 支持 `HD`：水果、水滴与香蕉在到达判定线前渐隐（#4）。
- WASM 输入改为单文件（`.osu` / `.osz` 字节），解包与音乐/背景/音效解码全部移入 wasm。
- WASM 新增时钟接口（`play` / `pause` / `seek` / `setRate` / `clockMs`）与统一混音输出（`pullAudio` / `onAudioClock` / `audioEpoch`）。

### Changed

- Catch 的 hyperdash 外圈默认色改为 `#FF0000`，可用 `skin.HYPER_DASH` 配置（#4）。
- Web 移除 `<audio>` 元素与静音 WAV 假时钟，时钟统一由 WASM 维护。
- 倍速下音乐与音效一起变速变调（与 CLI 一致）。
- GIF 帧延迟按精确帧率分摊厘秒，时长不再因逐帧取整而缩短（#5）。

### Fixed

- 修复换 Mod 或切换谱面后复用旧 Standard 渲染缓存导致的花屏（#5）。
- 修复 `DT`/`HT` 下 Taiko 音符间距被重复缩放的问题（#5）。
- 修复非 Windows 平台误读 `OSU_PREVIEW_NO_GPU` 的问题（#4）。
- 修复带 bank 前缀的转盘旋转音（如 `normal-spinnerspin`）不循环播放的问题。

### Contributors

- `yaowan233`（#4、#5）。

---

## [1.3.3] - 2026.09.26

### Added

- Standard 新增follow point，argon pro 2022 样式。
- Taiko / Catch / Mania 的 PNG 支持区间段渲染。
- CLI 新增 `--input-file`，可直接预览本地 `.osu` / `.osz`。
- Web 加载页支持选择本地 `.osu` / `.osz`。

### Changed

- Web 实时预览在最后一个物件后多保留 2s 余韵才结束。

### Fixed

- 修正连击色取色序号。
- 修复 Taiko 转谱滑条错误。

---

## [1.3.2] - 2026.09.18

### Performance

- MP4 输出改为流水线并行：渲染线程池持续出帧，编码与封装在独立线程顺序执行，编码阶段不再让渲染线程空闲，大幅提高视频输出速度。
- Standard 滑条主体图层缓存改为跨线程共享，大幅提高渲染速度。

---

## [1.3.1] - 2026.09.17

### Added

- 新增 `ENABLE_BEATMAP_HITSOUND`（四模式 `render.<mode>.mp4.style`，默认启用）：谱面自带打击音优先于内嵌皮肤，找不到才回退；CLI 的 MP4 导出与 Web 实时预览均已接入。

### Fixed

- MP4 物件层改为与视频画布同尺寸，越界物件只在视频边界被裁剪，不再于内容框边界被切掉一半；输出分辨率与物件尺寸不变，PNG/GIF 与实时预览不受影响。
- 转盘的旋转音、奖励音与判定音改用转盘结束处的 timing point 参数。
- 修复 Hitsound 音效错误问题。
- 修复 ctb 接盘宽度与 EZ 红白果判定。

---

## [1.3.0] - 2026.09.15

### Added

- 新增打击音支持，覆盖 CLI 的 MP4 导出与 Web 实时预览：音效组、音量与滑条/转盘/连打发声均按 osu! 规则还原（Taiko 用 classic 音效，其余模式用 argon pro 2022）；音效资源内嵌，新增 `ENABLE_HITSOUND` 与 `HITSOUND_VOLUME` 配置项。
- Web 播放页新增音乐音量（默认 50%）与「打击音」开关、音量滑杆（默认开启、100%）。
- WASM 新增打击音接口，画面与声音的时间轴统一由 wasm 维护。
- Standard 滑条球新增跟随滑行方向的方向箭头（argon pro 2022 样式）。
- 新增 `run_web.ps1`，在 Windows 上一键构建并启动 Web 站点。
- core 新增游玩/回放接口骨架、打击音触发 API 与音画时钟相关文档（接口默认不生效，为后续功能预留）。

### Changed

- 预览与 CLI 的 MP4 共用视频区间起点函数 `preview_start_ms`，Web 预览不再忽略 `AudioLeadIn`。
- 媒体条目策略统一到 core 的 `processing::media`，CLI 删除重复实现，Node 后端由新增的契约测试钉住。
- CLI 的音频码率由 96 kbps 提高到 160 kbps。

### Fixed

- 修复部分浏览器背景显示异常的问题。
- 修复改了内嵌默认配置并重建二进制后，导出仍复用旧输出缓存的问题。

---

## [1.2.2] - 2026.09.13

### Added

- Web 后端新增 `--tls-host=<HOST>`（可重复，也可用 `OSU_PREVIEW_TLS_HOSTS` 指定），用于把容器/服务器实际访问的域名或 IP 加进自签证书的 SAN。
- 新增 `Docker/Dockerfile-web` 与 `.gitattributes`，可构建包含 wasm 与前端产物的可部署镜像。
- Web 站点支持 `/?bid=<BID>` 深链直接进入预览，可选 `&convert=<模式>`。
- WASM 新增 `beatmapInfo(bytes)`，返回谱面概览、统计与难度等内部信息；core 新增对应的 `BeatmapInfo`。
- Web 播放页新增谱面信息条（名称与难度名），帧率新增 120 FPS 选项。
- Web 加载进度改为按阶段展示：`/resource/progress` 上报连接镜像、下载谱面包、解包、传输、就绪等阶段与字节数，前端显示实时速率与预计剩余时间；音频与背景后台下载期间在播放页顶部显示细进度条。
- Web 播放页日志新增各阶段耗时汇总，便于判断云端部署时慢在哪一段。

### Changed

- Web 包前端改为 Vue 3 单文件组件 + Tailwind CSS v4，由 Vite 构建到 `dist/`，后端模块移到 `backend/`；启动方式仍是 `node backend/server.js`，最终用户仍只需要 Node.js。
- Web 播放页重排：画面参数、Mod 与日志收进齿轮抽屉，移动端改用 `100dvh` 动态视口高度。
- Web 播放页进度条改为活动时显示、静止约 1 秒后淡出；左右方向键改为松开时跳转 ±5 秒，并支持长按快进与倒带。
- DA 参数面板改为勾选 DA 后才出现；`navigator.gpu` 为空时区分“非安全上下文”与“浏览器不支持 WebGPU”。
- Web 后端同时支持 `--flag=value` 与 `--flag value` 两种参数写法。

### Fixed

- 修复 Web 播放页播到结尾后再次播放报 `play() request was interrupted by a call to pause()` 的问题。
- 修复 Web 播放页“静音播放中”角标不消失的问题：改为按音频实际是否出声判定，并在首次点击/触摸/按键时于用户手势里恢复声音。
- 修复 Web 播放页音频重试策略：仅在缓冲与 seek 之后续播，按 500 ms 节流，不再每帧调用 `play()`。
- 修复移动端音画不同步的问题：`currentTime` 的赋值是异步 seek，此前设完就当完成；现在改为等待 `seeked` 事件、期间冻结画面时钟，并在暂停/恢复与切换帧率、分辨率时对齐音频。
- 修复暂停后再次播放时画面前进几帧即冻结、只剩音频的问题：去掉会与音频位置走散的“已落实进度”快照，改以音频自身的 `currentTime` 为唯一时钟基准。
- 修复 Web 加载页阶段文案不准确的问题：解包时不再显示“下载谱面包”，未拿到首字节时显示“服务端连接镜像”。

### Performance

- Web 加载的关键路径解耦：会话就绪即可进入播放页，音频与背景改为后台并行下载，不再等音频元数据。
- Web 播放页减少无谓的音频 seek：仅在确实需要挪动时 seek，且同一时刻只允许一个 seek 在飞。

---

## [1.2.1] - 2026.09.11

### Changed

- 版本号集中到根 `Cargo.toml` 的 `[workspace.package].version`，各 crate 改用 `version.workspace = true` / `edition.workspace = true` 继承；Web 包的 `package.json` 版本改为由 `scripts/version.mjs` 从根 `Cargo.toml` 单向同步（`npm run sync:version`，`npm run build:wasm` 与发布流程会自动执行），不再手工维护。

### Fixed

- 修复 Standard 转 mania 在 1K 以及部分 4K 谱面上报 `not enough columns to complete mania conversion` 的问题：1K 滑条现在按上游直接产出单根长条，4K 镜像路径不再错误清零第三个音符的概率，随机列查找在受限范围内无解时回退到全列确定性扫描（对应上游会抛 `NotEnoughColumnsException` 的路径）。
- 修复 `slider_gen_holds` 在上一模式占满全部可用列时生成音符数量与上游不一致的问题。

### Tests

- 新增 `3451313` 转谱 fixture 及 1K/4K golden 快照，并新增 1K–10K（含 DS）全键数转谱冒烟测试。

---

## [1.2.0] - 2026.09.11

### Added

- 新增平台无关的 `osu-beatmap-preview-renderer` crate，提供基于 WGPU 的 `SurfaceRenderer`、`OffscreenRenderer`、流式 readback、取消令牌和分类渲染错误。
- 新增 `osu-beatmap-preview-wasm` crate，提供 `WebGpuSession`：宿主把 `.osu` 字节和 WebGPU Canvas 交给 WASM，每帧在本地 GPU 绘制，不返回 RGBA 缓冲、不通过 HTTP 轮询帧。
- 新增 Web 站点与下载后端 `crates/osu-beatmap-preview-web`（Node.js，无第三方依赖）：静态站点在浏览器里用 WebGPU 播放谱面，后端只负责跨域下载并缓存 `.osu` 与 `.osz`、从 OSZ 解出音频和背景；支持 Mod 热切换、转谱、seek、`0.5x..=2.0x` 倍速和 1080P/720P/480P 切换。
- core 的公开入口固定为 `api`、`model`、`render`、`processing`，新增 `RealtimeSession`、`ResourceBundle`、`RealtimeOptions`、`TimelineInfo`；`FrameScene` 成为跨平台单帧场景描述边界。
- 新增 GUI 与移动端平台适配骨架 crate，只定义 surface、输入、播放生命周期和音频时钟边界。
- 新增 CLI 使用说明 `crates/osu-beatmap-preview-cli/README.md`、Web 站点说明 `crates/osu-beatmap-preview-web/README.md` 和 WASM 使用说明 `crates/osu-beatmap-preview-wasm/README.md`；根目录 README 精简为架构概览与文档入口。

### Changed

- 项目改为 Cargo workspace，不再保留根包，代码迁入 `osu-beatmap-preview-core`、`osu-beatmap-preview-renderer`、`osu-beatmap-preview-cli`、`osu-beatmap-preview-wasm`、`osu-beatmap-preview-gui`、`osu-beatmap-preview-mobile`；Web 站点是 Node.js 项目，不参与 Cargo 构建。
- workspace 默认成员是 `osu-beatmap-preview-cli`，普通 `cargo build --release` 只构建 CLI；CLI 二进制名从 `osu-beatmap-preview` 改为 `osu-beatmap-preview-cli`，`--help` 与 `--version` 的输出同步更名。
- core/CLI 职责重新划分：四模式的 CPU 单帧与静态场景绘制位于 core，CLI 只负责参数解析、配置、下载、缓存、日志、时间序列与布局组装、媒体编码和文件输出，且不依赖 renderer。
- 默认配置拆分为 core/CLI 共享的 `assets/shared_config.yml` 和 CLI 专用的 `crates/osu-beatmap-preview-cli/assets/cli_config.yml`；CLI 启动时把两者合并为内嵌默认配置，core 在构建期生成 `CoreConfig` 默认值。
- 发布产物固定为 CLI 与 Web 包两类：CLI 的 4 个平台资产文件名以 `-cli` 结尾，Web 包以 `osu-beatmap-preview-web.zip` 发布，内含静态站点（含 wasm 产物）、Node.js 下载后端、说明与许可证。
- Web 后端的下载与缓存策略与 CLI 对齐：多镜像竞速、Range 分块并行、osu.direct 优选 IP 与超时回退，并复用同一份缓存目录布局。
- 实时预览右上角时间标签改为跟随实际 Canvas/合成尺寸布局，不再受固定初始分辨率影响。

### Fixed

- 修复实时预览右上角时间标签随分辨率变化而错位的问题。
- 修复 Standard 转 mania 时 1K 与部分 4K/6K 谱面报 "not enough columns to complete mania conversion" 的问题：1K 滑条现在直接产出单根长条，4K 镜像概率不再被错误清零，随机列查找在受限范围内无解时回退到全列扫描。

### Performance

- 复用 GIF 帧编码缓冲区，减少逐帧分配。
- Standard MP4 预先计算每帧可见物件索引，减少逐帧筛选开销。

### Compatibility

- CLI 的 PNG/GIF/MP4 行为、配置项和 `--bid`、`--mod`、`--time-points` 等参数继续沿用 1.1.1；主要破坏性变化是二进制名、发布资产名和 workspace 内部 crate 路径。
- WGPU 绘制与实时播放只由 renderer、WASM 和 Web 站点使用；CLI 保持 CPU 导出路径。

## [1.1.1] - 2026.09.05

### Added

- 新增 `--output-dir=<DIR>`，可为本次渲染指定输出目录根路径；命令行参数不会参与配置哈希。
- Mania MP4 新增 `render.mania.mp4.style.LANE_DARKEN_ALPHA`，可配置黑色轨道暗化层的透明度，取值范围为 `0..=1`。

### Changed

- Mania 列背景不再按每个 `KEYS_N` 重复配置 `COLUMN_COLORS`，统一使用内置列背景色常量。
- 重整项目目录结构，按 `application`、`domain`、`infrastructure` 和 `render/modes` 划分应用、领域、基础设施与模式渲染代码。

### Fixed

- 修复不同谱面时长下，轨道宽高上限没有正确应用当前输出 `SCALE` 的问题。

## [1.1.0] - 2026.09.04

### Added

- 新增 `--fps=<1-60>`，可为 GIF 和 MP4 单次渲染覆盖配置中的帧率；显式帧率会参与输出缓存区分。
- GIF 新增 `--duration-time` 支持，可让每个选定时间点分别渲染指定时长；未指定时仍使用对应模式的默认片段时长。
- 新增四种模式、三种输出格式分别独立的 `SCALE` 配置，以及 `--scale` 单次输出倍率覆盖；倍率会在绘制前作用于文字、图形、间距和布局尺寸。
- 扩展库接口 `PreviewOptions`，支持传入外部配置、输出倍率和 GIF/MP4 帧率。
- Catch PNG 新增香蕉雨推荐接盘路线、edge 跳跃引导线和边缘 combo 数字，并可通过 `layout.catch.png.SHOW_BANANA_ROUTE` 开关路线计算与绘制。

### Changed

- 重整四种模式的布局配置，PNG、GIF 和 MP4 可分别配置画布边距、信息区、间距、标签、背景和视频样式；MP4 背景图与暗化程度不再由所有模式共用一组配置。
- Mania 的各输出格式可独立开关 SV 标签，PNG/GIF/MP4 的键道宽度和边界线宽度按对应皮肤配置参与布局。
- Catch 渲染物件更改为新样式：水果和水滴使用带白色边框的实心圆，香蕉使用空心圆环，Hyper Dash 使用外环提示。
- Catch PNG 的多列高度会按主要小节间隔对齐，时间标签旁新增 BPM 信息；edge 引导线会在列边界处连续衔接，减少跨列阅读歧义。
- DA 参数改为在确定目标模式后按各规则集的 Extended Limits 校验；Standard 支持 AR `-10` 至 `11`、CS/OD/HP `0` 至 `11`。
- 标准化字体、标签、边距和游玩区域的缩放计算，非 `1` 倍输出会使用倍率后缀区分文件名。

### Contributors

- `yaowan233`：贡献 Catch 预览改进，包括新样式、香蕉雨推荐路线、edge 引导线、边缘 combo 数字、列高对齐和时间/BPM 标签优化。

### Performance

- Catch 物件更改为新样式后，减少了光斑精灵生成与缓存开销，提升 Catch 渲染性能。


## [1.0.8] - 2026.08.30

### Added

- 新增统一的 YAML 配置系统。默认配置编译进可执行文件，启动时依次合并可执行文件同目录的 `config.yml` 与 `--config` 覆盖；`--config` 支持文件路径和内联 JSON/YAML，并对未知字段、类型和取值范围进行校验。
- 新增完整的可配置项，覆盖输出、缓存、配置和日志目录，以及四模式布局、颜色、皮肤、网络下载、GIF/MP4 并行参数、音视频码率与渲染行为；原独立 `skin.ini` 内容已并入默认配置。
- 新增配置隔离的输出缓存。非默认配置按规范化差异生成稳定的 6 位哈希目录，并保存只包含非默认字段的 `config.yml`；等价配置复用相同输出目录，差异配置文件采用原子写入。
- 新增 PNG、GIF 和 MP4 独立的整次请求超时，默认均为 300 秒，覆盖下载、解析、转谱、缓存检查、渲染、音频处理、编码和落盘；超时会取消后台任务、清理临时文件，并保留已有有效输出。
- MP4 新增谱面背景图支持：从 OSZ 的 `[Events]` 读取背景，兼容带引号、逗号、Windows 路径分隔符和大小写差异的文件名；背景会等比适应视频画布并保留黑边，可配置开关和暗化程度。
- 新增 Rust 库接口 `PreviewOptions`、`TimePoint` 与 `generate_preview`，可在不启动 CLI 进程的情况下调用渲染流程。
- Standard 新增 osu! stable 风格的 Stack Leniency 堆叠，以及 Slider 中间 tick、重复段 tick、Hidden/Traceable 生命周期和透明度处理。
- Taiko GIF/MP4 新增随谱面滚动的小节线、鼓滚 tick 及命中动画；小节线遵循红线节拍相位与 `OmitFirstBarLine`，并支持分别配置 GIF 与 MP4 的显示开关。

### Changed

- 重整命令行接口：Mod 使用可重复的 `--mod`，时间点使用可重复的 `--time-points=<秒数|preview>`，MP4 时长使用 `--duration-time`，外部配置使用 `--config`。旧的参数别名和专用预览参数不再接受；相关布局、间距和日志目录改由配置控制。
- GIF 与 Standard PNG 的时间点改为按布局容量处理：显式时间点未填满时优先补入 `PreviewTime`，其余片段以确定性方式选择并避免重叠。
- MP4 默认从游戏时间 `0` 请求 600 秒；短谱面输出完整可播放范围，超出谱面尾部的区间整体前移。只有显式传入时间参数时，输出文件名才追加时间后缀。
- 配置、下载、解析、校验和渲染结果统一通过 stdout JSON 返回，诊断信息保持在 stderr；命令行参数错误仅输出到 stderr。stdout 结果不再附加构建信息和日志路径字段。
- 日志路径统一由 `paths.LOG_DIR` 控制，日志文件名由配置指定；日志写入失败仍只降级为 stderr 提示，不中断渲染。
- 渲染器、下载器、日志和编码参数改为从编译期生成的强类型配置读取，减少分散常量并保持单文件发布。
- 批量 PNG/GIF 与 MP4 基准脚本已适配新的命令行参数和默认视频文件名。

### Fixed

- 修复 Taiko 转盘和鼓滚尾部出现黑边的问题。

### Performance

- GIF 与 MP4 帧渲染按配置分块并行，并根据单帧字节数动态限制并行批次，降低大画布渲染的临时内存峰值。
- 增加 Standard Slider tick、Taiko 鼓滚 tick 等程序化精灵缓存，减少重复生成和缩放开销。

## [1.0.7] - 2026.08.02

### Fixed

- OpenH264 CPU 编码器现在定期生成真实 IDR 帧，并按实际 H.264 NAL 类型写入 MP4 同步样本索引，修复 Linux 视频无法跳转以及 QQ 只能显示首帧的问题。
- 修复 OpenH264 码率控制跳过视频帧后仍向 MP4 写入零长度 sample 的问题；现保证每个输入帧都有有效 H.264 数据，并在封装前拒绝空 sample，修复 QQ Windows 播放失败或中途停止。
- MP4 封装完成后会内置执行 faststart 重排，将 `moov` 索引移动到文件前部并修正 chunk offset，修复 QQ 等聊天预览器只能播放前几秒或约 10 秒后停止的问题。
- 输出文件（PNG / GIF / MP4）改为原子写入：先写同目录临时文件，全部完成后才替换最终文件，渲染中断（如进程被强制关闭）不再在缓存路径留下损坏的半成品。缓存命中新增格式完整性校验，已损坏的旧缓存会被识别并自动重新渲染。
- OSZ 下载进度日志现在会记录请求使用的 bid，便于区分同一谱面集内不同难度的渲染请求。
- MP4 遇到 `.osu` 中缺失或无效的 `BeatmapSetID` 时，现在会根据 osu! 官方谱面页的重定向地址解析真实谱面集 ID，避免因无法下载 OSZ 音频而渲染失败。

### Added

- 新增多进程安全日志系统：`render.log`（NDJSON 汇总，每谱面一行，含时间、bid、渲染时长、谱面信息与各阶段耗时）与 `progress.log`（可 `tail -f` 实时查看的阶段事件流），默认写入 `<临时目录>/osu-beatmap-preview/logs`。
- 新增 `--log-dir=<DIR>`（覆盖日志目录）与 `--no-log`（关闭日志）参数，支持 `OSU_PREVIEW_LOG_DIR` 环境变量；stdout JSON 增加可选 `log` 字段，不影响现有解析。
- 新增 `--preview-30s`，支持在 `.osu` 的 `PreviewTime` 附近输出约 30 秒 MP4 预览视频。
- 新增 `--gif-clip` 与 `--gif-clip-label`，支持输出单屏连续 GIF；未指定时间区间时默认时长为 10 秒。
- 渲染汇总日志新增 OSZ 下载耗时、缓存命中状态与视频处理耗时。

### Changed

- `--time` / `--times` 改为使用 osu! 游戏皮肤时间轴：转谱后目标模式首物件为 `0:00`，支持负时间；所有可见时间标签同步采用该时间轴，MP4 右上角显示“当前皮肤时间 / 全谱可玩总时长”，内部谱面与音频计算仍使用绝对时间。
- OpenH264 CPU 编码器改用约 500 kbps 的独立目标码率，在画质、文件体积和编码速度之间取得平衡。
- 优化项目结构。
- OSZ 下载改为智能镜像竞速，支持低速自动回退、最多 3 个来源并行，并为 osu.direct 自动选择和缓存 Cloudflare 优选 IP。

## [1.0.6] - 2026.07.30

### Added

- MP4 输出加入从 OSZ 提取的谱面原始音频，支持 MP3、OGG 和 WAV。
- 音轨遵循 `.osu` 的 `AudioFilename`、`AudioLeadIn`、`--time` 范围以及 DT/HT 倍速。
- OSZ 下载支持 Nekoha、Sayobot、osu.direct、Catboy 镜像顺序回退。
- OSZ 下载、音频解码与 AAC 编码会和画面渲染并行执行，完成后统一封装 MP4。
- 补充 Symphonia、fdk-aac 与 Fraunhofer FDK AAC 的完整许可证及源码获取信息。

### Performance

- OSZ 下载优先使用 4 路 HTTP Range 分段并行下载，不支持 Range 时自动回退单连接下载。
- MP4 编码调整为速度和体积优先：GPU H.264 目标码率降至 900 kbps，AAC 降至 96 kbps，并启用更快的 GPU/CPU 编码预设。

## [1.0.5] - 2026.07.25

- 多项渲染与运行时性能优化，渲染速度提升一倍以上。

## [1.0.4] - 2026.07.05

### Added

- 增加视频渲染支持（`--fmt=mp4`），四种模式均可输出 H.264 MP4 视频。
- 视频 GPU 硬件加速编码：自动检测 NVIDIA NVENC / AMD AMF，无 GPU 时回退 CPU（openh264），保持单文件无运行时依赖。
- `--time=t1+t2` 支持指定 MP4 视频片段范围。

### Changed

- `--bpm` 参数重命名为 `--gap`。
- 更新 README 与使用说明文档。

## [1.0.3] - 2026.06.23

### Added

- 加入图片缓存功能。
- std模式支持TC mod。

### Changed

- 优化了项目结构

## [1.0.2] - 2026.06.21

### Added
- Mania PNG 渲染支持绘制 BPM 标签。
- Taiko PNG 渲染支持按 BPM 指定间隔绘制节拍线。
- Standard PNG 支持通过 `--time` 指定时间点。
- 转谱模式与目标模式一致时不再报错，视为无操作。
- 增加构建时间，为后续缓存做准备。

### Changed
- 更新输出文件命名方式，路径中包含模式与 mod 信息。

### Fixed
- 修复跳过空白区域时小节线偏移的问题。
- 修复 Mania 小节线节拍计算不准确的问题。
- 修复 Taiko 高 BPM 标签绘制错位的问题。

### Performance
- 多项渲染与运行时性能优化。

---

## [1.0.1] - 2026.06.14

### Changed
- 调整 Taiko / Mania / Catch 静态图渲染样式。
- 优化 Catch 渲染文件体积。
- PNG 太鼓移除鼓面图形，增大顶部留白空间。
- 优化 Standard 和 Catch 的视觉效果。

### Fixed
- 修复 Catch 香蕉位置不一致的问题。
- 修复 Catch 水果串间水滴数量错误的问题。

### Performance
- 优化 Standard、Taiko、Catch 渲染性能。

---

## [1.0.0] - 2026.06.14

### Added
- Rust 重构：从 Python 迁移到纯 Rust，单可执行文件，皮肤资源编译期嵌入。
- 四个模式 (Standard / Taiko / Catch / Mania) 的 GIF 与 PNG 预览。
- Mod 支持：`EZ` `HR` `HD` `DA` `DT` `HT` `SW` `CS` `1K`–`10K` `DS` `IN` `HO`。
- 转谱 (--convert) 支持：Standard → Taiko / Catch / Mania。
- `--time` 自定义 GIF 时间点（最多四个）。
- 自定义倍速 `DT` (1.01–2.00x) 和 `HT` (0.50–0.99x)。
- DA (Difficulty Adjust) 支持：`dacs<CS>` `daar<AR>` 等参数。
- Mania 和 Taiko 的 SV 指示与 BPM 标签。
- 批量渲染脚本 `batch_render.ps1`。
- GitHub Actions CI 工作流与 MIT License。

### Fixed
- 修复 Standard 红线处 Slider Velocity 未重置的问题。
- 修复 Bezier / Perfect Curve 滑条方向计算错误。
- 修复 Taiko 转谱 GIF 中 SV 影响 PNG note 间距的问题。
- 修复 Catch 内存泄露与首次运行缺少 output 目录的问题。
- 修复 Mania 转谱 SV 错误与时间标签重叠问题。
- 修复 Taiko Gimmick 谱面渲染崩溃。
- 修复 GIF 渲染滑条结束后残留的问题。
- 修复 Standard 谱面缺少 AR 时的兼容处理。

### Performance
- 大幅减少渲染内存占用。
- 大幅提升 GIF 渲染速度及各模式渲染速度。
