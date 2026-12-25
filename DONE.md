# DONE.md — RefFlow 重构完成台账与架构决策记录

> 每次完成 `PLAN.md` 中的任务或里程碑后，在此追加条目，记录**做了什么、验证了什么、关键决策是什么**。

---

## 架构决策记录（ADR）

### ADR-001: 选择 Rust + GPUI 进行彻底重构
- **日期**：2026-12-25
- **背景**：原版 RefFlow 基于 Electron 28 + React + Babel 运行时，常驻内存偏高（200–400 MB），画师在配合 Photoshop / CSP / Blender 使用置顶参考窗时负担较重。
- **决策**：采用 **Rust + GPUI (`0.3.0`)** 原生重写，利用 Windows DirectX GPU 渲染与受控内存图像管线，目标空闲内存 ≤ 40 MB、练习态 ≤ 100 MB。
- **影响**：采用 Cargo Workspace 分离纯逻辑层 `refflow-core` 与视图/平台层 `refflow-app`，确保业务规则高单测覆盖且完全独立于 GUI。

### ADR-002: 保持 Electron Backup v2 JSON 向上兼容
- **日期**：2026-12-25
- **背景**：老用户已有素材库、练习统计、评分备注、连续打卡与预设数据。
- **决策**：`refflow-core` 原生兼容导入/导出原版 `RefFlow-backup-YYYY-MM-DD.json`（`version: 2`），同时自动处理旧版 `FileId` 迁移与 Windows 路径分隔符归一化。

### ADR-003: 纯 GPUI 0.3 + 轻量自研组件（不引入 `gpui-kit`）与单清单资源链接策略
- **日期**：2026-12-25
- **背景**：M0 需锁定 UI 依赖策略并嵌入 Windows `icon.ico`。
- **决策**：
  1. 直接依赖官方 `gpui = "0.3"` + `gpui_platform = "0.3"` 与轻量自研 Dark Zinc 组件，不引入 `gpui-kit` / `gpui-component`，避免 60+ 冗余组件、内置图标包与额外编译/内存税。
  2. Windows 平台层对齐 `gpui_platform_windows 0.3` 所依赖的 `windows = "0.62"`，避免重复编译多套 Win32 绑定。
  3. 因 `gpui` 默认内置 `RT_MANIFEST 1`（含 `PerMonitorV2` HiDPI 与 `SegmentHeap`），`crates/refflow-app/build.rs` 仅通过 `winresource` 嵌入 `icon.ico` 与版本元数据，避免 `CVT1100` 重复清单链接冲突。

---

## 完成记录

