# Simage

<p align="center">
  <img src="assets/simage.png" width="96" height="96" alt="Simage Logo" />
</p>

基于 **Rust + GPUI 0.3** 构建的高性能 GPU 加速看图软件，功能与交互参考 **ImageGlass**，支持多格式解码、中英双语、窗口自适应、真无边框模式、裁剪导出与实时取色，开箱即用。

---

## 核心特性 (v0.2.0)

### 图像解码与性能
- **全格式支持**：
  - 常规与动图：PNG、JPEG、GIF（动态帧播放）、WebP、BMP、ICO、TIFF、TGA、QOI、PNM、HDR、EXR、Farbfeld（支持 EXIF 自动旋转）
  - 矢量图：**SVG / SVGZ**（基于 `usvg` + `resvg` 高清光栅化）
  - 新一代格式：**AVIF / HEIC / HEIF / JXR**（优先调用 Windows 原生 WIC 解码器，兼容 `magick` / `ffmpeg` 回退）
  - 相机 RAW：**DNG、CR2、CR3、NEF、ARW、ORF、RW2、PEF、RAF、SRW** 等（纯 Rust `rawloader` + WIC 协同）
- **低内存与极速切图**：
  - 异步后台解码 + 相邻图片预加载 + 资源管理器风格自然排序
  - 单份 BGRA 像素缓冲（零冗余拷贝、零拷贝取色）
  - 3 槽主图 LRU + 48 槽缩略图 LRU，淘汰时主动调用 `cx.drop_image` 释放 GPU 纹理

### 视口、窗口与交互
- **缩放与平移**：鼠标滚轮缩放、左键拖拽平移、双击切换自适应 ↔ 100%、**缩放锁定（`L`）**
- **窗口自适应（`F9`）**：窗口自动缩放并居中贴合当前图片比例，开启后切图自动重新适配
- **自适应无边框模式（`F11` / `F10`）**：移除系统标题栏与边框并隐藏全部控件，按图片比例贴合窗口；支持左键按住图片直接拖动窗口，切图自动适配尺寸，`Esc` / `F11` 退出（`Alt+Enter` 切换系统全屏）
- **窗口置顶（`Ctrl+Shift+T`）**：支持置顶固定在所有窗口之上

### 编辑、取色与界面体验
- **交互式裁剪（`C`）与另存为（`Ctrl+S`）**：框选遮罩 + 像素尺寸标尺，支持 `自由 / 1:1 / 4:3 / 16:9 / 3:2` 比例锁定，支持导出为 PNG / JPEG / WebP / BMP / TIFF / ICO / QOI
- **实时颜色拾取器（`K`）**：悬停实时查看 `(X, Y)`、色块、HEX、RGB/RGBA、HSL，点击图片一键复制 HEX
- **矢量图标与悬停提示**：全套内嵌 SVG 矢量工具栏图标，鼠标悬停显示中/英双语功能名称与快捷键提示
- **安全删除提示**：按 `Delete` 或点击删除按钮弹出二次确认弹窗，确认后移至系统回收站
- **中英双语 & 深浅主题**：一键切换简体中文 / English（`中 / EN`）与深浅主题（`T`），Windows 原生标题栏通过 DWM 同步明暗模式
- **配置持久化**：自动保存偏好设置与窗口尺寸至 `%APPDATA%\Simage\config.json`

### Windows 系统集成与打包
- 内置一键注册/移除 **Windows 资源管理器右键菜单（Open with Simage）与图片文件关联**（帮助面板 `?` 内操作或命令行 `simage.exe --register` / `--unregister`，无需管理员权限）
- 内嵌多分辨率 Windows 软件图标（`16px ~ 256px`），任务栏、标题栏与 `.exe` 文件图标一致

---

## 快捷键一览

| 快捷键 | 功能说明 |
|---|---|
| `Ctrl+O` / `Ctrl+Shift+O` | 打开图片 / 打开文件夹（也支持直接拖入窗口） |
| `Ctrl+S` | 另存为（支持 PNG / JPG / WebP / BMP / TIFF / ICO / QOI） |
| `←` / `→` / `空格` / `Backspace` | 上一张 / 下一张 |
| `Home` / `End` | 第一张 / 最后一张 |
| `鼠标滚轮` / `+` / `-` | 放大 / 缩小 |
| `0` 或 `F` / `1` / `双击` | 适配窗口 / 100% 原始尺寸 / 切换 |
| `F9` | 窗口自适应图片尺寸（开关） |
| `F11` / `F10` / `Alt+Enter` | 自适应无边框模式 / 切换无边框适配 / 系统全屏 |
| `Ctrl+Shift+T` | 窗口置顶开关 |
| `L` | 锁定缩放比例（切图保持） |
| `R` 或 `.` / `Ctrl+L` 或 `,` | 顺时针 / 逆时针旋转 90° |
| `H` / `V` | 水平翻转 / 垂直翻转 |
| `C` / `K` | 裁剪模式 / 颜色拾取器 |
| `B` / `G` / `I` | 透明棋盘格 / 底部缩略图画廊 / 右侧属性面板 |
| `T` / `S` 或 `F12` | 切换深浅主题 / 幻灯片自动播放 |
| `Delete` / `Ctrl+E` / `F5` | 移至回收站（带确认）/ 资源管理器定位 / 刷新 |
| `Ctrl+Shift+C` / `?` 或 `F1` | 复制完整路径 / 打开快捷键与系统集成面板 |

---

## 构建与打包

```powershell
# 开发版构建与运行
cargo +stable-x86_64-pc-windows-gnu build
.\target\debug\simage.exe

# 一键编译 Release 正式版并打包便携 ZIP (输出至 dist/Simage-v0.2.0-win64.zip)
.\packaging\build_release.ps1

# 单独注册 / 移除 Windows 右键菜单与文件关联
.\packaging\register_associations.ps1
.\packaging\unregister_associations.ps1
```

> 如需生成 Windows 安装包（`Simage-Setup-0.2.0-win64.exe`），可使用 Inno Setup 编译 [packaging/Simage.iss](packaging/Simage.iss)。
> 本地未安装完整 Windows SDK 时，项目已通过 [.cargo/config.toml](.cargo/config.toml) 与 [tools/fxc_shim.rs](tools/fxc_shim.rs) 自动调用系统内置 `d3dcompiler_47.dll` 编译 GPUI D3D11 着色器。
