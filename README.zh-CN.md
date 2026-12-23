# Simage

<p align="center">
  <img src="assets/simage.png" width="96" height="96" alt="Simage Logo" />
</p>

<p align="center">
  <a href="https://github.com/lovebai/Simage/releases"><img src="https://img.shields.io/github/v/release/lovebai/Simage?style=flat-square&color=2563eb" alt="GitHub Release" /></a>
  <a href="https://github.com/lovebai/Simage/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/lovebai/Simage/release.yml?style=flat-square" alt="Build Status" /></a>
  <a href="https://github.com/lovebai/Simage"><img src="https://img.shields.io/badge/Rust-GPUI%200.3-orange?style=flat-square" alt="Rust + GPUI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MITNC--1.0-green?style=flat-square" alt="MITNC-1.0 License" /></a>
</p>

<p align="center">
  <a href="README.md">English</a> | <b>简体中文</b>
</p>

基于 **Rust + GPUI 0.3** 构建的高性能 GPU 加速看图软件，支持多格式解码、中英双语、窗口自适应、真无边框模式、裁剪导出、EXIF 拍摄信息与实时取色，开箱即用。

---

## 核心特性

### 图像解码与性能
- **全格式支持**：
  - 常规与动图：PNG、JPEG、GIF（动态帧播放）、WebP、BMP、ICO、TIFF、TGA、QOI、PNM、HDR、EXR、Farbfeld（支持 EXIF 自动旋转）
  - 矢量图：**SVG / SVGZ**（基于 `usvg` + `resvg` 高清光栅化，字体库全局缓存）
  - 新一代格式：**AVIF / HEIC / HEIF / JXR**（优先调用 Windows 原生 WIC 解码器，兼容 `magick` / `ffmpeg` 回退）
  - 相机 RAW：**DNG、CR2、CR3、NEF、ARW、ORF、RW2、PEF、RAF、SRW** 等（纯 Rust `rawloader` + WIC 协同）
- **低内存与极速切图**：
  - 异步后台解码 + 相邻图片并行预加载 + 资源管理器风格自然排序
  - 缩略图优先读取 Windows Shell 系统缓存（`IShellItemImageFactory`），配合 4 路并行由近及远加载，秒开底部缩略图
  - 单份 BGRA 像素缓冲（零冗余拷贝、零拷贝取色）
  - 按字节预算管理的 6 槽 / 256 MB 主图 LRU + 64 槽缩略图 LRU，淘汰时主动调用 `cx.drop_image` 释放 GPU 纹理

### 视口、窗口与交互
- **以鼠标为中心缩放与平移**：滚轮以鼠标所在像素为锚点缩放、左键拖拽平移、双击切换自适应 ↔ 100%、**缩放锁定（`L`）**
- **画布右键上下文菜单**：支持在画布任意位置右键呼出快捷菜单（复制图片、复制路径、另存为、设为桌面壁纸、适配/100%/窗体适配、旋转、裁剪、取色、无边框、置顶、排序、设置、定位、删除），在无边框模式下同样顺手
- **文件夹排序切换**：支持按 **文件名 / 修改时间 / 文件大小** 及 **升序 / 降序** 切换并自动持久化
- **窗口自适应（`F9`）**：窗口自动缩放并居中贴合当前图片比例，开启后切图自动重新适配
- **自适应无边框模式（`F11` / `F10`）**：移除系统标题栏与边框并隐藏全部控件，按图片比例贴合窗口；支持左键按住图片直接拖动窗口，切图自动适配尺寸，`Esc` / `F11` 退出（`Alt+Enter` 切换系统全屏）
- **窗口置顶（`Ctrl+Shift+T`）**：支持置顶固定在所有窗口之上
- **设为桌面壁纸（`Ctrl+Shift+W`）**：一键将当前图片（支持全格式及旋转/裁剪后结果）设为 Windows 桌面壁纸

### 独立设置窗口与系统集成
- **独立设置窗口（`Ctrl+,`）**：
  - **基础设置**：实时切换中英双语、深浅主题（双窗口同步 DWM 标题栏）、顶部工具栏/底部画廊/棋盘格/置顶/缩放锁定开关及幻灯片切换间隔
  - **文件关联与右键菜单（独立管理）**：支持按图片格式自由勾选并单独应用/移除文件关联、快速打开 Windows「默认应用」设置；支持独立注册/移除 Windows 资源管理器右键菜单（`Open with Simage`），无需管理员权限（同样支持命令行 `simage.exe --register` / `--unregister`）
  - **快捷键帮助**：完整快捷键一览（按 `?` 或 `F1` 可直达此页）
  - **关于与更新**：内置 GitHub Releases 在线检查更新与开源项目地址快捷访问/复制
- **内嵌多分辨率图标**：Windows 软件图标（`16px ~ 256px`），任务栏、标题栏与 `.exe` 文件图标一致

