# RefFlow 原 Electron 版（v1.2.0）完整规格说明书

> 本文档完整蒸馏自原项目 `index.html`（4,220 行）、`main.js`（330 行）与 `preload.js`（21 行），供 Rust + GPUI 重构阶段直接查表对照，无需反复通读原单文件代码。

---

## 1. 持久化数据与 Backup v2 Schema

### 1.1 原版存储键（9 项 `localStorage` + 1 个窗口状态 JSON）

| 键名 | 类型 | 保存策略 |
|---|---|---|
| `refFlow_library_v2` | `StoredLibraryItem[]` | 仅未激活预设时防抖 300ms 自动保存（仅保存含 `path` 项） |
| `refFlow_settings_v2` | `Settings` | 仅未激活预设时自动保存 |
| `refFlow_classStages_v2` | `ClassStage[]` | 仅未激活预设时自动保存（`stageFiles` 仅存含 `path` 项） |
| `refFlow_practiceStats_v2` | `Record<FileId, PracticeStat>` | 变更即持久化 |
| `refFlow_dailyLog_v2` | `Record<YYYY-MM-DD, DailyLogEntry>` | 本地时区日期，变更即持久化 |
| `refFlow_drawnHistory` | `FileId[]` | 全局已画集合；非独立历史预设时同步更新 |
| `refFlow_historyPaths` | `Record<FileId, string>` | 映射 `FileId -> 原始文件路径`，用于「完整记录」预览已移出库的图片 |
| `refFlow_presets` | `StoredPreset[]` | 变更即持久化 |
| `refFlow_lastActivePresetId` | `string` | 加载预设时写入，退出预设时移除 |
| `refflow-window-state.json` | `WindowState` | 窗口 `{ x, y, width, height, isMaximized, isAlwaysOnTop }`（迷你模式不覆写） |

### 1.2 文件唯一标识（`FileId`）与旧 ID 迁移
计算优先级：
1. 已有 `file.id`
2. `rel:${normalizePath(relativePath)}`
3. `path:${normalizePath(path)}`（`\` → `/`，合并重复 `/`）
4. `${name}-${size}-${lastModified}`

旧版兼容迁移：加载 `drawnHistory` 或预设 `localHistory` 时，若旧 ID 匹配 `${name}-${size}`、`${name}-0` 或 `${name}`，且库中存在对应文件，则自动替换为 `path:${normalizePath(path)}`。

### 1.3 核心数据结构

```json
// Settings 默认值
{
  "duration": 60,
  "isClassMode": false,
  "grayscale": false,
  "flipHorizontal": false,
  "randomFlip": false,
  "fitMode": "contain",          // "contain" | "cover"
  "count": 0,                    // 0 = 全库跑一轮, 1..999 = 固定张数
  "enableStageAlert": true,
  "autoContinue": true,
  "breakDuration": 5,            // 1..60 秒
  "playbackOrder": "random",     // "random" | "ordered"
  "preferUndrawn": false,
  "soundEnabled": true
}
```

```json
// ClassStage 默认 3 阶段
[
  { "duration": 30,  "count": 5, "stageFiles": [], "folderName": null },
  { "duration": 60,  "count": 5, "stageFiles": [], "folderName": null },
  { "duration": 300, "count": 2, "stageFiles": [], "folderName": null }
]
```

```json
// PracticeStat (per FileId)
{ "times": 1, "lastDrawn": 1700000000000, "rating": 0, "note": "" }

// DailyLogEntry (per YYYY-MM-DD)
{ "count": 12, "seconds": 945 }

// StoredPreset
{
  "id": "1700000000000",
  "name": "Gesture Warmup",
  "settings": { "...": "..." },
  "classStages": [],
  "useGlobalHistory": true,
  "localHistory": [],
  "savedPaths": [
    { "path": "...", "relativePath": null, "folder": "poses", "size": 0, "lastModified": 0, "id": "path:..." }
  ]
}
```

```json
// Backup Export/Import v2 (RefFlow-backup-YYYY-MM-DD.json)
{
  "version": 2,
  "exportedAt": "2026-12-25T04:00:00.000Z",
  "library": [],
  "settings": {},
  "classStages": [],
  "drawnHistory": [],
  "historyPaths": {},
  "practiceStats": {},
  "dailyLog": {},
  "presets": []
}
```

---

## 2. 视觉设计与界面结构

### 2.1 Dark Zinc 配色体系
- 主应用背景：`#09090b`（`zinc-950`）；播放画布与迷你窗背景：`#000000`
- 卡片 / 弹窗背景：`#18181b`（`zinc-900`），边框：`#27272a`（`zinc-800`）
- 交互控件 / 悬停：`#27272a` / `#3f3f46`
- 语义强调色：
  - 主色 / CTA：`#3b82f6` → `#4f46e5`（Blue → Indigo）
  - 预设：Purple；已画 / 统计 / 确认：Green；丢失 / 未保存：Amber；危险 / 倒计时 ≤10%：Red；警告 / PAUSED / 星级：Yellow / Orange
