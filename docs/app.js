(() => {
  const REPO = "lovebai/Simage";
  const RELEASE_CACHE_KEY = "simage-latest-release-v1";
  const RELEASE_CACHE_TTL_MS = 15 * 60 * 1000;

  const I18N = {
    zh: {
      title: "Simage — 极速、低占用的 Windows 原生 GPU 看图工具",
      "nav.features": "核心特性",
      "nav.formats": "支持格式",
      "nav.shortcuts": "快捷键",
      "nav.download": "下载安装",
      "hero.badge": "最新版本{tagSpace} · 原生支持 Windows x64 & ARM64",
      "hero.title": '极速、轻盈的<br /><span class="gradient-text">Windows 原生 GPU 看图工具</span>',
      "hero.subtitle":
        "基于 Rust 与 GPUI 0.3 打造，兼具秒开响应与极低内存占用。开箱支持 AVIF、HEIC、SVG、动态 GIF / WebP 与主流相机 RAW，提供无边框沉浸看图、可拖动裁剪、实时取色与原生图片打印体验。",
      "hero.downloadX64": "下载 Windows 安装包 (x64)",
      "hero.downloadArm64": "ARM64 原生版 / 便携版",
      "hero.copy": "复制",
      "hero.copied": "已复制!",
      "hero.zoomHint": "点击查看大图",
      "stats.engine": "原生 Direct3D GPU 硬件加速",
      "stats.formats": "图像、动图、矢量与相机 RAW 格式",
      "stats.memVal": "极低内存",
      "stats.memDesc": "视口代理图 + mimalloc + 自动回收",
      "stats.arch": "Windows 10 / 11 双架构原生支持",
      "features.eyebrow": "核心特性",
      "features.title": "为专业与日常看图精心打磨",
      "features.desc": "告别臃肿与卡顿，每一个细节都围绕“极速、轻量化、顺手”重新设计。",
      "feat.perf.title": "低内存与秒级切换",
      "feat.perf.desc":
        "采用 2560px 视口代理图与按需无损原图升级，搭配定向预取、mimalloc 与 25 秒空闲自动内存回收，大幅降低长时间看图内存占用。",
      "feat.formats.title": "次世代格式、双动图与相机 RAW",
      "feat.formats.desc":
        "内置纯 Rust AVIF 解码器与双模式轻量 HEIC/HEIF 插件，无需安装 ImageMagick 或 FFmpeg；流畅播放动态 GIF 与动态 WebP，支持 SVG 智能背景及主流相机 RAW。",
      "feat.frameless.title": "无边框沉浸与窗口自适应",
      "feat.frameless.desc":
        "按 F11 一键进入持久化无边框模式，直接拖拽画面移动窗口；按 F9 自动按图片比例调整窗口尺寸，支持置顶与一键设为壁纸。",
      "feat.crop.title": "交互式裁剪与原子安全保存",
      "feat.crop.desc":
        "支持自由与 1:1 / 4:3 / 16:9 / 3:2 比例全分辨率裁剪，框选后可直接拖动裁剪区微调；覆盖保存原图 (Ctrl+S) 采用原子写入与二次确认，并支持多格式另存为。",
      "feat.tools.title": "实时取色器与 EXIF 面板",
      "feat.tools.desc":
        "按 K 悬停实时取色并单击复制 HEX / RGB / HSL；按 I 展开侧边栏查看相机型号、镜头、光圈、快门、ISO 等完整拍摄参数。",
      "feat.win.title": "深度 Windows 原生集成与打印",
      "feat.win.desc":
        "支持 Ctrl+P 调起独立隔离的 Windows 原生照片打印向导；独立设置窗口支持双语与 DWM 深浅标题栏同步，免管理员权限注册右键菜单与文件关联。",
      "formats.eyebrow": "格式兼容",
      "formats.title": "一张图，通通打开",
      "formats.desc": "从日常截图、网页动图到手机 HEIC 照片与单反 RAW 底片，全部开箱即用。",
      "formats.standard": "常规与动图格式",
      "formats.nextgen": "次世代与矢量格式",
      "formats.nextgenNote":
        "AVIF 由纯 Rust 内置解码；HEIC/HEIF 随安装包内置轻量 libheif 插件，便携版亦支持一键在线安装。",
      "formats.raw": "相机 RAW 格式",
      "formats.rawNote": "结合 rawloader 与 Windows WIC 解码通道，自动读取 EXIF 方向与拍摄信息。",
      "shortcuts.eyebrow": "效率操作",
      "shortcuts.title": "顺手的键盘快捷键",
      "shortcuts.desc": "在软件内随时按 ? 或 F1 即可打开完整快捷键参考。",
      "sc.nav": "浏览与缩放",
      "sc.prevNext": "上一张 / 下一张",
      "sc.fit": "适应窗口 / 100% 原大",
      "sc.zoomLock": "锁定缩放比例",
      "sc.gallery": "底部缩略图画廊",
      "sc.slideshow": "幻灯片播放",
      "sc.win": "窗口与视图",
      "sc.frameless": "无边框沉浸模式",
      "sc.winfit": "窗口自适应图片比例",
      "sc.ontop": "窗口置顶",
      "sc.wallpaper": "设为桌面壁纸",
      "sc.theme": "切换深色 / 浅色主题",
      "sc.edit": "编辑与工具",
      "sc.crop": "交互式裁剪（可拖动选区）",
      "sc.save": "保存覆盖原图 / 另存为",
      "sc.rotate": "旋转 / 水平垂直翻转",
      "sc.picker": "实时取色器 / EXIF 面板",
      "sc.print": "打印当前图片 / 设置窗口",
      "dl.eyebrow": "立即体验",
      "dl.title": "下载 Simage{tagSpace}",
      "dl.desc": "免费开源，支持 Windows 10 / 11（64位 x64 与原生 ARM64）{publishedMeta}。",
      "dl.recommended": "推荐",
      "dl.x64Desc": "适用于绝大多数 Intel / AMD 64位电脑。安装包已内置 HEIF 插件与可选右键菜单集成。",
      "dl.arm64Desc": "专为骁龙 X Elite / Surface Pro ARM 等 Windows ARM64 设备原生编译，更低功耗与更高响应速度。",
      "dl.scoopDesc": "自动识别 x64 / ARM64 架构，一行命令安装并支持后续自动更新。",
      "dl.installer": "下载安装程序 (.exe)",
      "dl.portable": "下载便携版 (.zip)",
      "dl.allReleases": "查看全部历史版本与校验和 →",
      "footer.license": "基于 MITNC-1.0 开源协议发布",
      "footer.issues": "反馈问题",
    },
    en: {
      title: "Simage — Fast, Low-Memory GPU Image Viewer for Windows",
      "nav.features": "Features",
      "nav.formats": "Formats",
      "nav.shortcuts": "Shortcuts",
      "nav.download": "Download",
      "hero.badge": "Latest{tagSpace} · Native Windows x64 & ARM64",
      "hero.title": 'Fast, Lightweight<br /><span class="gradient-text">GPU Image Viewer for Windows</span>',
      "hero.subtitle":
        "Built with Rust & GPUI 0.3 for instant startup and ultra-low memory usage. Open AVIF, HEIC, SVG, animated GIF & WebP, and Camera RAW out of the box with frameless mode, draggable crop, live color picking, and native printing.",
      "hero.downloadX64": "Download Installer (x64)",
      "hero.downloadArm64": "ARM64 Native / Portable",
      "hero.copy": "Copy",
      "hero.copied": "Copied!",
      "hero.zoomHint": "Click to expand",
      "stats.engine": "Native Direct3D GPU acceleration",
      "stats.formats": "Standard, animated, vector & RAW formats",
      "stats.memVal": "Low Memory",
      "stats.memDesc": "Viewport proxy + mimalloc + idle trim",
      "stats.arch": "Native Windows 10 / 11 x64 & ARM64",
      "features.eyebrow": "Features",
      "features.title": "Crafted for speed and clarity",
      "features.desc": "No bloat, no lag — every detail is tuned for fast browsing and low memory footprint.",
      "feat.perf.title": "Ultra-Low Memory & Instant Switching",
      "feat.perf.desc":
        "2560px viewport display proxy with lazy full-res upgrade, directional prefetch, mimalloc, and 25s idle working-set trimming keep RAM usage minimal.",
      "feat.formats.title": "Next-Gen, Animations & Camera RAW",
      "feat.formats.desc":
        "Built-in pure-Rust AVIF decoder and dual-mode lightweight HEIC/HEIF plugin without ImageMagick or FFmpeg, plus smooth animated GIF & WebP playback, smart SVG backdrop, and Camera RAW.",
      "feat.frameless.title": "Frameless Immersion & Window Fit",
      "feat.frameless.desc":
        "Press F11 for persistent frameless viewing and drag the image directly to move; press F9 to auto-fit the window aspect ratio, pin on top, or set as wallpaper.",
      "feat.crop.title": "Interactive Crop & Atomic Safe Save",
      "feat.crop.desc":
        "Full-resolution cropping with free or preset aspect ratios (1:1, 4:3, 16:9, 3:2) and draggable selection; save over the original (Ctrl+S) atomically with confirmation or Save As.",
      "feat.tools.title": "Live Color Picker & EXIF Panel",
      "feat.tools.desc":
        "Hover with K to inspect HEX, RGB, and HSL and click to copy; press I to view camera model, lens, aperture, shutter speed, ISO, and capture date.",
      "feat.win.title": "Deep Windows Integration & Printing",
      "feat.win.desc":
        "Press Ctrl+P to launch the isolated native Windows photo print wizard; standalone settings window with bilingual UI, synced DWM titlebars, and per-user Explorer integration without Admin rights.",
      "formats.eyebrow": "Formats",
      "formats.title": "Open virtually any image",
      "formats.desc": "From everyday screenshots and web animations to iPhone HEIC photos and DSLR RAW files.",
      "formats.standard": "Standard & Animated",
      "formats.nextgen": "Next-Gen & Vector",
      "formats.nextgenNote":
        "AVIF is decoded natively in pure Rust. HEIC/HEIF is bundled in the installer and available as a one-click plugin in portable mode.",
      "formats.raw": "Camera RAW",
      "formats.rawNote": "Powered by rawloader + Windows WIC with automatic EXIF orientation and metadata reading.",
      "shortcuts.eyebrow": "Workflow",
      "shortcuts.title": "Keyboard-first shortcuts",
      "shortcuts.desc": "Press ? or F1 anytime inside Simage to view the full shortcut reference.",
      "sc.nav": "Navigation & Zoom",
      "sc.prevNext": "Previous / Next image",
      "sc.fit": "Fit to window / 100% actual",
      "sc.zoomLock": "Lock zoom level",
      "sc.gallery": "Thumbnail gallery strip",
      "sc.slideshow": "Slideshow mode",
      "sc.win": "Window & View",
      "sc.frameless": "Frameless mode",
      "sc.winfit": "Fit window to image",
      "sc.ontop": "Always on top",
      "sc.wallpaper": "Set as desktop wallpaper",
      "sc.theme": "Toggle Dark / Light theme",
      "sc.edit": "Editing & Tools",
      "sc.crop": "Interactive crop (draggable)",
      "sc.save": "Save original / Save As",
      "sc.rotate": "Rotate / Flip H & V",
      "sc.picker": "Color picker / EXIF panel",
      "sc.print": "Print image / Settings window",
      "dl.eyebrow": "Get Started",
      "dl.title": "Download Simage{tagSpace}",
      "dl.desc": "Free and open-source for Windows 10 / 11 (x64 & native ARM64){publishedMeta}.",
      "dl.recommended": "Recommended",
      "dl.x64Desc": "For standard Intel / AMD 64-bit PCs. Installer bundles the HEIF codec plugin and optional Explorer integration.",
      "dl.arm64Desc": "Natively compiled for Snapdragon X Elite, Surface Pro ARM, and Windows ARM64 devices with lower power draw.",
      "dl.scoopDesc": "Automatically selects x64 or ARM64 with one-command installation and easy updates.",
      "dl.installer": "Download Installer (.exe)",
      "dl.portable": "Download Portable (.zip)",
      "dl.allReleases": "Browse all releases & checksums →",
      "footer.license": "Released under the MITNC-1.0 License",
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
