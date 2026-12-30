# Simage

<p align="center">
  <img src="assets/simage.png" width="96" height="96" alt="Simage Logo" />
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9pgzhrfh3ql5"><img src="https://img.shields.io/badge/Microsoft_Store-下载安装-0078D4?style=flat-square&logo=microsoftstore&logoColor=white" alt="Microsoft Store" /></a>
  <a href="https://github.com/lovebai/Simage/releases"><img src="https://img.shields.io/github/v/release/lovebai/Simage?style=flat-square&color=2563eb" alt="GitHub Release" /></a>
  <a href="https://github.com/lovebai/Simage/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/lovebai/Simage/release.yml?style=flat-square" alt="Build Status" /></a>
  <a href="https://github.com/lovebai/Simage"><img src="https://img.shields.io/badge/Rust-GPUI%200.3-orange?style=flat-square" alt="Rust + GPUI" /></a>
  <a href="https://github.com/lovebai/Simage/releases"><img src="https://img.shields.io/badge/Platform-Windows%20%7C%20macOS%20%7C%20Linux-0078d4?style=flat-square" alt="Windows, macOS & Linux" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-blue?style=flat-square" alt="GPL-3.0 License" /></a>
</p>

<p align="center">
  <a href="README.md">English</a> | <b>简体中文</b>
</p>

**Simage**（取自 **See Image**）是一款基于 **Rust + GPUI 0.3** 构建的高性能跨平台 GPU 加速看图软件，原生支持 **Windows (x64/ARM64)、macOS (ARM64/x64) 与 Linux (x64)**。开箱支持 AVIF / JPEG XL / HEIC / SVG / RAW / GIF 与 WebP 动图、EXIF/GPS/AI 绘图参数解析、轻量调色与批量转换、所见即所得多页打印预览与深浅双主题（Windows 额外保留无边框悬浮、窗口自适应与右键菜单集成）。

<p align="center">
  <img src="docs/assets/screenshot-main.png" alt="Simage 应用截图" width="100%" />
</p>

---

## 核心特性

### 图像解码与极致性能
- **全格式支持**：
  - 常规与动图：PNG、JPEG、**GIF / WebP 动图**（支持 `Space` 暂停/继续、逐帧步进与底栏帧进度）、BMP、ICO、TIFF、TGA、QOI、PNM、HDR、EXR、Farbfeld（支持 EXIF 自动旋转）
  - 矢量图：**SVG / SVGZ**（基于 `usvg` + `resvg` 高清光栅化，字体库全局缓存，自动检测透明深浅前景并切换背景衬底）
  - 新一代格式：**AVIF**（纯 Rust `zenavif` 原生内置）、**JPEG XL (`.jxl`)**（纯 Rust `jxl-oxide` 原生内置）、**HEIC / HEIF**（Windows WIC 硬件解码 + 安装包内置/一键下载 `libheif` 插件双模式）、**JXR**
  - 相机 RAW：**DNG、CR2、CR3、NEF、ARW、ORF、RW2、PEF、RAF、SRW** 等（纯 Rust `rawloader` + WIC 协同）
- **SIMD 加速与超低内存**：
  - 引入 **`fast_image_resize`（AVX2 / SSE4.1 / NEON）** 进行 SIMD 高速缩放，并为占比 90%+ 的不透明 RGB8 照片提供「先缩放 → 小图 EXIF 纠偏 → 直转 BGRA8」快速路径
  - 视口显示代理（`2560px`）+ 深度放大/裁剪/取色/保存时按需无缝升级完整原图
  - MSVC 下启用 `mimalloc` 内存分配器、单份 BGRA 像素缓冲、按字节预算管理的图片/缩略图 LRU 缓存（淘汰时主动 `cx.drop_image` 释放 GPU 纹理）及空闲工作集回收
  - 缩略图优先读取 Windows Shell 系统缓存（`IShellItemImageFactory`），配合 4 路并行由近及远加载