- 字体：Windows 无衬线系统字体；计时器、张数、比例使用等宽字体（monospace）。

### 2.2 四大顶层状态与自定义标题栏
- **自定义标题栏（`40px`）**：无标题文字，全宽可拖拽，右侧依次为 `Pin(置顶)` | 分隔线 | `最小化` | `最大化` | `关闭`。
  - 在 `setup` / `finished` 状态常驻显示。
  - 在 `playing` / `paused` / `stageBreak` 状态自动隐藏；鼠标进入顶部 `60px` **立即出现**，离开 `1000ms` 后平滑隐藏。
- **状态 1：`setup`（配置主屏）**：顶部标题 + 12 栏网格（左 4 栏：素材库导入卡片/统计入口/丢失入口、已画记录卡片、当前预设卡片；右 8 栏：播放设置卡片、显示选项卡片、预览队列、开始练习 CTA）。
- **状态 2：`playing` / `paused` / `stageBreak`（全屏播放器）**：
  - 顶部 HUD：倒计时胶囊、`-15`/`+15` 按钮（非 `∞` 时）、`PAUSED` 徽标、进度条；右上角迷你模式切换 + `当前/总数`。
  - 底部悬停控制栏：停止(`X`)、上一张、暂停/继续、下一张(记已画)、`SKIP`(不记已画)。
  - `stageBreak` 阶段休息覆盖层：背景模糊变暗、铃铛图标、`阶段 X 完成`、自动倒计时或手动继续按钮。
  - 浮动缩放栏（右下角，仅 `zoom > 1` 显示）：`+`、`−`、`1:1`。
- **状态 3：`finished`（结算页）**：完成张数、实际用时、计划用时、课堂模式分阶段完成度、返回主菜单。
- **迷你悬浮模式（Mini Mode）**：切换为 `440×330` 固定置顶小窗（贴右下角，保留原窗口位置/大小/置顶状态待退出还原）；顶部 36px 精简栏 + 中央可缩放平移画布 + 底部 44px 控制栏。

### 2.3 弹窗清单
1. **全局素材库管理**：平铺/文件夹视图、面包屑、多选（单/Ctrl/Shift）、多选拖拽排序、批量标记已画/删除、卡片预览/打开文件夹/移除/已画切换。
2. **课堂阶段编辑器**：增删阶段、时长/张数/专属素材管理、预计总时长。
3. **阶段专属素材管理 & 素材选择器**：为指定阶段导入新图或从全局库挑选/移除。
4. **队列预览与调整**：同阶段内拖拽调序、移除、手动加图、自动补全、重新生成、一键去除已画。
5. **预设管理**：新建预设（全局/独立历史）、加载、退出、删除、恢复默认设置。
6. **已画历史管理**：「仅当前库」与「完整记录」切换、批量取消标记、清空全部记录。
7. **练习统计**：4 项 KPI（累计张次、累计时长、连续打卡、库完成率）、文件夹完成度条、单图记录列表（1–5 星评分 + 备注）、JSON 备份导出/导入。
8. **丢失文件管理**：列表、单条/全部移除、选新根目录批量重定位。
9. **全屏灯箱预览（Lightbox）**：`0.1x–20x` 滚轮缩放 + 拖拽平移 + 百分比显示。
10. **未保存预设修改确认弹窗**：保存并继续 / 丢弃修改 / 取消。
11. **已画冲突确认弹窗**（原版漏渲染，重构必补）：包含已画继续 / 排除已画开始 / 取消。

---

## 3. 核心交互、音频与平台接口映射

### 3.1 图像、缩放、翻转与滤镜
- 支持格式：`jpg, jpeg, png, gif, webp, bmp, avif, svg, tif, tiff`。
- 播放缩放：`0.2x–12x`（滚轮步进 `0.9`/`1.1`，按钮 `×1.25`/`×0.8`）；`scale > 1.01` 时左键拖拽平移；双击复位，切图自动复位。
- 智能翻转：`effectiveFlip = flipHorizontal XOR currentRandomFlip`（开启随机翻转时每张图 50% 概率反转）。
- 右键菜单（播放/暂停时）：`预览大图`、`打开文件夹`、`复制图片`（原尺寸写入剪贴板）、`替换图片`（同源随机抽一张非当前图替换当前槽位）。

