# RefFlow 🎨

**RefFlow** (Local Reference Trainer) is a professional, offline-first gesture drawing and reference training tool tailored for artists.

> RefFlow 是一款专为艺术家打造的动态速写与临摹训练图片播放工具，专注于绘画练习，无需联网，完全本地化。

## ⚡ v2.0 (Rust + GPUI) Upgrade (v2.0 重构升级)

RefFlow v2.0 has been rebuilt from scratch with **Rust + GPUI** (native Windows DirectX GPU rendering), replacing the legacy Electron runtime:

> RefFlow v2.0 已基于 **Rust + GPUI**（Windows 原生 DirectX GPU 渲染）彻底重构，替代旧版 Electron 运行时：

* **Ultra-Low Memory & Fast Cold Start (极低内存与快速冷启动)**:
    * Native GPU-accelerated UI with bounded thumbnail caching and background decoding for lightweight, responsive sessions.
    * 原生 GPU 加速界面，配合有界缩略图缓存与后台线程解码，内存占用极低、冷启动更快。
* **100% Backup v2 Compatible (完全兼容旧版备份)**:
    * Seamlessly imports and exports Electron v1.2.0 `RefFlow-backup-*.json` (Backup v2) files, preserving library paths, presets, ratings, notes, and practice stats.
    * 完全兼容 Electron v1.2.0 的 `RefFlow-backup-*.json`（Backup v2）备份格式，无缝迁移素材库路径、预设、评分备注与练习统计。
* **Legacy Bug Fixes (已修复旧版已知问题)**:
    * Rendered the previously missing **drawn-conflict modal** before starting a session.
    * 补全并渲染练习前“已画素材冲突确认弹窗”。
    * Fixed **class-stage duration units** so stage durations display and compute accurately.
    * 修复课堂模式阶段时长单位显示与换算问题。
    * Standardized **`0 = 全部（一轮）`** count semantics and added the **`∞` infinite timer** shortcut.
    * 规范 `0 = 全部（一轮）` 张数语义，并新增 `∞` 无限计时快捷按钮。
    * Aligned **flat vs. folder stage file removal** behavior across class-stage views.
    * 统一课堂模式平铺与文件夹视图下的阶段素材移除行为。
    * Fixed **`ArrowLeft` timer resume** behavior when stepping back to the previous image.
    * 修复按 `ArrowLeft` 回看上一张时计时器恢复异常。
    * Fixed **finished summary elapsed time** accuracy.
    * 修复结束结算页有效练习耗时统计偏差。
    * Fixed **preset creation activation** and included full **`stageFiles` dirty-state check**.
    * 修复新建预设后未自动激活，以及脏状态检测完整纳入 `stageFiles`。
    * Added **recursive OS folder drag-and-drop** import.
    * 支持从系统资源管理器递归拖拽导入文件夹。
    * Isolated **history vs. library selection** state.
    * 隔离历史记录与素材库的选中状态，避免互相串扰。
    * Applied **`fitMode`** consistently in mini mode.
    * 修复迷你模式未遵循当前 `fitMode` 画面适配设置。
* **Build & Run from Source (源码构建与运行)**:
    ```powershell
    cargo run --release      # Run release build (直接运行 Release 版)
    cargo build --release    # Build target\release\refflow.exe (构建 Release 可执行文件)
    cargo test --workspace   # Run all workspace tests (运行工作区全部测试)
    ```

## ✨ Features (功能特性)

### ⏱️ Practice Mode (练习模式)
* **Customizable Timer (自定义计时)**:
    * Supports **"Class Mode"** (customizable stages, e.g., 10 images for 5 mins, then 20 images for 10 mins) or **"Fixed Duration"** mode.
    * 支持“课堂模式”（自由添加自定义阶段，如：五分钟x10张、十分钟x20张……）或“固定时长”模式。
* **Smart Queue (智能随机)**:

    * Random mode now avoids repeats until the whole pool is used, and can prioritize images you haven't drawn yet.

    * 随机模式会尽量用完一轮再重复，并可优先播放未画图片。

* **Smart Flip (智能翻转)**:
    * Random horizontal flipping to train observation and break muscle memory.
    * 随机水平翻转图片，打破惯性思维，训练观察力。