### 视口、窗口与交互
- **以鼠标为中心缩放与平移**：滚轮以鼠标所在像素为锚点缩放、左键拖拽平移、双击切换自适应 ↔ 100%、**缩放锁定（`L`）**
- **动图播放控制**：浏览 GIF / WebP 动图时按 `Space` 随时暂停/继续，底栏支持上一帧 / 播放暂停 / 下一帧与实时帧进度显示
- **就地重命名（`F2` / 双击底栏文件名）**：直接修改文件名并自动锁定原扩展名，同步刷新缓存与窗口标题
- **画布右键上下文菜单**：小窗口下自动双列自适应布局，无边框模式下同样顺手
- **文件夹排序切换**：支持按 **文件名 / 修改时间 / 文件大小** 及 **升序 / 降序** 切换并自动持久化
- **窗口自适应（`F9`）** & **持久化无边框模式（`F11`）**：移除系统标题栏与边框，按图片比例贴合窗口并支持拖动移动，重启后自动记住无边框状态（`Alt+Enter` 切换系统全屏）
- **窗口置顶（`Ctrl+Shift+T`）** & **设为桌面壁纸（`Ctrl+Shift+W`）**

### 编辑、批量导出、打印与元数据
- **交互式裁剪（`C`）**：框选遮罩 + 像素尺寸标尺，支持 `自由 / 1:1 / 4:3 / 16:9 / 3:2` 比例锁定，裁剪框支持整体拖动微调
- **轻量色彩调节（`E`）**：支持 **亮度、对比度、饱和度、灰度、反色** 实时预览与一键重置，完整接入保存/另存为全分辨率导出
- **安全覆盖保存（`Ctrl+S`）与另存为（`Ctrl+Shift+S`）**：采用临时文件原子写回与二次确认防误触；支持导出 PNG / JPEG / WebP / BMP / TIFF / ICO / QOI / TGA
- **批量格式转换与 SIMD 缩放（`Ctrl+Shift+B`）**：支持当前图片或文件夹全部一键批量转换（8 种格式、JPEG 75–100% 质量、百分比/限长边缩放、自定义输出目录与自动防覆盖重命名）
- **内置现代所见即所得打印预览 & 批量多页打印（`Ctrl+P`）**：
  - 自动读取系统真实打印机列表并在深浅主题弹窗内直接选择
  - 支持 **当前 / 全部 / 自选（勾选列表）** 范围与右侧实时翻页预览（`‹ 1 / N ›`）
  - 毫米级精准预览：**A4 / A3 / Letter**、**自动（逐页匹配宽高比）/ 纵向 / 横向**、**完整适合 / 填充页面**、**正常 / 窄 / 无** 页边距、**打印份数（1–99）**
  - 150 DPI 整页合成并通过 `.NET PrintDocument` 单作业多页输出（保留一键切换系统打印向导入口）
- **EXIF、GPS 地图与 AI 绘图元数据（`I`）**：
  - 展示相机、镜头、焦距、光圈、快门、ISO、拍摄时间，检测到 **EXIF GPS** 时显示坐标/海拔并支持 **一键在 OpenStreetMap 中打开**
  - 自动解析 PNG `tEXt/zTXt/iTXt`、EXIF 与 XMP 中的 **AI 绘图参数**（Stable Diffusion / Forge / ComfyUI / NovelAI / Midjourney），支持 **一键复制完整提示词**
- **实时颜色拾取器（`K`）** & **复制图片到剪贴板（`Ctrl+C`）**

### 单窗口内嵌设置中心与系统集成
- **单窗口内嵌设置弹窗（`Ctrl+,`）**（零额外系统窗口、自动适配窗口大小、防滚轮穿透）：
  - **常规设置**：中英双语、深浅主题、界面开关、**启动时自动打开上次查看的图片**、无边框模式持久化、幻灯片间隔、编解码器插件管理，以及 **配置备份 / 恢复配置 / 恢复默认设置**
  - **文件关联与右键菜单（独立管理）**：仅写当前用户 `HKCU`，无需管理员权限（同样支持命令行 `simage.exe --register` / `--unregister`）
  - **快捷键帮助**：完整快捷键一览（按 `?` 或 `F1` 直达）
  - **关于与一键静默升级**：优先通过 `releases/latest` 重定向探测新版本（绕开 GitHub API 限流），下载后强制校验 **`SHA256SUMS.txt`** 并支持 Windows 一键静默覆盖升级

---

## 快捷键一览