### 编辑、取色、EXIF 与界面体验
- **复制图片到剪贴板（`Ctrl+C`）**：直接将当前（含旋转/裁剪后的）位图写入 Windows 剪贴板，可直接粘贴至微信、QQ、飞书、文档与绘图软件
- **EXIF 拍摄元数据展示**：在右侧属性面板自动解析展示相机型号、镜头、焦距、光圈、快门、ISO 与拍摄时间
- **交互式裁剪（`C`）与另存为（`Ctrl+S`）**：框选遮罩 + 像素尺寸标尺，支持 `自由 / 1:1 / 4:3 / 16:9 / 3:2` 比例锁定，支持导出为 PNG / JPEG / WebP / BMP / TIFF / ICO / QOI
- **实时颜色拾取器（`K`）**：悬停实时查看 `(X, Y)`、色块、HEX、RGB/RGBA、HSL，点击图片一键复制 HEX
- **矢量图标与悬停提示**：全套内嵌 SVG 矢量工具栏图标，鼠标悬停显示中/英双语功能名称与快捷键提示
- **安全删除提示**：按 `Delete` 或点击删除按钮弹出二次确认弹窗，确认后移至系统回收站
- **中英双语 & 深浅主题**：一键切换简体中文 / English（`中 / EN`）与深浅主题（`T`），Windows 原生标题栏通过 DWM 同步明暗模式
- **配置持久化**：自动保存偏好设置、自定义关联格式与窗口尺寸至 `%APPDATA%\Simage\config.json`

---

## 快捷键一览

| 快捷键 | 功能说明 |
|---|---|
| `Ctrl+O` / `Ctrl+Shift+O` | 打开图片 / 打开文件夹（也支持直接拖入窗口） |
| `Ctrl+C` / `Ctrl+Shift+C` | 复制图片到剪贴板 / 复制完整文件路径 |
| `Ctrl+S` | 另存为（支持 PNG / JPG / WebP / BMP / TIFF / ICO / QOI） |
| `←` / `→` / `空格` / `Backspace` | 上一张 / 下一张 |
| `Home` / `End` | 第一张 / 最后一张 |
| `鼠标滚轮` / `+` / `-` | 放大 / 缩小 |
| `0` 或 `F` / `1` / `双击` | 适配窗口 / 100% 原始尺寸 / 切换 |
| `F9` | 窗口自适应图片尺寸（开关） |
| `F11` / `F10` / `Alt+Enter` | 自适应无边框模式 / 切换无边框适配 / 系统全屏 |
| `Ctrl+Shift+T` | 窗口置顶开关 |
| `Ctrl+Shift+W` | 将当前图片设为桌面壁纸（支持全格式及旋转/裁剪后设置） |
| `Esc` | 关闭浮层/退出模式，普通状态下关闭窗口 |
| `L` | 锁定缩放比例（切图保持） |
| `R` 或 `.` / `Ctrl+L` 或 `,` | 顺时针 / 逆时针旋转 90° |
| `H` / `V` | 水平翻转 / 垂直翻转 |
| `C` / `K` | 裁剪模式 / 颜色拾取器 |
| `B` / `G` / `I` | 透明棋盘格 / 底部缩略图画廊 / 右侧属性面板 |
| `T` / `S` 或 `F12` | 切换深浅主题 / 幻灯片自动播放 |
| `Delete` / `Ctrl+E` / `F5` | 移至回收站（带确认）/ 资源管理器定位 / 刷新 |
| `Ctrl+,` | 打开独立设置窗口 |
| `?` 或 `F1` | 打开设置窗口并跳转至快捷键帮助页 |

---

## 安装 (Scoop)

本仓库已内置 Scoop Bucket（[bucket/simage.json](bucket/simage.json)），可通过 Scoop 一键安装与自动更新：

```powershell
scoop bucket add simage https://github.com/lovebai/Simage
scoop install simage/simage
```

安装完成后，如需注册 Windows 右键菜单与图片文件关联，可执行：

```powershell
simage --register
```

---

## 构建与打包

```powershell
# 开发版构建与运行
cargo +stable-x86_64-pc-windows-gnu build
.\target\debug\simage.exe

# 一键编译 Release 正式版并打包便携 ZIP (输出至 dist/Simage-v0.2.2-win64.zip)
.\packaging\build_release.ps1

# 单独注册 / 移除 Windows 右键菜单与文件关联
.\packaging\register_associations.ps1
.\packaging\unregister_associations.ps1
```

## 自动发布 (GitHub Actions)

推送版本标签即可自动触发 [.github/workflows/release.yml](.github/workflows/release.yml) 在 `windows-latest` 上编译 Release 便携 ZIP、Inno Setup 安装包与 `SHA256SUMS.txt` 并发布到 GitHub Releases：

```bash
git tag v0.2.2
git push origin v0.2.2
```

> 本地未安装完整 Windows SDK 时，项目已通过 [.cargo/config.toml](.cargo/config.toml) 与 [tools/fxc_shim.rs](tools/fxc_shim.rs) 自动调用系统内置 `d3dcompiler_47.dll` 编译 GPUI D3D11 着色器。

---

## 开源协议

本项目基于 [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE)（[the-shop/mitnc](https://github.com/the-shop/mitnc)）开源。