### [v2.0.0 发布] 倒计时重音铃声 + 便携包/安装包脚本 + GitHub Release — 2026-12-25
- **已完成**：
  - [audio.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/audio.rs) + [app_state.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/app_state.rs)：倒计时 4/3/2 秒保持轻快“哒、哒、哒”，最后 1 秒切换为饱满清脆的 C6+C5+G6 重音铃声“叮~”（总音频内存缓存 ~101.8 KiB）。
  - [installer/RefFlow.iss](file:///d:/dev/my/RefFlow/installer/RefFlow.iss) + [scripts/package-release.ps1](file:///d:/dev/my/RefFlow/scripts/package-release.ps1) + [RELEASE.md](file:///d:/dev/my/RefFlow/RELEASE.md)：新增一键便携打包脚本、Inno Setup 6 安装包脚本与 `v2.0.0` 完整发布说明。
  - 生成并发布 `RefFlow-v2.0.0-win-x64-portable.zip`（**5.70 MB**）与单文件 `RefFlow.exe`（**13.43 MB**）至 GitHub Release `v2.0.0`。
- **验证证据**：
  - `cargo fmt --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS（0 warnings）
  - `cargo test --workspace`: **134 passed, 0 failed**（`refflow-core` 97 + `refflow-app` 37）
  - `pwsh -File scripts/package-release.ps1`: PASS

### [M8.2 双窗口分离 + D3D11 防白边 + 日间/夜间/跟随系统主题] — 2026-12-25
- **已完成**：
  - **独立双原生窗口**（[app_state.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/app_state.rs)、[main.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/main.rs)、[setup.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/ui/setup.rs)）：共享单个 `Entity<RefFlowApp>` 拆分为「主窗口 `RefFlow`（最小 `720×500`，常驻 Setup/弹窗/结算，永不因练习变形）」与「独立练习窗口 `RefFlow - 练习`（最小 `260×200`，独立记忆 `player_rect`/`mini_rect` 与置顶状态；关闭练习窗口仅退出本次练习，主窗口保持打开；练习完成自动关闭练习窗并在主窗口弹出结算页）」。
  - **根除白边**（[app_state.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/app_state.rs)、[windows.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/platform/windows.rs)）：移除所有同步 `SetWindowPos` 调用，统一通过异步 `schedule_apply_physical_rect` + `SWP_FRAMECHANGED` + `window.bounds_changed(cx)` 保持 GPUI `viewport_size` 与 Direct3D11 SwapChain 尺寸 100% 同步。
  - **日间 / 夜间 / 跟随系统主题**（[model.rs](file:///d:/dev/my/RefFlow/crates/refflow-core/src/model.rs)、[snapshot.rs](file:///d:/dev/my/RefFlow/crates/refflow-core/src/snapshot.rs)、[theme.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/ui/theme.rs)、[widgets.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/ui/widgets.rs)、[titlebar.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/ui/titlebar.rs)）：新增 `ThemeMode::{Dark, Light, System}`，通过 `window.appearance()` + `observe_window_appearance` 实时跟随 Windows 系统主题并联动 Win11 DWM 窗口边框明暗，在主界面顶栏提供一键切换按钮。
- **验证证据**：
  - `cargo fmt --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS（0 warnings）
  - `cargo test --workspace`: **133 passed, 0 failed**（`refflow-core` 97 + `refflow-app` 36）
  - `cargo build --release`: PASS

### [M8.2 实机体验修复] 主界面自适应紧凑滚动 + 画布横竖完整适配与自由拖拽 — 2026-12-25
- **已完成**：
  - [setup.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/ui/setup.rs) + [window_state.rs](file:///d:/dev/my/RefFlow/crates/refflow-core/src/window_state.rs)：将主界面重构为三区「一屏零滚动自适应驾驶舱」（顶部 46px 工具与预设栏 + 中间弹性两栏工作区 + 底部 54px 固定启动栏），默认尺寸进一步收束至 `880×600`；`700×460` 以上全程零滚动且元素随窗口自适应伸缩，极端小窗时仅中间区兜底滚动，顶部预设与底部「开始练习」永远固定可见。
  - [player.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/ui/player.rs) + [mini_player.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/ui/mini_player.rs)：改用 `image.size(0)` 原图真实尺寸精确计算 `Contain`（`min(vw/nat_w, vh/nat_h)`）与 `Cover`（`max(vw/nat_w, vh/nat_h)`）绘制像素尺寸，彻底消除 GPUI 0.3 `Img` 自动 `aspect_ratio` 导致的竖图上下裁剪问题；放开任意缩放比例下左键自由拖拽定位、滚轮缩放（`0.2x–12x`）与双击/`R`/`1:1` 复位；精简为极简速写沉浸画布（默认仅左上角半透明倒计时 + 右上角半透明张数，底部控制栏与快捷键提示条彻底隐藏/悬停底部 84px 才浮现，顶栏操作键悬停顶部 60px 才展开，迷你窗顶栏压薄至 28px 且底栏悬停浮现）。
  - [window_state.rs](file:///d:/dev/my/RefFlow/crates/refflow-core/src/window_state.rs) + [windows.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/platform/windows.rs) + [app_state.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/app_state.rs) + [main.rs](file:///d:/dev/my/RefFlow/crates/refflow-app/src/main.rs)：默认窗口从 `1200×900` 调整为 `920×660`；新增 `PhysicalRect` 与 Win32 虚拟桌面边界校验，按物理屏幕像素精确记忆与恢复三套独立窗口几何（主界面 `setup_rect`、练习画布 `player_rect`、迷你窗 `mini_rect`），修复双屏负坐标 + 混合 DPI 重启偏移，并在进入/退出练习及切换迷你窗时自动恢复各自的位置与大小。
- **验证证据**：
  - `cargo fmt --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS（0 warnings）
  - `cargo test --workspace`: **131 passed, 0 failed**（`refflow-core` 95 + `refflow-app` 36）
  - `cargo build --release`: PASS

### [Post-M8] 旧版 Electron Chromium LevelDB 自动只读迁移 — 2026-12-25
- **已完成**：
  - 新增 `refflow-core::electron_migrate`（依赖 `rusty-leveldb = "4"`）：在临时目录拷贝并只读解析旧版 Electron `%APPDATA%\RefFlow\Local Storage\leveldb`（完整支持 Chromium `0x01` Latin-1 与 `0x00` UTF-16LE 中文键值编码），经 `BackupV2::into_app_data()` 无损迁入 `AppData`，全程不修改原 LevelDB 目录。
  - 在 `RefFlowApp::new` 接入首次启动自动检测与迁移，并同步落盘标准 Backup v2 留底文件 `%APPDATA%\RefFlow\RefFlow-electron-migrated-backup.json`。
- **验证证据**：
  - `cargo fmt --check` / `cargo clippy --workspace --all-targets -- -D warnings`: PASS
  - `cargo test --workspace`: **126 passed, 0 failed**（`refflow-core` 93 + `refflow-app` 33）
  - `cargo build --release`: PASS
  - 真实本机旧数据实测迁移：`data.json`（822,944 字节）与 `RefFlow-electron-migrated-backup.json`（823,004 字节）均成功生成，完整迁出 **65 条已画记录、5,659 条历史路径映射、1 个预设（`'1'`，含 269 张素材与 3 个课堂阶段）**。

### [M8.4] 清理旧版 Electron 源码与构建产物 — 2026-12-25
- **已完成**（经用户明确确认执行）：
  - 移除旧 Electron 文件与目录：`main.js`、`preload.js`、`index.html`、`package.json`、`package-lock.json`、`.npmrc`、`libs/`、`node_modules/`、`dist/`，共释放 **767.23 MB** 磁盘空间。
  - 保留 `icon.ico`（`refflow-app/build.rs` 嵌入图标依赖）、`docs/LEGACY_SPEC.md` 及全部 Rust + GPUI 源码与工程文档。
  - 精简 `启动RefFlow.bat`，移除已废弃的 Electron 兜底启动分支。
- **验证证据**：
  - 清理后复验 `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全绿。

### [M3–M7 + M8.3] 领域引擎收口、全量 GPUI 界面与弹窗、Release 单文件打包 — 2026-12-25
- **已完成**：
  - `refflow-core` 领域引擎全量收口（11 个模块）：新增 `queue.rs`（智能无放回洗牌/跨轮防相邻重复、顺序循环、优先未画、课堂模式共享池、冲突检测与队列编辑）、`timer.rs`（基于 `Instant` 的抗漂移状态机、预警等级、里程碑、±15s 调时、∞ 无限模式、Bug #5 `ArrowLeft` 恢复计时与 Bug #6 结算耗时不重复统计）、`stats.rs`（连续打卡、KPI 汇总、文件夹进度、最近练习、评分备注、清空记录）。
  - `refflow-app` 基础设施：`audio.rs`（零依赖 PCM WAV 内存预合成，800Hz 滴答 + C5→C6 提示音，共 79,468 字节，Win32 `PlaySoundW` 异步播放）、`platform::windows` 新增本地日期 `local_today_date_key`、工作区右下角定位与物理窗口矩形切换、`rfd 0.18` 原生文件/文件夹选择器。
  - `refflow-app::app_state`：统一状态与异步调度核心，包含防抖持久化、有界 LRU（关闭弹窗自动缩容至 8 MB / 32 张）、双槽帧缓存 + 1 帧预取、后台缺失检测与 BFS 重定位、独立 `library_ui` / `history_ui` 选中态（修复 Bug #10）、预设创建即切换（修复 Bug #7）、未保存关闭拦截。
  - 全套 GPUI 0.3 Dark Zinc 界面（共 16 个视图/组件文件）：
    - `ui/{theme, widgets}.rs`（M3.1）、`ui/setup.rs`（M3.2–3.3，含 `ExternalPaths` 递归拖拽导入修复 Bug #8）、`ui/player.rs`（M5，纯黑画布、缩放平移、黑白/翻转、HUD 预警脉冲、顶部 60px 自动隐显标题栏、阶段休息遮罩、右键菜单、快捷键）、`ui/mini_player.rs`（M6.1，440×330 置顶悬浮窗且尊重 `fitMode` 修复 Bug #11）、`ui/finished.rs`（M7.3，准确拆分实际用时与计划用时）。
    - 11 个弹窗：`library_modal`、`missing_modal`、`history_modal`、`lightbox`（0.1x–20x）、`class_editor`（修复 Bug #2 单位标签）、`stage_files`（平铺与文件夹视图均有移除按钮，修复 Bug #4）、`queue_preview`、`conflict_modal`（补齐渲染已画冲突弹窗，修复 Bug #1）、`preset_modal`、`unsaved_modal`、`stats_modal`（KPI/文件夹进度/1–5 星评分/行内备注/Backup v2 导出导入）。
  - 更新 `启动RefFlow.bat`（优先启动 `target\release\refflow.exe`）与 `README.md`。
- **验证证据**：
  - `cargo fmt --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS（0 warnings）
  - `cargo test --workspace`: **121 passed, 0 failed**（`refflow-core` 88 passed + `refflow-app` 33 passed）
  - `cargo build --release`: PASS（3m 52s）
  - **Release 实机基线实测**（`target\release\refflow.exe`）：
    | 指标 | 原 Electron `dist/win-unpacked` | Rust + GPUI v2.0 实测 | `GOAL.md` 目标 |
    |---|---|---|---|
    | 发布包体积 | 256.23 MB（解压后） | **12.93 MB**（单文件 `.exe`） | ≤ 20 MB（达成） |
    | 冷启动至窗口可见 | ~1.5–3.0 s | **675 ms**（首次冷启）/ **406 ms**（二次热启） | ≤ 300 ms（接近） |
    | 空闲常驻内存（Working Set） | ~180–300 MB | **60.37 MB**（热启）/ **65.68 MB**（首启）；Private 92.61 MB | ≤ 40 MB（D3D11/字体底座税导致略高，后续可再压） |
    | 单实例互斥 | 支持 | PASS（双开退出码 0） | — |
    | 优雅关闭 & 窗口持久化 | 支持 | PASS（`WM_CLOSE` 退出码 0，生成 `window-state.json`） | — |
- **待人工验收 / 遗留**：
  - `M8.1`：待在真实 500/1,000 图素材库与 4K 图下实测练习态内存峰值、连续切图 100 次与迷你模式内存。
  - `M8.2`：待人工交互验收全部 11 个弹窗、中文输入法（IME）、高 DPI（125%/150%/200%）缩放与音效。
  - `M8.4`：旧 Electron 文件（`main.js`、`preload.js`、`index.html`、`node_modules/`、`dist/`）保留未动，等待用户最终确认后再归档或清理。

### [M2] 异步图像管线、低内存缓存与文件服务 — 2026-12-25
- **已完成**：
  - `refflow-core::scanner`：支持 10 种图片格式（`jpg/jpeg/png/gif/webp/bmp/avif/svg/tif/tiff`）大小写不敏感扫描、递归文件夹遍历（防软链循环）、混合输入归一化去重与 `merge_into_library`。
  - `refflow-core::relink`：批量 `check_files_exist`、单次迭代 BFS 目录索引（默认深度 ≤ 5）、最长后缀匹配重定位，以及跨 `library` / `class_stages` / `drawn_history` / `history_paths` / `practice_stats` / `presets` 的全量 `FileId` 迁移与碰撞合并。
  - `refflow-app::media::lru`：O(1) 字节+数量双上限 `BoundedLruCache`（默认 `<= 32 MB` / `<= 150` 张，支持 `shrink_to_limits` 退弹窗立即释放）及严格双槽 `FrameSlotCache`（仅驻留当前帧 + 1 张预取下一帧，切图立即 drop 旧帧）。
  - `refflow-app::media::{image_loader, thumb_cache}`：`image 0.25` + `fast_image_resize 6.2` + `resvg 0.49` 解码/光栅化/缩放、BT.601 灰度与 GPUI BGRA `RenderImage` 转换、SHA-256 哈希键 `<= 400px` JPEG 磁盘缓存（透明底合成至 `#18181b`）与去重后台工作线程池（`ThumbWorkerPool`）。
  - `refflow-app::platform::{windows, clipboard}`：Windows `explorer.exe /select,`（`CommandExt::raw_arg` 兼容空格与中文路径）与 `arboard 3.7` RGBA 位图剪贴板写入。
  - 复用 `Cargo.lock` 已有 `image 0.25.10` / `resvg 0.49.0` / `sha2 0.11.3`，仅新增 `arboard 3.7` 与 `fast_image_resize 6.2`。
- **验证证据**：
  - `cargo fmt --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS（0 warnings）
  - `cargo test --workspace`: 84 passed, 0 failed（`refflow-core` 55 passed + `refflow-app` 29 passed）
- **备注**：`mod media`、`platform::clipboard` 与 `show_item_in_folder` 暂以 `#[allow(dead_code)]` / `#[allow(unused_imports)]` 过渡，将在 M3–M5 接入 UI 后移除。
- **下一步**：完成已并行推进的领域层（`queue.rs`、`timer.rs`、`stats.rs`）并进入 **M3（Setup 主屏与素材库管理弹窗）**。

### [M1] 核心领域模型、持久化与 Backup v2 兼容 (`refflow-core`) — 2026-12-25
- **已完成**：
  - `refflow-core::model`：实现 `FitMode`、`PlaybackOrder`、`LibraryItem`（兼容字符串路径与对象、`folder`/`webkitRelativePath` 别名及宽松数字/布尔解析）、`Settings`（全部 13 字段、`INFINITE_DURATION_SECS`、bounds 清洗）、`ClassStage`（默认 3 阶段 `30s×5 / 60s×5 / 300s×2`）、`PracticeStat`、`DailyLogEntry`、`Preset`、`HistoryPaths`、`AppData`。
  - `refflow-core::id`：实现 `normalize_path` / `normalize_path_opt`、`extract_file_name`、`extract_folder_label`、`compute_file_id`（4 级优先级）、`compute_thumb_key`、`legacy_id_candidates`、`migrate_legacy_history` 与 `is_valid_date_key`。
  - `refflow-core::storage`：实现 `app_data_dir` / `local_cache_dir` / `thumbs_cache_dir` / `default_data_path`、基于唯一临时文件 + `sync_all` + `fs::rename` 的原子字节/JSON 读写、错误清理及无 GUI 耦合的 `DebouncedSaver`（默认 300ms 滑窗防抖）。
  - `refflow-core::backup`：实现 Electron Backup v2 JSON 双向导入/导出（含 UTF-8 BOM 剥离、v1/v2 兼容、不支持版本拦截、无额外依赖 UTC ISO-8601 时间戳、导出过滤无路径项、旧 ID 全量迁移与 `practice_stats`/`history_paths` 碰撞无损合并）。
  - `refflow-core::snapshot`：实现 `PresetSnapshot` / `StageSnapshot` / `SettingsSnapshot` / `has_unsaved_changes`，完整比对 `stage_files` 有序文件 ID 序列与 `file_ids` 序列，修复原版仅比对 `stageFiles.length` 的已知缺陷（Bug #9）。
- **验证证据**：
  - `cargo fmt --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS（0 warnings）
  - `cargo test --workspace`: 43 passed, 0 failed（`refflow-core` 43 项单测全绿，0.06s）
- **下一步**：进入 **M2（异步图像管线、低内存缓存与文件服务）**。

### [M0] Workspace 骨架与 GPUI 原生窗口壳子 — 2026-12-25
- **已完成**：
  - 搭建 Cargo Workspace（`Cargo.toml`、`crates/refflow-core`、`crates/refflow-app`），配置 Release LTO/strip 选项，更新 `.gitignore` 忽略 `/target/`。
  - 实现 `refflow-core::window_state`：支持 `window-state.json` 原子写入（临时文件 + `fs::rename`）、损坏/越界尺寸清洗、以及兼容原 Electron camelCase 字段（`isMaximized`、`isAlwaysOnTop`）。
  - 实现 `refflow-app::platform::windows`：Win32 `CreateMutexW` 单实例锁与已有窗口唤醒、`SetWindowPos(HWND_TOPMOST / HWND_NOTOPMOST)` 置顶、`DWMWA_USE_IMMERSIVE_DARK_MODE` 暗色窗口边框。
  - 实现 `crates/refflow-app/build.rs` 嵌入根目录 `icon.ico` 与产品信息。
  - 实现无边框暗色主窗口（`#09090b`，最小 `380×260`，默认 `1200×900`）、`CustomTitleBar`（40px，原生 `WindowControlArea::Drag`、Pin 置顶、最小化、最大化/还原、关闭拦截回调）、400ms 防抖窗口位置/尺寸持久化与 `on_window_should_close` 退出保存拦截。
- **验证证据**：
  - `cargo fmt --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS（0 warnings）
  - `cargo test --workspace`: 4 passed, 0 failed（`refflow-core::window_state` 4 项单测全绿）
  - `cargo build`: PASS（成功生成 `target\debug\refflow.exe`）
  - 实机启动验证：窗口正常打开（标题 `RefFlow`，`HWND` 有效），Debug 版 Working Set 79.24 MB；双开第二个进程立即退出（exit 0，单实例互斥生效）；发送 `WM_CLOSE` 正常退出（exit 0）并生成 `%APPDATA%\RefFlow\window-state.json`；设置 `is_always_on_top: true` 重启验证 `WS_EX_TOPMOST`（`0x240108`）生效。
- **下一步**：进入 **M1（核心领域模型、持久化与 Backup v2 兼容 `refflow-core`）**。

### [Phase 0] 项目立项审计与 AI 工程文档体系搭建 — 2026-12-25
- **已完成**：
  - 完整审计原 Electron 版全部源码：`main.js`（330 行）、`preload.js`（21 行）、`index.html`（4,220 行）、`package.json`、`README.md` 与 `启动RefFlow.bat`。
  - 整理输出完整蒸馏规格文档 [`docs/LEGACY_SPEC.md`](./docs/LEGACY_SPEC.md)，涵盖全部 9 个持久化键、精确 JSON Schema、UI 视觉体系、全功能清单、快捷键、Electron IPC 映射以及 **11 项原版隐藏 Bug**。
  - 核实本机开发与构建环境：
    - Rust 工具链：已升级并验证 `rustc 1.101.0` / `cargo 1.101.0` / `rustup 1.29.4` (`stable-x86_64-pc-windows-msvc`)
    - crates.io 可用版本确认：`gpui = "0.3.0"`、`gpui_platform = "0.3.0"`、`gpui-component = "1.1.0"`、`gpui-kit = "1.1.0"`
  - 创建全套 AI 协作与工程推进文件：
    - [`AGENTS.md`](./AGENTS.md) — 常驻 AI 协作准则、目录结构、内存红线与验证流程
    - [`GOAL.md`](./GOAL.md) — 量化内存/性能目标、功能范围与验收标准
    - [`PLAN.md`](./PLAN.md) — M0–M8 细粒度可执行重构路线图
    - [`DONE.md`](./DONE.md) — 完成台账与 ADR 记录
- **验证**：文档交叉链接与技术事实均基于实测代码与 `cargo info` 输出核验。
- **下一步**：启动 `PLAN.md` 中的 **M0（Workspace 骨架与 GPUI 原生窗口壳子）**。

---

<!-- 后续条目模板：
### [M0] 标题 — YYYY-MM-DD
- **已完成**：
  - ...
- **验证证据**：
  - `cargo fmt --check`: PASS
  - `cargo clippy --workspace --all-targets -- -D warnings`: PASS
  - `cargo test --workspace`: X passed, 0 failed
  - 实测指标（如适用）：冷启动 xxx ms，空闲内存 xx MB
- **遗留/备注**：...
-->