| 快捷键 | 功能说明 |
|---|---|
| `Ctrl+O` / `Ctrl+Shift+O` | 打开图片 / 打开文件夹（也支持直接拖入窗口） |
| `Ctrl+S` / `Ctrl+Shift+S` | 覆盖保存原图（带确认）/ 另存为 |
| `Ctrl+P` | 打开内置打印预览与批量多页打印 |
| `Ctrl+Shift+B` | 打开批量格式转换与缩放导出 |
| `Ctrl+C` / `Ctrl+Shift+C` | 复制图片到剪贴板 / 复制完整文件路径 |
| `F2` / 双击底栏文件名 | 就地重命名当前文件（自动锁定扩展名） |
| `←` / `→` / `Backspace` | 上一张 / 下一张 |
| `空格 (Space)` | 动图播放/暂停（GIF/WebP），静态图切换下一张 |
| `Home` / `End` | 第一张 / 最后一张 |
| `鼠标滚轮` / `+` / `-` | 放大 / 缩小 |
| `0` 或 `F` / `1` / `双击` | 适配窗口 / 100% 原始尺寸 / 切换 |
| `F9` / `F11` / `Alt+Enter` | 窗口自适应 / 无边框模式 / 系统全屏 |
| `Ctrl+Shift+T` / `Ctrl+Shift+W` | 窗口置顶 / 设为桌面壁纸 |
| `Esc` | 关闭当前弹窗/退出模式，普通状态下关闭软件 |
| `L` | 锁定缩放比例（切图保持） |
| `R` 或 `.` / `Ctrl+L` 或 `,` | 顺时针 / 逆时针旋转 90° |
| `H` / `V` | 水平翻转 / 垂直翻转 |
| `C` / `E` / `K` | 裁剪模式 / 色彩调节 / 颜色拾取器 |
| `B` / `G` / `I` | 透明棋盘格 / 底部缩略图画廊 / 属性与 EXIF/AI 面板 |
| `T` / `S` 或 `F12` | 切换深浅主题 / 幻灯片自动播放 |
| `Delete` / `Ctrl+E` / `F5` | 移至回收站（带确认）/ 资源管理器定位 / 刷新 |
| `Ctrl+,` / `?` 或 `F1` | 打开设置弹窗 / 快捷键帮助页 |

---

## 安装方式

### Microsoft Store（Windows 推荐）

<a href="https://apps.microsoft.com/detail/9pgzhrfh3ql5">
  <img src="https://get.microsoft.com/images/zh-cn%20dark.svg" width="200" alt="从 Microsoft Store 获取" />
</a>

前往 [Microsoft Store](https://apps.microsoft.com/detail/9pgzhrfh3ql5) 一键安装，支持 Windows 10 / 11 自动更新。

### Scoop（Windows x64 & ARM64）

本仓库已内置 Scoop Bucket（[bucket/simage.json](bucket/simage.json)），原生支持 **Windows x64** 与 **Windows ARM64** 一键安装与自动更新：

```powershell
scoop bucket add simage https://github.com/lovebai/Simage
scoop install simage/simage
```

### GitHub Releases（Windows / macOS / Linux）

前往 [GitHub Releases](https://github.com/lovebai/Simage/releases) 下载对应平台的安装包（`.exe` / `.dmg` / `.deb`）或便携压缩包（`.zip` / `.tar.gz`）。

使用 Scoop 或便携版时，如需注册 Windows 右键菜单与图片文件关联，可执行：

```powershell
simage --register
```

---

## 构建与打包

```powershell
# 开发版构建与运行
cargo +stable-x86_64-pc-windows-gnu build
.\target\debug\simage.exe

# 运行单元测试
cargo +stable-x86_64-pc-windows-gnu test

# 一键编译 Release 正式版并打包便携 ZIP
.\packaging\build_release.ps1
```

## 自动发布 (GitHub Actions)

推送版本标签即可自动触发 [.github/workflows/release.yml](.github/workflows/release.yml) 在三端矩阵（**Windows x64 & ARM64**、**macOS Apple Silicon & Intel**、**Linux x64**）上并行编译安装包（`.exe` / `.dmg` / `.deb`）、便携包（`.zip` / `.tar.gz`）与 `SHA256SUMS.txt`，发布到 GitHub Releases 并自动更新 `bucket/simage.json`：

```bash
git tag v0.4.0
git push origin v0.4.0
```

> 本地未安装完整 Windows SDK 时，项目已通过 [.cargo/config.toml](.cargo/config.toml) 与 [tools/fxc_shim.rs](tools/fxc_shim.rs) 自动调用系统内置 `d3dcompiler_47.dll` 编译 GPUI D3D11 着色器。

---

## 开源协议

本项目基于 [GNU General Public License v3.0 (GPL-3.0)](LICENSE) 开源。
