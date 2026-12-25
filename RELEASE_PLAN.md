# RELEASE_PLAN.md — RefFlow 版本发布标准作业手册（AI / 人工通用 SOP）

> **给未来 AI 代理的指令**：当用户要求「发新版」「打包发布」「更新 GitHub Release」时，请严格按本文件自上而下依次执行每一步，**跳过任何质量门禁均视为未完成**。

---

## 0. 仓库与环境基线

- **GitHub 仓库**：`https://github.com/yuebai777/RefFlow.git`（默认主分支：`main`）
- **发布工具链**：
  - Rust (`cargo` / `rustc` 1.101+，MSVC `x86_64-pc-windows-msvc`)
  - PowerShell (`pwsh`)
  - GitHub CLI (`gh`，已登录 `yuebai777`，具备 `repo` 权限)
  - Inno Setup 6（本机已安装于 `%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe`）
- **版本号规则（SemVer）**：
  - 修订版 `v2.0.x`：Bug 修复、体验微调、文案/样式修正
  - 次版本 `v2.x.0`：新增功能（不破坏现有数据与 Backup v2 兼容）
  - 主版本 `v3.0.0`：架构或持久化格式重大变更

---

## 1. 确认并同步版本号（4 处必查）

设本次目标版本为 `X.Y.Z`（Tag 为 `vX.Y.Z`），先统一更新以下 4 处：

1. **[Cargo.toml](Cargo.toml)**：
   - `[workspace.package]` 下的 `version = "X.Y.Z"`
2. **[installer/RefFlow.iss](installer/RefFlow.iss)**：
   - `#define MyAppVersion "X.Y.Z"`
   - `OutputBaseFilename=RefFlow-vX.Y.Z-win-x64-Setup`
   - `VersionInfoVersion=X.Y.Z.0`
3. **[scripts/package-release.ps1](scripts/package-release.ps1)**：
   - `$Version = 'X.Y.Z'`
4. **[RELEASE.md](RELEASE.md)**：
   - 更新标题、变更亮点、Bug 修复、新增快捷键与安装包文件名/体积说明。

> 如本次改动影响用户使用方式或默认参数，顺手同步 [README.md](README.md)、[PLAN.md](PLAN.md) 与 [DONE.md](DONE.md)。

---

## 2. 代码质量门禁（缺一不可）

在项目根目录执行，必须 **0 diff / 0 warnings / 0 failed**：

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## 3. 一键构建 Release 与生成三件套分发包

执行打包脚本（会自动编译 `cargo build --release`、生成便携版、调用 Inno Setup 6 编译安装程序）：

```powershell
pwsh -File scripts/package-release.ps1
```

> 若刚刚已经跑过 `cargo build --release` 且代码无新改动，可加 `-SkipBuild` 跳过重编。

**检查 `release/` 目录下三份产物均已生成且体积正常**：
- `release\RefFlow-vX.Y.Z-win-x64-Setup.exe`（标准 Windows 安装程序，约 5–7 MB）
- `release\RefFlow-vX.Y.Z-win-x64-portable.zip`（绿色免安装便携压缩包，含 `RefFlow.exe` + `使用说明.txt`，约 5–7 MB）
- `release\RefFlow.exe`（单文件双击即用版，约 13–15 MB）

---

## 4. 实机冒烟校验

打包完成后，快速启动一次新生成的 `target\release\refflow.exe`（或 `release\RefFlow.exe`）核验：
1. 窗口正常打开，主界面布局完整无白边、无裁切。
2. 单实例互斥生效（双开不会出现两个主窗口）。
3. 正常关闭（`WM_CLOSE` / 点 `×`）退出码为 `0`，且 `%APPDATA%\RefFlow\window-state.json` 正常落盘。
4. 如有涉及本次核心改动的功能（如播放器、主题、音效、弹窗、导入导出），做对应功能回归确认。

---

## 5. Git 安全审查与提交推送

1. 检查工作区，确认 **没有** 把 `target/`、`release/`、`.vs/`、`.codegraph/`、`.omo/` 或临时文件带入提交：
   ```powershell
   git status --short
   ```
2. 暂存、提交并推送至 `origin main`：
   ```powershell
   git add -A
   git commit -m "release: RefFlow vX.Y.Z"
   git push origin main
   ```

---

## 6. 发布 GitHub Release

1. 确认 `gh` 登录态有效：
   ```powershell
   gh auth status
   ```
2. 创建 Tag `vX.Y.Z`、发布 Release 并上传三件套资产：
   ```powershell
   gh release create vX.Y.Z `
     "release\RefFlow-vX.Y.Z-win-x64-Setup.exe" `
     "release\RefFlow-vX.Y.Z-win-x64-portable.zip" `
     "release\RefFlow.exe" `
     --title "RefFlow vX.Y.Z" `
     --notes-file "RELEASE.md" `
     --latest
   ```
3. 校验线上 Release 资产列表完整无缺漏：
   ```powershell
   gh release view vX.Y.Z --json url,tagName,assets --jq '{url: .url, tag: .tagName, assets: [.assets[] | "\(.name) (\(.size) bytes)"]}'
   ```

---

## 7. 常用补救与维护命令

### 7.1 向已发布的 Release 补传或覆盖某个安装包
```powershell
gh release upload vX.Y.Z "release\RefFlow-vX.Y.Z-win-x64-Setup.exe" --clobber
```

### 7.2 仅更新已发布 Release 的说明文案
```powershell
gh release edit vX.Y.Z --notes-file "RELEASE.md"
```

### 7.3 常见问题排查
- **提示找不到 `ISCC.exe`**：确认 Inno Setup 6 已安装于 `%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe` 或 `C:\Program Files (x86)\Inno Setup 6\ISCC.exe`；若未安装，执行 `winget install --id JRSoftware.InnoSetup -e`。
- **`gh` 未登录 / 权限不足**：执行 `gh auth login` 完成授权。
- **远端已存在同名 Tag**：不要随意强制覆盖正式发布 Tag；如确属未公开草稿或刚发错包，优先递增小版本号（如 `v2.0.1`），或经用户明确确认后再删旧 Release/Tag 重建。
- **他人电脑提示缺少 `VCRUNTIME140.dll`**：提示安装微软官方 Visual C++ 2015–2022 Redistributable (x64) 即可。

---

## 8. 历史发布速查

| 版本 | 日期 | 主要内容 | 产物 |
|---|---|---|---|
| `v2.0.0` | 2026-12-25 | Rust + GPUI 原生彻底重构、独立双窗口、三套窗口记忆、一屏零滚动驾驶舱、日/夜/跟随系统主题、倒计时重音铃声、Electron LevelDB 自动迁移、修复 11 项旧版缺陷 | `Setup.exe` (5.87 MB) / `portable.zip` (5.70 MB) / `RefFlow.exe` (13.43 MB) |