* **Value Study (黑白滤镜)**:
    * One-click Grayscale mode for value study.
    * 一键黑白模式，帮助专注于明暗与素描关系。

### 🖥️ Immersive Experience (沉浸体验)
* **Always on Top (窗口置顶)**:
    * Pin the window to keep your reference visible over painting software.
    * 支持窗口置顶（图钉），确保参考图始终位于绘画软件上方。
* **Distraction Free (沉浸视觉)**:
    * Auto-hiding title bar and clear pause screen (no blur/overlay) for better detailing.
    * 标题栏自动隐藏，暂停时不模糊画面，最大化屏幕利用率，方便定格临摹。

* **Zoom, Pan & Mini Mode (缩放平移与迷你模式)**:

    * Zoom and pan the reference while practicing, or switch to a compact always-on-top mini player.

    * 练习中可缩放/平移画面，也可一键切换为始终置顶的迷你悬浮窗。

### 📈 Practice Stats (练习统计)

* **Statistics & Streak (统计与连续打卡)**:

    * Track total drawings, practice duration, daily streak and per-folder completion.

    * 记录累计练习张次、练习时长、连续练习天数以及每个文件夹的完成度。

* **Ratings & Notes (评分与备注)**:

    * Rate each reference from 1-5 stars and add notes, so you know what to revisit.

    * 可为每张参考图打 1-5 星评分并添加备注。

* **Backup / Restore (数据备份与恢复)**:

    * Export and import all practice data as a JSON backup file.

    * 支持将练习数据、预设和素材库路径一键导出 / 导入 JSON 备份。

### 📂 Management & Workflow (管理与工作流)

* **Auto-Save Library (素材库自动保存)**:

    * The library, settings and class stages are now restored automatically on startup.

    * 素材库、设置和课程阶段会自动保存，下次启动自动恢复。

* **Missing File Recovery (丢失文件修复)**:

    * RefFlow detects missing/moved files and can relink them by choosing a new root folder.

    * 自动检测被移动或删除的图片，并可选择新根目录批量重新定位。

* **Progress Tracking (进度标记)**:
    * Mark images as **"Drawn"**. Visual indicators in the list show your progress, and alerts prevent repeating the same image.
    * 支持标记图片为“已画”，在列表中直观显示。练习前会自动检测并提示是否包含已画素材。
* **Library Management (素材库管理)**:
    * Delete unwanted images or remove folders directly within the app.
    * 支持在软件内直接删除不满意的图片或移除文件夹。
* **Presets & Memory (预设与记忆)**:
    * Auto-saves library and settings. Create **"Presets"** to switch between different practice configurations instantly.
    * 自动记忆素材库与设置状态。支持保存“预设”，一键切换不同的练习方案（如“每日速写”或“色彩练习”）。
* **Offline First (离线优先)**:
    * Works completely without an internet connection.
    * 无需联网，随时随地开启练习。

## 🚀 How to Use (使用指南)

1.  **Download (下载)**: Download the latest installer from [Releases](https://github.com/yuebai777/RefFlow/releases).
      * 从 Releases 页面下载最新安装包。
2.  **Install (安装)**: Install and run RefFlow.
      * 安装并运行 RefFlow。
3.  **Import (导入)**: Drag & Drop your reference folder or images into the app.
      * 直接将图片文件夹或单张图片拖拽到应用窗口中。
4.  **Configure (配置)**: Select a Preset or set up your timer and preferences.
      * 选择一个预设，或手动设置倒计时与偏好。
5.  **Start (开始)**: Start drawing! Use the "Pin" button to keep it on top.
      * 开始绘画！使用“图钉”按钮将窗口固定在最前。



## 📝 Note from the Author (作者的话)

To be honest, **I don't know how to code at all**. 🤯 This entire project was written by AI (Artificial Intelligence) based on my ideas and prompts.

> 说实话，**我完全不懂编程**。 这个项目的所有代码，都是我通过 AI 辅助生成的。

As an artist, I built this tool simply because I wanted a better way to practice. If you encounter any bugs or strange code logic, please be understanding!

> 作为一个画画的人，我制作这个工具的初衷仅仅是想拥有更好的练习体验。如果你发现了 Bug 或者奇怪的代码逻辑，还请多多包涵！