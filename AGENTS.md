# AGENTS.md — RefFlow (Rust + GPUI Refactor)

本文件为所有参与 **RefFlow** 项目的 AI 代理提供常驻协作规范。请保持本文件精简高信噪比；详细背景与规格请按需查阅配套文档。

## 1. 项目概览与文档索引

**RefFlow** 是一款完全本地化、面向画师的动态速写与参考图临摹训练工具（原版为 Electron v1.2.0 单文件 React 应用）。当前核心任务是使用 **Rust + GPUI** 进行彻底重构，以获得极低内存占用、原生 Windows 120 FPS 渲染体验与更稳定的数据管理。

开工前请按顺序查阅：
1. [`GOAL.md`](./GOAL.md) — 北极星目标、内存/性能硬指标、非目标与验收标准。
2. [`PLAN.md`](./PLAN.md) — 分阶段里程碑（M0–M8）、勾选进度与每阶段验证命令。
3. [`DONE.md`](./DONE.md) — 已完成工作台账、关键技术决策（ADR）与验证证据。
4. [`docs/LEGACY_SPEC.md`](./docs/LEGACY_SPEC.md) — 原 Electron 版功能、Schema、快捷键与待修已知 Bug 蒸馏手册。
5. [`RELEASE_PLAN.md`](./RELEASE_PLAN.md) — 版本号同步、代码门禁、打包三件套（`Setup.exe` / `portable.zip` / `RefFlow.exe`）与 GitHub Release 发布标准 SOP。

## 2. 技术栈与目标目录结构

- **语言与工具链**：Rust（本机已验证 `stable-x86_64-pc-windows-msvc`, `1.101.0+`），Edition 2024。
- **UI 框架**：`gpui = "0.3"` + `gpui_platform = "0.3"`（Zed 官方 GPU 加速框架，Windows 原生 DirectX 渲染）。优先使用轻量自研 GPUI 组件以控制内存与体积；如引入 `gpui-component` / `gpui-kit` 需先在 `DONE.md` 记录权衡。
- **核心生态建议**：
  - 持久化与序列化：`serde`, `serde_json`, `directories`（数据落盘 `%APPDATA%/RefFlow/`）
  - 图像处理与缩略图：`image`, `fast_image_resize`（后台线程池解码，严控内存缓存）
  - 原生交互：`rfd`（系统文件/文件夹选择器）、`arboard`（剪贴板图片复制）、`windows`（Win32 置顶 `HWND_TOPMOST`、迷你模式边界、单实例 Mutex、资源管理器定位）
  - 音频提示：轻量波形合成播放（如 `rodio` 或原生 WASAPI/WinMM 极简短音），避免重型解码依赖
- **目标 Cargo Workspace 结构**（M0 创建，重构成型前保留原 Electron 文件作对照）：
  ```text
  RefFlow/
  ├── Cargo.toml                  # Workspace 根配置
  ├── crates/
  │   ├── refflow-core/           # 纯 Rust 领域逻辑（无 GUI 依赖，全量可单测）
  │   │   └── src/
  │   │       ├── model.rs        # 数据结构 & Backup v2 兼容 Schema
  │   │       ├── storage.rs      # 原子读写 JSON 持久化 & 防抖调度
  │   │       ├── queue.rs        # 智能不重复队列 & 课堂模式排程
  │   │       ├── timer.rs        # 抗漂移计时器 & 有效练习时长状态机
  │   │       ├── stats.rs        # 统计、连续打卡、评分/备注
  │   │       ├── relink.rs       # 批量存在性校验 & BFS 丢失文件重定位
  │   │       └── snapshot.rs     # 预设脏状态比对快照
  │   └── refflow-app/            # GPUI 桌面端与平台层
  │       └── src/
  │           ├── main.rs         # 单实例锁、GPUI 启动与窗口生命周期
  │           ├── platform/       # Win32 置顶/迷你窗/资源管理器定位
  │           ├── media/          # 异步图像管线、磁盘缩略图缓存、有界 LRU
  │           ├── audio.rs        # 倒计时滴答 & 阶段切换提示音
  │           └── ui/             # 主题、自定义标题栏、Setup、Player、Mini、Modals
  ├── docs/
  │   └── LEGACY_SPEC.md
  ├── AGENTS.md / GOAL.md / PLAN.md / DONE.md
  └── (legacy: main.js, preload.js, index.html, package.json — M8 验收后再清理)
  ```

## 3. 极低内存与架构红线（必须严格遵守）

1. **严禁全量常驻原图**：内存中只保留当前播放帧（及最多 1 张预加载下一帧）的解码纹理；切图后立即释放旧帧 GPU/CPU 缓冲。
2. **有界缩略图缓存**：列表页缩略图必须统一缩放至 `<= 400px` 并落盘缓存（`%LOCALAPPDATA%/RefFlow/thumbs/`）；内存 LRU 缩略图缓存设置严格上限（例如 `<= 32 MB` 或 `<= 150` 张），切出管理弹窗时主动缩容。
3. **重活全进后台线程**：文件遍历、图像解码、缩略图生成、文件存在性扫描、丢失文件 BFS 重定位必须在后台线程池/异步任务执行，**绝不阻塞 GPUI 渲染主线程**。
4. **原子写入防损坏**：所有 JSON 状态保存必须走“写入临时文件 → `fs::rename` 原子替换”，防止意外断电或强退导致配置与练习统计丢失。
5. **无 Panic 的 UI 逻辑**：禁止在生产 UI 路径使用 `.unwrap()` / `.expect()` 处理用户输入、文件 IO、图片解码或外部路径；损坏或丢失的图片必须优雅降级为占位状态并提示。
6. **逻辑与视图解耦**：所有业务规则（队列生成、统计计算、脏状态判断、Backup v2 迁移）必须先在 `refflow-core` 实现并通过单元测试，再由 `refflow-app` 绑定 UI。
7. **视觉风格一致性**：保持原版 Dark Zinc 专业画师沉浸风（主背景 `#09090b`、卡片 `#18181b`、边框 `#27272a`、画布纯黑 `#000000`、主强调色 `#3b82f6`），暂停画面绝不模糊遮挡原图。

## 4. AI 标准作业流程（Workflow）

每次接手任务时，严格按以下步骤推进：

1. **领取任务**：查看 `PLAN.md` 中第一个未完成子任务，确认其前置里程碑已完成。
2. **先测试再/同步实现**：对 `refflow-core` 逻辑编写单元测试，覆盖边界情况与 `docs/LEGACY_SPEC.md` 中列出的历史 Bug 修复。
3. **强制验证（缺一不可）**：提交或声明完成前，必须在终端运行并确认通过：
   ```powershell
   cargo fmt --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
   涉及 UI 或平台行为的里程碑，必须实际运行 `cargo run` 验证窗口渲染、交互及任务管理器/内存占用。
4. **同步文档状态**：
   - 在 `PLAN.md` 勾选已完成项（`[x]`）。
   - 在 `DONE.md` 追加记录：日期、里程碑编号、核心改动摘要、实际运行的验证命令与实测结果（含内存数据时一并记录）。
   - 如发生架构决策变更（如更换 crate、调整存储结构），同步更新 `DONE.md` 的「架构决策记录」和本文件相关条目。
5. **小步提交**：每个子里程碑或独立功能块保持清晰边界，不随意修改原 Electron 代码（除非明确进入 M8 收尾阶段）。