### 3.2 计时器与音效
- 计时器以单调时钟为准，避免休眠漂移；`duration >= 999999` 视为无限 `∞`。
- 颜色预警：`>50%` 白、`≤50%` 黄、`≤25%` 橙、`≤10% || ≤5s` 红（`≤10%` 脉冲）；在 `50%/25%/10%` 整数秒触发缩放弹出动效。
- 有效练习时长：仅累计 `playing` 态活跃时间，排除 `paused` 与 `stageBreak`，并在停止/完成/关闭前刷新落盘到 `dailyLog[today].seconds`。
- 合成音效（`soundEnabled` 开关）：
  - 倒计时 `4, 3, 2, 1` 秒：800Hz 正弦波短滴答（~0.1s 衰减）。
  - 进入 `stageBreak`：523.25Hz (C5) → 1046.5Hz (C6) 柔和滑音提示（~0.8s 衰减）。

### 3.3 Electron IPC → Rust / Windows 原生映射

| 原 Electron IPC / 机制 | Rust + GPUI 目标实现 |
|---|---|
| `requestSingleInstanceLock` | Win32 `CreateMutexW` + 查找并激活已有窗口 |
| `refflow://` 自定义本地协议 | 直接本地文件异步解码 + GPU 纹理，零 HTTP/协议栈开销 |
| IndexedDB 400px 缩略图缓存 | `%LOCALAPPDATA%/RefFlow/thumbs/` 磁盘缓存 + 内存有界 LRU |
| `window-min / max / close / force-close` | GPUI `Window` 控制 + 关闭拦截回调 |
| `window-top` (`setAlwaysOnTop`) | Win32 `SetWindowPos(HWND_TOPMOST / HWND_NOTOPMOST)` |
| `window-mode` (`mini` / `normal`) | 保存/还原窗口边界与置顶态，切至工作区右下角 `440×330` 固定顶置窗 |
| `files:check` / `files:relink` | 后台线程池 `fs::metadata` + 单次 BFS（深度 ≤ 5）文件名索引 |
| `files:choose-directory` | `rfd::AsyncFileDialog::pick_folder()` |
| `show-item-in-folder` | Windows `explorer.exe /select,"<path>"` |

---

## 4. 快捷键规范

- **原版已有（必保留）**：
  - `stageBreak`：`Space` / `Enter` / `ArrowRight` → 进入下一阶段
  - `playing` / `paused`：`Space` 暂停/继续、`ArrowRight` 下一张（记已画）、`ArrowLeft` 上一张（重置计时器并播放）
- **重构增强建议（不冲突）**：
  - `S` 跳过不记已画、`G` 切换黑白、`H` 切换水平翻转、`M` 切换迷你模式、`R` 复位缩放平移、`[`/`]` 对应 `-15s`/`+15s`、`Esc` 关闭当前弹窗/灯箱。

---

## 5. 原版已知缺陷（重构必修清单）

1. **`showConflictModal` 未渲染**：队列含已画图片时点击「开始练习」无弹窗导致流程卡死 → **必补完整冲突弹窗**。
2. **阶段时长单位标签错误**：课堂阶段输入框旁显示 `sec`/`min` 与实际秒数不匹配 → **统一清晰单位展示**。
3. **固定张数 `0` 文案歧义**：标签写 `0 = 无限` 但逻辑为跑完一轮全库，且 `999999` 无限时长无快捷按钮 → **明确区分「全部（一轮）」与单张无限计时入口**。
4. **阶段素材选择器平铺视图缺少移除按钮** → **平铺与文件夹视图行为对齐**。
5. **暂停时按 `ArrowLeft` 未恢复有效练习计时器** → **统一切图状态机，恢复计时**。
6. **结算页重复统计耗时**：`flushSessionElapsed()` 清零后再次读取导致 `Duration` 与 `实际用时` 重复 → **拆分并准确展示本次实际用时 vs 计划用时**。
7. **新建独立历史预设后未立即更新活跃预设 ID 与当前已画视图** → **创建即切换并正确初始化独立历史**。
8. **主界面拖拽文件夹不能递归扫描子目录** → **原生 Drop 支持文件与文件夹混合递归导入**。
9. **脏状态快照仅比对 `stageFiles.length`**，未比对具体文件 ID → **改为完整文件 ID 序列比对**。
10. **历史管理器与全局库共享 `selectedIndices`** → **弹窗各自维护独立选择态**。
11. **迷你模式写死 `object-contain` 忽略 `settings.fitMode`** → **尊重用户 `fitMode` 设置**。
