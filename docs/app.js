(() => {
  const REPO = "lovebai/Simage";
  const RELEASE_CACHE_KEY = "simage-latest-release-v1";
  const RELEASE_CACHE_TTL_MS = 15 * 60 * 1000;

  const I18N = {
    zh: {
      title: "Simage (See Image) — 极速、低占用的跨平台 GPU 看图工具",
      "nav.features": "核心特性",
      "nav.formats": "支持格式",
      "nav.shortcuts": "快捷键",
      "nav.download": "下载安装",
      "hero.badge": "最新版本{tagSpace} · 跨平台支持 Windows / macOS / Linux",
      "hero.title": 'Simage (See Image)<br /><span class="gradient-text">极速、轻盈的跨平台 GPU 看图工具</span>',
      "hero.subtitle":
        "基于 Rust 与 GPUI 0.3 打造，支持 Windows (x64/ARM64)、macOS 与 Linux。开箱支持 AVIF、JPEG XL、HEIC、SVG、GIF / WebP 动图与相机 RAW，内置 AI 绘图参数解析、轻量调色、批量格式转换与所见即所得多页打印预览。",
      "hero.msStore": "Microsoft Store 获取",
      "hero.downloadX64": "GitHub 下载 Windows (x64)",
      "hero.downloadArm64": "ARM64 / macOS / Linux",
      "hero.copy": "复制",
      "hero.copied": "已复制!",
      "hero.zoomHint": "点击查看大图",
      "stats.engine": "Direct3D / Metal / Vulkan 硬件加速",
      "stats.formats": "图像、动图、JXL/AVIF 与相机 RAW",
      "stats.memVal": "SIMD 极低内存",
      "stats.memDesc": "fast_image_resize + 视口代理 + 自动回收",
      "stats.arch": "全平台原生编译（含 Win/Mac ARM64）",
      "features.eyebrow": "核心特性",
      "features.title": "为专业与日常看图精心打磨",
      "features.desc": "告别臃肿与卡顿，每一个细节都围绕“极速、轻量化、顺手”重新设计。",
      "feat.perf.title": "SIMD 加速与超低内存",
      "feat.perf.desc":
        "采用 fast_image_resize SIMD 缩放与 RGB8 快速路径，结合 2560px 视口代理图、按需原图升级、mimalloc 与空闲自动回收，长时间看图依然轻盈流畅。",
      "feat.formats.title": "次世代格式、动图控制与 RAW",
      "feat.formats.desc":
        "原生内置纯 Rust AVIF 与 JPEG XL (.jxl) 解码，HEIC/HEIF 开箱即看；GIF / WebP 动图支持 Space 暂停、逐帧步进与帧进度显示，兼顾 SVG 智能背景与相机 RAW。",
      "feat.crop.title": "裁剪、轻量调色与批量转换",
      "feat.crop.desc":
        "支持可拖动选区裁剪 (C)、亮度/对比度/饱和度/灰度/反色调节 (E)、8 种格式批量转换与 SIMD 缩放 (Ctrl+Shift+B)，覆盖保存采用原子写回防损坏。",
      "feat.tools.title": "AI 绘图参数、EXIF GPS 与取色器",
      "feat.tools.desc":
        "自动解析 SD / ComfyUI / NovelAI / Midjourney 提示词与参数并支持一键复制；EXIF GPS 一键打开地图；按 K 实时取色复制 HEX / RGB / HSL。",
      "feat.print.title": "所见即所得打印预览与批量打印",
      "feat.print.desc":
        "内置双主题打印预览弹窗 (Ctrl+P)，自动读取系统打印机，支持当前/全部/自选批量打印、A4/A3/Letter、自动方向、边距与份数，单作业多页输出。",
      "feat.win.title": "内嵌设置中心与跨平台原生体验",
      "feat.win.desc":
        "单窗口内嵌设置弹窗 (Ctrl+,) 支持配置备份/恢复/重置、启动自动打开上次图片与 SHA-256 校验更新；Windows 额外保留无边框 (F11)、窗口自适应 (F9) 与右键菜单集成。",
      "formats.eyebrow": "格式兼容",
      "formats.title": "一张图，通通打开",
      "formats.desc": "从日常截图、网页动图到手机 HEIC 照片与单反 RAW 底片，全部开箱即用。",
      "formats.standard": "常规与动图格式",
      "formats.nextgen": "次世代与矢量格式",
      "formats.nextgenNote":
        "AVIF 与 JPEG XL 由纯 Rust 原生内置解码；HEIC/HEIF 在 Windows 随安装包内置 libheif 插件，macOS 自动调用系统 ImageIO。",
      "formats.raw": "相机 RAW 格式",
      "formats.rawNote": "结合 rawloader 与系统解码通道，自动读取 EXIF 方向与拍摄信息。",
      "shortcuts.eyebrow": "效率操作",
      "shortcuts.title": "顺手的键盘快捷键",
      "shortcuts.desc": "在软件内随时按 ? 或 F1 即可打开完整快捷键参考。",
      "sc.nav": "浏览与缩放",
      "sc.prevNext": "上一张 / 下一张 / 动图暂停",
      "sc.fit": "适应窗口 / 100% 原大",
      "sc.zoomLock": "锁定缩放比例",
      "sc.gallery": "底部缩略图画廊",
      "sc.slideshow": "幻灯片播放",
      "sc.win": "窗口与视图",
      "sc.frameless": "无边框模式 (Win) / 全屏",
      "sc.winfit": "窗口自适应图片比例 (Win)",
      "sc.ontop": "窗口置顶 (Win)",
      "sc.wallpaper": "设为桌面壁纸 (Win)",
      "sc.theme": "切换深色 / 浅色主题",
      "sc.edit": "编辑与工具",
      "sc.crop": "交互式裁剪 / 色彩调节",
      "sc.save": "保存覆盖 / 另存为",
      "sc.batch": "批量转换与缩放 / 重命名",
      "sc.picker": "实时取色器 / EXIF 与 AI 参数",
      "sc.print": "打印预览 / 内嵌设置中心",
      "dl.eyebrow": "立即体验",
      "dl.title": "下载 Simage{tagSpace}",
      "dl.desc": "免费开源（GPL-3.0），原生支持 Windows、macOS 与 Linux{publishedMeta}。",
      "dl.recommended": "推荐",
      "dl.x64Desc": "适用于 Windows 10 / 11（x64 与 ARM64）。支持 Microsoft Store 一键安装自动更新，亦提供 GitHub 安装包（内置 HEIF 插件）、便携版与 Scoop。",
      "dl.msStore": "从 Microsoft Store 获取（自动更新）",
      "dl.installer": "GitHub 下载 Windows x64 安装程序 (.exe)",
      "dl.installerArm64": "GitHub 下载 Windows ARM64 安装程序 (.exe)",
      "dl.portable": "GitHub 下载 Windows 便携版 (.zip)",
      "dl.macosDesc": "基于 Metal GPU 硬件加速，内置原生 sips 解码 HEIC / RAW，提供 DMG 安装镜像与便携压缩包。",
      "dl.macosArm64": "下载 macOS Apple Silicon (.dmg)",
      "dl.macosX64": "下载 macOS Intel (.dmg)",
      "dl.linuxDesc": "支持 Wayland / X11 与 Vulkan 硬件加速，提供 Debian / Ubuntu .deb 安装包与通用便携包。",
      "dl.linuxDeb": "下载 Debian / Ubuntu (.deb)",
      "dl.linuxTar": "下载通用便携包 (.tar.gz)",
      "dl.allReleases": "查看全部版本与 SHA-256 校验和 →",
      "footer.license": "基于 GPL-3.0 开源协议发布",
      "footer.issues": "反馈问题",
    },
    en: {
      title: "Simage (See Image) — Fast, Low-Memory Cross-Platform GPU Image Viewer",
      "nav.features": "Features",
      "nav.formats": "Formats",
      "nav.shortcuts": "Shortcuts",
      "nav.download": "Download",
      "hero.badge": "Latest{tagSpace} · Windows, macOS & Linux",
      "hero.title": 'Simage (See Image)<br /><span class="gradient-text">Fast Cross-Platform GPU Image Viewer</span>',
      "hero.subtitle":
        "Built with Rust & GPUI 0.3 for Windows (x64/ARM64), macOS, and Linux. Open AVIF, JPEG XL, HEIC, SVG, animated GIF & WebP, and Camera RAW out of the box with AI prompt parsing, color adjustments, batch conversion, and WYSIWYG multi-page printing.",
      "hero.msStore": "Get on Microsoft Store",
      "hero.downloadX64": "GitHub Download Windows (x64)",
      "hero.downloadArm64": "ARM64 / macOS / Linux",
      "hero.copy": "Copy",
      "hero.copied": "Copied!",
      "hero.zoomHint": "Click to expand",
      "stats.engine": "Direct3D / Metal / Vulkan acceleration",
      "stats.formats": "Standard, animated, JXL/AVIF & RAW",
      "stats.memVal": "SIMD + Low RAM",
      "stats.memDesc": "fast_image_resize + proxy + idle trim",
      "stats.arch": "Native Windows, macOS & Linux builds",
      "features.eyebrow": "Features",
      "features.title": "Crafted for speed and clarity",
      "features.desc": "No bloat, no lag — every detail is tuned for fast browsing and low memory footprint.",
      "feat.perf.title": "SIMD Acceleration & Ultra-Low Memory",
      "feat.perf.desc":
        "fast_image_resize SIMD downscaling and an opaque RGB8 fast path paired with 2560px viewport proxy, lazy full-res upgrade, mimalloc, and idle trimming.",
      "feat.formats.title": "Next-Gen Formats, Animations & RAW",
      "feat.formats.desc":
        "Built-in pure-Rust AVIF & JPEG XL (.jxl), seamless HEIC/HEIF, GIF & WebP animation playback control (Space pause, frame stepping & progress), smart SVG backdrop, and Camera RAW.",
      "feat.crop.title": "Crop, Color Adjustments & Batch Export",
      "feat.crop.desc":
        "Draggable full-res crop (C), live Brightness/Contrast/Saturation/Grayscale/Invert (E), 8-format batch conversion & SIMD resize (Ctrl+Shift+B), and atomic safe overwrite save.",
      "feat.tools.title": "AI Prompt Metadata, EXIF GPS & Color Picker",
      "feat.tools.desc":
        "Auto-parses Stable Diffusion, ComfyUI, NovelAI & Midjourney prompts with one-click copy; EXIF GPS opens in OpenStreetMap; press K for live HEX / RGB / HSL picking.",
      "feat.print.title": "WYSIWYG Print Preview & Batch Print",
      "feat.print.desc":
        "Integrated dark/light print preview (Ctrl+P) with real printer selection, Current/All/Custom scope, A4/A3/Letter, per-page Auto orientation, margins, copies, and single multi-page jobs.",
      "feat.win.title": "In-Window Settings & Native Integration",
      "feat.win.desc":
        "Zero-window modal settings (Ctrl+,) with config backup/restore/reset, reopen last file on startup, and SHA-256 verified updates; Windows keeps Frameless (F11), Window Fit (F9), and Explorer integration.",
      "formats.eyebrow": "Formats",
      "formats.title": "Open virtually any image",
      "formats.desc": "From everyday screenshots and web animations to iPhone HEIC photos and DSLR RAW files.",
      "formats.standard": "Standard & Animated",
      "formats.nextgen": "Next-Gen & Vector",
      "formats.nextgenNote":
        "AVIF and JPEG XL are decoded natively in pure Rust. HEIC/HEIF is bundled via libheif on Windows and decoded natively via sips/ImageIO on macOS.",
      "formats.raw": "Camera RAW",
      "formats.rawNote": "Powered by rawloader + OS native codecs with automatic EXIF orientation and metadata reading.",
      "shortcuts.eyebrow": "Workflow",
      "shortcuts.title": "Keyboard-first shortcuts",
      "shortcuts.desc": "Press ? or F1 anytime inside Simage to view the full shortcut reference.",
      "sc.nav": "Navigation & Zoom",
      "sc.prevNext": "Prev / Next / Anim Pause",
      "sc.fit": "Fit to window / 100% actual",
      "sc.zoomLock": "Lock zoom level",
      "sc.gallery": "Thumbnail gallery strip",
      "sc.slideshow": "Slideshow mode",
      "sc.win": "Window & View",
      "sc.frameless": "Frameless (Win) / Fullscreen",
      "sc.winfit": "Fit window to image (Win)",
      "sc.ontop": "Always on top (Win)",
      "sc.wallpaper": "Set as wallpaper (Win)",
      "sc.theme": "Toggle Dark / Light theme",
      "sc.edit": "Editing & Tools",
      "sc.crop": "Interactive crop / Color adjust",
      "sc.save": "Save original / Save As",
      "sc.batch": "Batch convert / Rename file",
      "sc.picker": "Color picker / EXIF & AI panel",
      "sc.print": "Print preview / Settings modal",
      "dl.eyebrow": "Get Started",
      "dl.title": "Download Simage{tagSpace}",
      "dl.desc": "Free and open-source (GPL-3.0) for Windows, macOS, and Linux{publishedMeta}.",
      "dl.recommended": "Recommended",
      "dl.x64Desc": "For Windows 10 / 11 (x64 & ARM64). Install via Microsoft Store for automatic updates, or download GitHub installer (with HEIF codec), portable ZIP, or Scoop.",
      "dl.msStore": "Get from Microsoft Store (Auto-Updates)",
      "dl.installer": "GitHub Windows x64 Installer (.exe)",
      "dl.installerArm64": "GitHub Windows ARM64 Installer (.exe)",
      "dl.portable": "GitHub Windows Portable (.zip)",
      "dl.macosDesc": "Metal GPU accelerated with built-in native sips HEIC/RAW decoding. Available as DMG and portable tarball.",
      "dl.macosArm64": "Download macOS Apple Silicon (.dmg)",
      "dl.macosX64": "Download macOS Intel (.dmg)",
      "dl.linuxDesc": "Wayland / X11 with Vulkan GPU acceleration. Available as Debian / Ubuntu .deb and portable tar.gz.",
      "dl.linuxDeb": "Download Debian / Ubuntu (.deb)",
      "dl.linuxTar": "Download Portable (.tar.gz)",
      "dl.allReleases": "Browse all releases & SHA-256 checksums →",
      "footer.license": "Released under the GPL-3.0 License",
      "footer.issues": "Report an Issue",
    },
  };

  let currentTag = "";
  let currentPublishedDate = "";
  let currentLang =
    localStorage.getItem("simage-lang") ||
    (navigator.language && navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en");

  function formatTemplate(str) {
    const tagSpace = currentTag ? ` ${currentTag}` : "";
    const publishedMeta = currentPublishedDate
      ? currentLang === "zh"
        ? ` · 发布于 ${currentPublishedDate}`
        : ` · Released ${currentPublishedDate}`
      : "";
    return str
      .replace(/\{tag\}/g, currentTag || "Latest")
      .replace(/\{tagSpace\}/g, tagSpace)
      .replace(/\{publishedMeta\}/g, publishedMeta);
  }

  function applyLang(lang) {
    currentLang = lang;
    localStorage.setItem("simage-lang", lang);
    document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
    const dict = I18N[lang];
    document.title = dict.title;

    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const key = el.getAttribute("data-i18n");
      if (dict[key]) {
        el.textContent = formatTemplate(dict[key]);
      }
    });
    document.querySelectorAll("[data-i18n-html]").forEach((el) => {
      const key = el.getAttribute("data-i18n-html");
      if (dict[key]) {
        el.innerHTML = formatTemplate(dict[key]);
      }
    });

    const navVer = document.getElementById("nav-version");
    if (navVer) {
      navVer.textContent = currentTag || (lang === "zh" ? "最新版" : "Latest");
    }

    const langBtn = document.getElementById("lang-toggle");
    if (langBtn) langBtn.textContent = lang === "zh" ? "EN" : "中文";
  }

  function applyTheme(theme) {
    document.documentElement.setAttribute("data-theme", theme);
    localStorage.setItem("simage-theme", theme);
  }

  // Init theme
  const savedTheme = localStorage.getItem("simage-theme");
  if (savedTheme === "light" || savedTheme === "dark") {
    applyTheme(savedTheme);
  } else if (window.matchMedia && window.matchMedia("(prefers-color-scheme: light)").matches) {
    applyTheme("light");
  } else {
    applyTheme("dark");
  }

  // Init language
  applyLang(currentLang);

  // Toggles
  document.getElementById("lang-toggle")?.addEventListener("click", () => {
    applyLang(currentLang === "zh" ? "en" : "zh");
  });

  document.getElementById("theme-toggle")?.addEventListener("click", () => {
    const next = document.documentElement.getAttribute("data-theme") === "dark" ? "light" : "dark";
    applyTheme(next);
  });

  // Copy Scoop command
  const copyBtn = document.getElementById("copy-scoop-btn");
  const scoopCmd = document.getElementById("scoop-cmd");
  copyBtn?.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(scoopCmd.textContent.trim());
      copyBtn.textContent = I18N[currentLang]["hero.copied"];
      setTimeout(() => {
        copyBtn.textContent = I18N[currentLang]["hero.copy"];
      }, 1800);
    } catch {
      // Fallback: select text
      const range = document.createRange();
      range.selectNodeContents(scoopCmd);
      const sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
    }
  });

  // Lightbox
  const trigger = document.getElementById("screenshot-trigger");
  const lightbox = document.getElementById("lightbox");
  const lightboxClose = document.getElementById("lightbox-close");

  function openLightbox() {
    if (!lightbox) return;
    lightbox.hidden = false;
    document.body.style.overflow = "hidden";
  }
  function closeLightbox() {
    if (!lightbox) return;
    lightbox.hidden = true;
    document.body.style.overflow = "";
  }

  trigger?.addEventListener("click", openLightbox);
  trigger?.addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      openLightbox();
    }
  });
  lightboxClose?.addEventListener("click", closeLightbox);
  lightbox?.addEventListener("click", (e) => {
    if (e.target === lightbox) closeLightbox();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && lightbox && !lightbox.hidden) closeLightbox();
  });

  // Apply release metadata & download URLs to the page
  function applyReleaseData(data) {
    if (!data || !data.tag_name) return;

    currentTag = data.tag_name;
    currentPublishedDate = data.published_at ? String(data.published_at).slice(0, 10) : "";
    applyLang(currentLang);

    const assets = Array.isArray(data.assets) ? data.assets : [];
    const findAsset = (re) => assets.find((a) => re.test(a.name))?.browser_download_url;

    const x64Setup = findAsset(/Setup-.*-win64\.exe$/i);
    const x64Zip = findAsset(/-win64-portable\.zip$/i);
    const arm64Setup = findAsset(/Setup-.*-win-arm64\.exe$/i);
    const arm64Zip = findAsset(/-win-arm64-portable\.zip$/i);
    const macArm64 = findAsset(/-macos-arm64\.dmg$/i);
    const macX64 = findAsset(/-macos-x64\.dmg$/i);
    const linuxDeb = findAsset(/-linux-x64\.deb$/i);
    const linuxTar = findAsset(/-linux-x64\.tar\.gz$/i);
    const releaseUrl = data.html_url || `https://github.com/${REPO}/releases/latest`;

    const setHref = (id, url) => {
      const el = document.getElementById(id);
      if (el && url) el.href = url;
    };

    setHref("btn-download-x64", x64Setup || releaseUrl);
    setHref("dl-x64-setup", x64Setup || releaseUrl);
    setHref("dl-x64-zip", x64Zip || releaseUrl);
    setHref("dl-arm64-setup", arm64Setup || releaseUrl);
    setHref("dl-arm64-zip", arm64Zip || releaseUrl);
    setHref("dl-macos-arm64", macArm64 || releaseUrl);
    setHref("dl-macos-x64", macX64 || releaseUrl);
    setHref("dl-linux-deb", linuxDeb || releaseUrl);
    setHref("dl-linux-tar", linuxTar || releaseUrl);
  }

  // Fetch latest GitHub Release automatically with short-lived cache to avoid rate limits
  async function loadLatestRelease() {
    let cachedFresh = false;
    try {
      const raw = localStorage.getItem(RELEASE_CACHE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (parsed && parsed.data && parsed.data.tag_name) {
          applyReleaseData(parsed.data);
          if (Date.now() - (parsed.ts || 0) < RELEASE_CACHE_TTL_MS) {
            cachedFresh = true;
          }
        }
      }
    } catch {
      // Ignore storage errors
    }

    if (cachedFresh) return;

    try {
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), 5000);
      const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
        signal: controller.signal,
        headers: { Accept: "application/vnd.github+json" },
      });
      clearTimeout(timer);
      if (!res.ok) return;
      const data = await res.json();
      if (!data.tag_name) return;

      applyReleaseData(data);
      try {
        localStorage.setItem(
          RELEASE_CACHE_KEY,
          JSON.stringify({ ts: Date.now(), data })
        );
      } catch {
        // Ignore storage quota errors
      }
    } catch {
      // Keep cached or generic fallback on offline/rate-limited environments
    }
  }

  loadLatestRelease();
})();
