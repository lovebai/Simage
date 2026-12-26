use crate::config::DEFAULT_ASSOCIATED_EXTENSIONS;
use crate::heif_codec::{self, HeifPluginStatus};
use crate::i18n::{Language, Strings, shortcuts_list, tr};
use crate::theme::{Theme, ThemeMode};
use crate::viewer::{GITHUB_REPO_URL, ImageViewer};
use crate::win_ext::{self, ReleaseInfo, is_newer_version};
use gpui::{
    AnyElement, AnyWindowHandle, ClipboardItem, Context, CursorStyle, FocusHandle, IntoElement,
    KeyDownEvent, Render, SharedString, Task, WeakEntity, Window, div, img, prelude::*, px, svg,
};
use std::time::Duration;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/lovebai/Simage/releases/latest";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    FileAssociations,
    Shortcuts,
    About,
}

#[derive(Debug, Clone)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate { latest_tag: String },
    UpdateAvailable(ReleaseInfo),
    Downloading,
    Launched,
    Failed(String),
}

struct ViewerSnapshot {
    language: Language,
    theme_mode: ThemeMode,
    show_toolbar: bool,
    show_gallery: bool,
    show_checkerboard: bool,
    always_on_top: bool,
    frameless_mode: bool,
    zoom_locked: bool,
    slideshow_interval_secs: u64,
    associated_extensions: Vec<String>,
    installing_heif_plugin: bool,
}

impl Default for ViewerSnapshot {
    fn default() -> Self {
        Self {
            language: Language::Zh,
            theme_mode: ThemeMode::Dark,
            show_toolbar: true,
            show_gallery: true,
            show_checkerboard: true,
            always_on_top: false,
            frameless_mode: false,
            zoom_locked: false,
            slideshow_interval_secs: 3,
            associated_extensions: DEFAULT_ASSOCIATED_EXTENSIONS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            installing_heif_plugin: false,
        }
    }
}

pub struct SettingsWindow {
    focus_handle: FocusHandle,
    viewer: WeakEntity<ImageViewer>,
    main_window: AnyWindowHandle,
    active_tab: SettingsTab,
    update_state: UpdateState,
    status_banner: Option<String>,
    banner_gen: u64,
    _update_task: Option<Task<()>>,
}

impl SettingsWindow {
    pub fn new(
        viewer: WeakEntity<ImageViewer>,
        main_window: AnyWindowHandle,
        initial_tab: SettingsTab,
        is_dark: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        win_ext::set_window_icon(window);
        win_ext::set_window_dark_mode(window, is_dark);

        Self {
            focus_handle,
            viewer,
            main_window,
            active_tab: initial_tab,
            update_state: UpdateState::Idle,
            status_banner: None,
            banner_gen: 0,
            _update_task: None,
        }
    }

    pub fn set_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        cx.notify();
    }

    pub fn sync_from_viewer(
        &mut self,
        language: Language,
        theme_mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        win_ext::set_window_dark_mode(window, theme_mode == ThemeMode::Dark);
        window.set_window_title(tr(language).settings_window_title);
        cx.notify();
    }

    fn snapshot(&self, cx: &Context<Self>) -> ViewerSnapshot {
        if let Some(v) = self.viewer.upgrade() {
            let v = v.read(cx);
            ViewerSnapshot {
                language: v.language,
                theme_mode: v.theme_mode,
                show_toolbar: v.show_toolbar,
                show_gallery: v.show_gallery,
                show_checkerboard: v.show_checkerboard,
                always_on_top: v.always_on_top,
                frameless_mode: v.frameless_mode,
                zoom_locked: v.zoom_locked,
                slideshow_interval_secs: v.slideshow_interval_secs,
                associated_extensions: v.config.associated_extensions.clone(),
                installing_heif_plugin: v.installing_heif_plugin,
            }
        } else {
            ViewerSnapshot::default()
        }
    }

    fn show_banner(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.banner_gen = self.banner_gen.wrapping_add(1);
        let gen_id = self.banner_gen;
        self.status_banner = Some(msg.into());
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2600))
                .await;
            let _ = this.update(cx, |win, cx| {
                if win.banner_gen == gen_id {
                    win.status_banner = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn set_language(&mut self, lang: Language, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.viewer.update(cx, |viewer, cx| {
            if viewer.language != lang {
                viewer.language = lang;
                viewer.persist_config(None);
                let msg = viewer.s().toast_lang_switched;
                viewer.show_toast(msg, cx);
                cx.notify();
            }
        });
        window.set_window_title(tr(lang).settings_window_title);
        cx.notify();
    }

    fn set_theme(&mut self, mode: ThemeMode, window: &mut Window, cx: &mut Context<Self>) {
        let is_dark = mode == ThemeMode::Dark;
        let _ = self.viewer.update(cx, |viewer, cx| {
            if viewer.theme_mode != mode {
                viewer.theme_mode = mode;
                viewer.persist_config(None);
                cx.notify();
            }
        });
        let _ = self.main_window.update(cx, |_, main_win, _| {
            win_ext::set_window_dark_mode(main_win, is_dark);
        });
        win_ext::set_window_dark_mode(window, is_dark);
        cx.notify();
    }

    fn toggle_toolbar(&mut self, cx: &mut Context<Self>) {
        let _ = self.viewer.update(cx, |viewer, cx| {
            viewer.show_toolbar = !viewer.show_toolbar;
            viewer.persist_config(None);
            cx.notify();
        });
        cx.notify();
    }

    fn toggle_gallery(&mut self, cx: &mut Context<Self>) {
        let _ = self.viewer.update(cx, |viewer, cx| {
            viewer.toggle_gallery(cx);
        });
        cx.notify();
    }

    fn toggle_checkerboard(&mut self, cx: &mut Context<Self>) {
        let _ = self.viewer.update(cx, |viewer, cx| {
            viewer.toggle_checkerboard(cx);
        });
        cx.notify();
    }

    fn toggle_always_on_top(&mut self, cx: &mut Context<Self>) {
        let mut new_val = false;
        let _ = self.viewer.update(cx, |viewer, cx| {
            viewer.always_on_top = !viewer.always_on_top;
            new_val = viewer.always_on_top;
            viewer.persist_config(None);
            cx.notify();
        });
        let _ = self.main_window.update(cx, |_, main_win, _| {
            win_ext::set_always_on_top(main_win, new_val);
        });
        cx.notify();
    }

    fn toggle_frameless_mode(&mut self, cx: &mut Context<Self>) {
        let viewer = self.viewer.clone();
        let _ = self.main_window.update(cx, |_, main_win, cx| {
            let _ = viewer.update(cx, |v, cx| {
                v.toggle_frameless(main_win, cx);
            });
        });
        cx.notify();
    }

    fn toggle_zoom_locked(&mut self, cx: &mut Context<Self>) {
        let _ = self.viewer.update(cx, |viewer, cx| {
            viewer.toggle_zoom_lock(cx);
        });
        cx.notify();
    }

    fn set_slideshow_interval(&mut self, secs: u64, cx: &mut Context<Self>) {
        let viewer = self.viewer.clone();
        let updated_in_win = self
            .main_window
            .update(cx, |_, main_win, cx| {
                let _ = viewer.update(cx, |v, cx| {
                    v.set_slideshow_interval(secs, Some(main_win), cx);
                });
            })
            .is_ok();
        if !updated_in_win {
            let _ = self.viewer.update(cx, |v, cx| {
                v.set_slideshow_interval(secs, None, cx);
            });
        }
        cx.notify();
    }

    fn install_heif_plugin(&mut self, cx: &mut Context<Self>) {
        let viewer = self.viewer.clone();
        let _ = self.main_window.update(cx, |_, main_win, cx| {
            let _ = viewer.update(cx, |v, cx| {
                v.install_heif_plugin(main_win, cx);
            });
        });
        cx.notify();
    }

    fn uninstall_heif_plugin(&mut self, cx: &mut Context<Self>) {
        let snap = self.snapshot(cx);
        let s = tr(snap.language);
        match heif_codec::uninstall_heif_plugin() {
            Ok(()) => self.show_banner(s.heif_uninstall_ok, cx),
            Err(e) => self.show_banner(format!("Error: {}", e), cx),
        }
        cx.notify();
    }

    fn toggle_extension(&mut self, ext: &str, cx: &mut Context<Self>) {
        let ext_lower = ext.to_ascii_lowercase();
        let _ = self.viewer.update(cx, |viewer, cx| {
            if let Some(pos) = viewer
                .config
                .associated_extensions
                .iter()
                .position(|e| e.eq_ignore_ascii_case(&ext_lower))
            {
                viewer.config.associated_extensions.remove(pos);
            } else {
                viewer.config.associated_extensions.push(ext_lower);
            }
            viewer.persist_config(None);
            cx.notify();
        });
        cx.notify();
    }

    fn select_all_extensions(&mut self, cx: &mut Context<Self>) {
        let _ = self.viewer.update(cx, |viewer, cx| {
            viewer.config.associated_extensions = DEFAULT_ASSOCIATED_EXTENSIONS
                .iter()
                .map(|s| s.to_string())
                .collect();
            viewer.persist_config(None);
            cx.notify();
        });
        cx.notify();
    }

    fn clear_all_extensions(&mut self, cx: &mut Context<Self>) {
        let _ = self.viewer.update(cx, |viewer, cx| {
            viewer.config.associated_extensions.clear();
            viewer.persist_config(None);
            cx.notify();
        });
        cx.notify();
    }

    fn register_associations(&mut self, cx: &mut Context<Self>) {
        let snap = self.snapshot(cx);
        let ok_msg = tr(snap.language).toast_assoc_ok;
        let exts = snap.associated_extensions;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::register_file_associations(&exts) })
                .await;
            let _ = this.update(cx, |win, cx| match res {
                Ok(()) => win.show_banner(ok_msg, cx),
                Err(e) => win.show_banner(format!("Error: {}", e), cx),
            });
        })
        .detach();
    }

    fn unregister_associations(&mut self, cx: &mut Context<Self>) {
        let snap = self.snapshot(cx);
        let ok_msg = tr(snap.language).toast_assoc_removed;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::unregister_file_associations() })
                .await;
            let _ = this.update(cx, |win, cx| match res {
                Ok(()) => win.show_banner(ok_msg, cx),
                Err(e) => win.show_banner(format!("Error: {}", e), cx),
            });
        })
        .detach();
    }

    fn register_context_menu(&mut self, cx: &mut Context<Self>) {
        let snap = self.snapshot(cx);
        let ok_msg = tr(snap.language).toast_ctx_menu_ok;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::register_context_menu() })
                .await;
            let _ = this.update(cx, |win, cx| match res {
                Ok(()) => win.show_banner(ok_msg, cx),
                Err(e) => win.show_banner(format!("Error: {}", e), cx),
            });
        })
        .detach();
    }

    fn unregister_context_menu(&mut self, cx: &mut Context<Self>) {
        let snap = self.snapshot(cx);
        let ok_msg = tr(snap.language).toast_ctx_menu_removed;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::unregister_context_menu() })
                .await;
            let _ = this.update(cx, |win, cx| match res {
                Ok(()) => win.show_banner(ok_msg, cx),
                Err(e) => win.show_banner(format!("Error: {}", e), cx),
            });
        })
        .detach();
    }

    fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.update_state = UpdateState::Checking;
        cx.notify();

        self._update_task = Some(cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    win_ext::check_github_latest_release(GITHUB_LATEST_RELEASE_API)
                })
                .await;

            let _ = this.update(cx, |win, cx| {
                win.update_state = match res {
                    Ok(info) => {
                        if is_newer_version(APP_VERSION, &info.tag_name) {
                            UpdateState::UpdateAvailable(info)
                        } else {
                            UpdateState::UpToDate {
                                latest_tag: info.tag_name,
                            }
                        }
                    }
                    Err(e) => UpdateState::Failed(format!("{}", e)),
                };
                cx.notify();
            });
        }));
    }

    fn start_silent_upgrade(&mut self, info: ReleaseInfo, cx: &mut Context<Self>) {
        self.update_state = UpdateState::Downloading;
        cx.notify();

        self._update_task = Some(cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { win_ext::download_and_run_silent_upgrade(&info) })
                .await;

            let _ = this.update(cx, |win, cx| {
                win.update_state = match res {
                    Ok(()) => UpdateState::Launched,
                    Err(e) => UpdateState::Failed(format!("{}", e)),
                };
                cx.notify();
            });
        }));
    }

    fn copy_repo_url(&mut self, cx: &mut Context<Self>) {
        let snap = self.snapshot(cx);
        let s = tr(snap.language);
        cx.write_to_clipboard(ClipboardItem::new_string(GITHUB_REPO_URL.to_string()));
        self.show_banner(s.settings_copied_url, cx);
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        if key == "escape" || (ctrl && key == "w") {
            window.remove_window();
        }
    }

    fn render_sidebar(
        &self,
        theme: Theme,
        s: Strings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let nav_items = [
            (SettingsTab::General, "icons/settings.svg", s.settings_tab_general),
            (SettingsTab::FileAssociations, "icons/open.svg", s.settings_tab_assoc),
            (SettingsTab::Shortcuts, "icons/help.svg", s.settings_tab_shortcuts),
            (SettingsTab::About, "icons/info.svg", s.settings_tab_about),
        ];

        div()
            .w(px(196.0))
            .h_full()
            .flex_shrink_0()
            .bg(theme.toolbar_bg)
            .border_r_1()
            .border_color(theme.border)
            .p(px(12.0))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    // App brand header
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                img("icons/app_logo.png")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(6.0)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(theme.text)
                                            .child("Simage"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .child(format!("v{}", APP_VERSION)),
                                    ),
                            ),
                    )
                    // Navigation items
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .children(nav_items.into_iter().enumerate().map(
                                |(idx, (tab, icon, label))| {
                                    let active = self.active_tab == tab;
                                    let bg = if active {
                                        theme.accent_soft
                                    } else {
                                        gpui::rgba(0x00000000).into()
                                    };
                                    let fg = if active { theme.accent } else { theme.text };
                                    let hover_bg = if active {
                                        theme.accent_soft
                                    } else {
                                        theme.surface_hover
                                    };

                                    div()
                                        .id(("settings-nav", idx))
                                        .w_full()
                                        .px(px(10.0))
                                        .py(px(8.0))
                                        .rounded(px(7.0))
                                        .bg(bg)
                                        .hover(move |st| st.bg(hover_bg))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(9.0))
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_tab(tab, cx);
                                        }))
                                        .child(svg().path(icon).size(px(15.0)).text_color(fg))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(if active {
                                                    gpui::FontWeight::SEMIBOLD
                                                } else {
                                                    gpui::FontWeight::MEDIUM
                                                })
                                                .text_color(fg)
                                                .child(label),
                                        )
                                },
                            )),
                    ),
            )
            // Sidebar footer
            .child(
                div()
                    .px(px(8.0))
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child("Ctrl+, · Esc"),
            )
    }

    fn render_general_tab(
        &self,
        snap: &ViewerSnapshot,
        theme: Theme,
        s: Strings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let intervals = [1u64, 2, 3, 5, 10];

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(section_title(s.settings_tab_general, theme))
            // Language Card
            .child(
                setting_card(theme)
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(s.settings_language_label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child(s.settings_language_desc),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .child(
                                seg_btn("lang-zh", "简体中文", snap.language == Language::Zh, theme)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_language(Language::Zh, window, cx)
                                    })),
                            )
                            .child(
                                seg_btn("lang-en", "English", snap.language == Language::En, theme)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.set_language(Language::En, window, cx)
                                    })),
                            ),
                    ),
            )
            // Theme Card
            .child(
                setting_card(theme)
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(s.settings_theme_label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child(s.settings_theme_desc),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .child(
                                seg_btn(
                                    "theme-dark",
                                    s.theme_dark,
                                    snap.theme_mode == ThemeMode::Dark,
                                    theme,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_theme(ThemeMode::Dark, window, cx)
                                })),
                            )
                            .child(
                                seg_btn(
                                    "theme-light",
                                    s.theme_light,
                                    snap.theme_mode == ThemeMode::Light,
                                    theme,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_theme(ThemeMode::Light, window, cx)
                                })),
                            ),
                    ),
            )
            // Interface & Viewing toggles card
            .child(
                setting_card(theme)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(s.settings_interface_section),
                    )
                    .child(
                        toggle_row(
                            "toggle-toolbar",
                            s.settings_show_toolbar,
                            snap.show_toolbar,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_toolbar(cx))),
                    )
                    .child(
                        toggle_row(
                            "toggle-gallery",
                            s.settings_show_gallery,
                            snap.show_gallery,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_gallery(cx))),
                    )
                    .child(
                        toggle_row(
                            "toggle-checker",
                            s.settings_show_checkerboard,
                            snap.show_checkerboard,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_checkerboard(cx))),
                    )
                    .child(
                        toggle_row(
                            "toggle-topmost",
                            s.settings_always_on_top,
                            snap.always_on_top,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_always_on_top(cx))),
                    )
                    .child(
                        toggle_row(
                            "toggle-frameless",
                            s.settings_frameless_mode,
                            snap.frameless_mode,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_frameless_mode(cx))),
                    )
                    .child(
                        toggle_row(
                            "toggle-zoom-lock",
                            s.settings_zoom_locked,
                            snap.zoom_locked,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_zoom_locked(cx))),
                    )
                    .child(div().h(px(1.0)).bg(theme.border))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text)
                                    .child(s.settings_slideshow_interval),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(5.0))
                                    .children(intervals.into_iter().map(|sec| {
                                        let active = snap.slideshow_interval_secs == sec;
                                        div()
                                            .id(("slide-int", sec as usize))
                                            .px(px(9.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .bg(if active {
                                                theme.accent_soft
                                            } else {
                                                theme.surface
                                            })
                                            .text_color(if active {
                                                theme.accent
                                            } else {
                                                theme.text
                                            })
                                            .text_xs()
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_slideshow_interval(sec, cx);
                                            }))
                                            .child(format!("{}s", sec))
                                    })),
                            ),
                    ),
            )
            // Codecs & Plugins Card (AVIF built-in + HEIC/HEIF dual-mode plugin)
            .child({
                let heif_status = heif_codec::plugin_status();
                let heif_status_label = match &heif_status {
                    HeifPluginStatus::Bundled(_) => s.settings_codec_heif_bundled,
                    HeifPluginStatus::Installed(_) => s.settings_codec_heif_installed,
                    HeifPluginStatus::NotInstalled => s.settings_codec_heif_missing,
                };
                let is_installed_user = matches!(heif_status, HeifPluginStatus::Installed(_));
                let is_missing = matches!(heif_status, HeifPluginStatus::NotInstalled);
                let installing = snap.installing_heif_plugin;

                setting_card(theme)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(s.settings_codecs_section),
                    )
                    // AVIF row
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text)
                                    .child(s.settings_codec_avif),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(5.0))
                                    .bg(theme.accent_soft)
                                    .text_xs()
                                    .text_color(theme.accent)
                                    .child(s.settings_codec_avif_status),
                            ),
                    )
                    // HEIC / HEIF row
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text)
                                    .child(s.settings_codec_heif),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(5.0))
                                            .bg(if is_missing {
                                                theme.surface
                                            } else {
                                                theme.accent_soft
                                            })
                                            .text_xs()
                                            .text_color(if is_missing {
                                                theme.text_muted
                                            } else {
                                                theme.accent
                                            })
                                            .child(heif_status_label),
                                    )
                                    .when(is_missing, |el| {
                                        el.child(
                                            div()
                                                .id("settings-heif-install")
                                                .px(px(10.0))
                                                .py(px(4.0))
                                                .rounded(px(5.0))
                                                .bg(if installing {
                                                    theme.surface
                                                } else {
                                                    theme.accent
                                                })
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(if installing {
                                                    theme.text_muted
                                                } else {
                                                    gpui::white()
                                                })
                                                .cursor(if installing {
                                                    CursorStyle::Arrow
                                                } else {
                                                    CursorStyle::PointingHand
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.install_heif_plugin(cx);
                                                }))
                                                .child(if installing {
                                                    s.heif_installing
                                                } else {
                                                    s.settings_codec_install
                                                }),
                                        )
                                    })
                                    .when(is_installed_user, |el| {
                                        el.child(
                                            div()
                                                .id("settings-heif-uninstall")
                                                .px(px(9.0))
                                                .py(px(4.0))
                                                .rounded(px(5.0))
                                                .bg(theme.surface)
                                                .hover(move |st| st.bg(theme.surface_hover))
                                                .text_xs()
                                                .text_color(theme.danger)
                                                .cursor(CursorStyle::PointingHand)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.uninstall_heif_plugin(cx);
                                                }))
                                                .child(s.settings_codec_uninstall),
                                        )
                                    }),
                            ),
                    )
            })
            .into_any_element()
    }

    fn render_assoc_tab(
        &self,
        snap: &ViewerSnapshot,
        theme: Theme,
        s: Strings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected_count = snap.associated_extensions.len();
        let total_count = DEFAULT_ASSOCIATED_EXTENSIONS.len();

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(section_title(s.settings_tab_assoc, theme))
            // Card 1: Image File Associations
            .child(
                setting_card(theme)
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(s.settings_assoc_formats_title),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(theme.surface)
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .child(format!("{} / {}", selected_count, total_count)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id("assoc-select-all")
                                            .px(px(9.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .bg(theme.surface)
                                            .hover(move |st| st.bg(theme.surface_hover))
                                            .text_xs()
                                            .text_color(theme.text)
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.select_all_extensions(cx)
                                            }))
                                            .child(s.settings_assoc_select_all),
                                    )
                                    .child(
                                        div()
                                            .id("assoc-clear-all")
                                            .px(px(9.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .bg(theme.surface)
                                            .hover(move |st| st.bg(theme.surface_hover))
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.clear_all_extensions(cx)
                                            }))
                                            .child(s.settings_assoc_clear_all),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(s.settings_assoc_desc),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(DEFAULT_ASSOCIATED_EXTENSIONS.iter().enumerate().map(
                                |(idx, &ext)| {
                                    let checked = snap
                                        .associated_extensions
                                        .iter()
                                        .any(|e| e.eq_ignore_ascii_case(ext));
                                    div()
                                        .id(("assoc-ext", idx))
                                        .px(px(9.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .bg(if checked {
                                            theme.accent_soft
                                        } else {
                                            theme.surface
                                        })
                                        .border_1()
                                        .border_color(if checked {
                                            theme.accent
                                        } else {
                                            theme.border
                                        })
                                        .text_xs()
                                        .font_weight(if checked {
                                            gpui::FontWeight::SEMIBOLD
                                        } else {
                                            gpui::FontWeight::NORMAL
                                        })
                                        .text_color(if checked {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        })
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_extension(ext, cx);
                                        }))
                                        .child(format!(
                                            "{} {}",
                                            if checked { "✓" } else { "○" },
                                            ext.trim_start_matches('.').to_ascii_uppercase()
                                        ))
                                },
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(8.0))
                            .pt(px(4.0))
                            .child(
                                div()
                                    .id("settings-register-assoc")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(theme.accent)
                                    .text_color(gpui::white())
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.register_associations(cx)
                                    }))
                                    .child(s.settings_assoc_apply),
                            )
                            .child(
                                div()
                                    .id("settings-unregister-assoc")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(theme.surface)
                                    .hover(move |st| st.bg(theme.surface_hover))
                                    .text_color(theme.text_muted)
                                    .text_xs()
                                    .text_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.unregister_associations(cx)
                                    }))
                                    .child(s.settings_assoc_remove),
                            )
                            .child(
                                div()
                                    .id("settings-default-apps")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .hover(move |st| st.bg(theme.surface_hover))
                                    .text_xs()
                                    .text_color(theme.accent)
                                    .text_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(|_, _, _| win_ext::open_windows_default_apps())
                                    .child(s.settings_assoc_default_apps),
                            ),
                    ),
            )
            // Card 2: Windows Explorer Context Menu (separate from File Associations)
            .child(
                setting_card(theme)
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(s.settings_context_menu_title),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(s.settings_context_menu_desc),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(8.0))
                            .pt(px(2.0))
                            .child(
                                div()
                                    .id("settings-register-ctx-menu")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(theme.accent)
                                    .text_color(gpui::white())
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.register_context_menu(cx)
                                    }))
                                    .child(s.settings_context_menu_register),
                            )
                            .child(
                                div()
                                    .id("settings-unregister-ctx-menu")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(theme.surface)
                                    .hover(move |st| st.bg(theme.surface_hover))
                                    .text_color(theme.text_muted)
                                    .text_xs()
                                    .text_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.unregister_context_menu(cx)
                                    }))
                                    .child(s.settings_context_menu_remove),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_shortcuts_tab(
        &self,
        snap: &ViewerSnapshot,
        theme: Theme,
        s: Strings,
    ) -> AnyElement {
        let shortcuts = shortcuts_list(snap.language);

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(section_title(s.settings_tab_shortcuts, theme))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(s.settings_shortcuts_desc),
            )
            .child(
                setting_card(theme)
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .children(shortcuts.into_iter().map(|(keys, desc)| {
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .gap(px(12.0))
                            .py(px(3.0))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(5.0))
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_xs()
                                    .text_color(theme.accent)
                                    .child(keys),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(theme.text)
                                    .text_right()
                                    .child(desc),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_about_tab(
        &self,
        theme: Theme,
        s: Strings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_checking = matches!(
            self.update_state,
            UpdateState::Checking | UpdateState::Downloading
        );

        let update_status_el: AnyElement = match &self.update_state {
            UpdateState::Idle => div().into_any_element(),
            UpdateState::Checking => div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(s.settings_checking_update)
                .into_any_element(),
            UpdateState::Downloading => div()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .bg(theme.surface)
                .text_xs()
                .text_color(theme.accent)
                .child(s.settings_updating)
                .into_any_element(),
            UpdateState::Launched => div()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .bg(theme.accent_soft)
                .text_xs()
                .text_color(theme.accent)
                .child(format!("✓ {}", s.settings_update_launched))
                .into_any_element(),
            UpdateState::UpToDate { latest_tag } => div()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .bg(theme.surface)
                .text_xs()
                .text_color(theme.accent)
                .child(format!("✓ {} ({})", s.settings_update_latest, latest_tag))
                .into_any_element(),
            UpdateState::UpdateAvailable(info) => {
                let url = info.html_url.clone();
                let can_install = info.installer_url.is_some();
                let install_info = info.clone();
                div()
                    .p(px(10.0))
                    .rounded(px(7.0))
                    .bg(theme.accent_soft)
                    .border_1()
                    .border_color(theme.accent)
                    .flex()
                    .flex_row()
                    .justify_between()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme.accent)
                                    .child(format!(
                                        "{}: {}",
                                        s.settings_update_available, info.tag_name
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child(info.summary.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .when(can_install, |row| {
                                row.child(
                                    div()
                                        .id("silent-upgrade-btn")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(theme.accent)
                                        .text_color(gpui::white())
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.start_silent_upgrade(install_info.clone(), cx);
                                        }))
                                        .child(s.settings_update_install),
                                )
                            })
                            .child(
                                div()
                                    .id("open-release-btn")
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_color(theme.text)
                                    .text_xs()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(move |_, _, _| win_ext::open_url_in_browser(&url))
                                    .child(s.settings_update_download),
                            ),
                    )
                    .into_any_element()
            }
            UpdateState::Failed(err) => div()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .bg(theme.surface)
                .text_xs()
                .text_color(theme.danger)
                .child(format!("{}: {}", s.settings_update_failed, err))
                .into_any_element(),
        };

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(section_title(s.settings_tab_about, theme))
            // App identity card
            .child(
                setting_card(theme)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        img("icons/app_logo.png")
                            .w(px(56.0))
                            .h(px(56.0))
                            .rounded(px(12.0)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme.text)
                                    .child("Simage"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child(format!(
                                        "{}: v{}   •   {}: MITNC-1.0",
                                        s.settings_about_version,
                                        APP_VERSION,
                                        s.settings_about_license
                                    )),
                            ),
                    ),
            )
            // Software Update Card
            .child(
                setting_card(theme)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(s.settings_check_update),
                            )
                            .child(
                                div()
                                    .id("btn-check-update")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(if is_checking {
                                        theme.surface
                                    } else {
                                        theme.accent
                                    })
                                    .text_color(if is_checking {
                                        theme.text_muted
                                    } else {
                                        gpui::white()
                                    })
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .cursor(if is_checking {
                                        CursorStyle::Arrow
                                    } else {
                                        CursorStyle::PointingHand
                                    })
                                    .when(!is_checking, |el| {
                                        el.on_click(cx.listener(|this, _, _, cx| {
                                            this.check_for_updates(cx)
                                        }))
                                    })
                                    .child(s.settings_check_update),
                            ),
                    )
                    .child(update_status_el),
            )
            // Open-Source Repository Card
            .child(
                setting_card(theme)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                svg()
                                    .path("icons/github.svg")
                                    .size(px(16.0))
                                    .text_color(theme.text),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(s.settings_about_repo),
                            ),
                    )
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(6.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(theme.accent)
                            .child(GITHUB_REPO_URL),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("about-open-github")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(theme.accent)
                                    .text_color(gpui::white())
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(|_, _, _| win_ext::open_url_in_browser(GITHUB_REPO_URL))
                                    .child(s.settings_open_repo),
                            )
                            .child(
                                div()
                                    .id("about-copy-github")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(theme.surface)
                                    .hover(move |st| st.bg(theme.surface_hover))
                                    .text_color(theme.text)
                                    .text_xs()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.copy_repo_url(cx)
                                    }))
                                    .child(s.settings_copy_repo),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn section_title(title: &'static str, theme: Theme) -> impl IntoElement {
    div()
        .text_base()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.text)
        .pb(px(6.0))
        .border_b_1()
        .border_color(theme.border)
        .child(title)
}

fn setting_card(theme: Theme) -> gpui::Div {
    div()
        .w_full()
        .p(px(14.0))
        .rounded(px(10.0))
        .bg(theme.panel_bg)
        .border_1()
        .border_color(theme.border)
}

fn seg_btn(
    id: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(if active {
            theme.accent
        } else {
            theme.surface
        })
        .text_color(if active { gpui::white() } else { theme.text })
        .text_xs()
        .font_weight(gpui::FontWeight::MEDIUM)
        .cursor(CursorStyle::PointingHand)
        .child(label.into())
}

fn toggle_row(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    theme: Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w_full()
        .py(px(4.0))
        .flex()
        .flex_row()
        .justify_between()
        .items_center()
        .cursor(CursorStyle::PointingHand)
        .child(div().text_xs().text_color(theme.text).child(label))
        .child(
            div()
                .w(px(36.0))
                .h(px(20.0))
                .rounded(px(999.0))
                .p(px(2.0))
                .bg(if enabled {
                    theme.accent
                } else {
                    theme.surface
                })
                .border_1()
                .border_color(if enabled { theme.accent } else { theme.border })
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .when(!enabled, |el| el.justify_start())
                .child(
                    div()
                        .w(px(14.0))
                        .h(px(14.0))
                        .rounded(px(999.0))
                        .bg(gpui::white()),
                ),
        )
}

impl Render for SettingsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = self.snapshot(cx);
        let theme = Theme::from_mode(snap.theme_mode);
        let s = tr(snap.language);

        let content: AnyElement = match self.active_tab {
            SettingsTab::General => self.render_general_tab(&snap, theme, s, cx),
            SettingsTab::FileAssociations => self.render_assoc_tab(&snap, theme, s, cx),
            SettingsTab::Shortcuts => self.render_shortcuts_tab(&snap, theme, s),
            SettingsTab::About => self.render_about_tab(theme, s, cx),
        };

        div()
            .id("simage-settings-root")
            .track_focus(&self.focus_handle)
            .focusable()
            .size_full()
            .flex()
            .flex_row()
            .bg(theme.canvas_bg)
            .text_color(theme.text)
            .font_family(".SystemUIFont")
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(self.render_sidebar(theme, s, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("settings-content-scroll")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(22.0))
                            .child(content),
                    )
                    .when_some(self.status_banner.clone(), |el, msg| {
                        el.child(
                            div()
                                .absolute()
                                .bottom(px(14.0))
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(999.0))
                                        .bg(theme.overlay_bg)
                                        .border_1()
                                        .border_color(theme.border)
                                        .text_color(gpui::white())
                                        .text_xs()
                                        .shadow_md()
                                        .child(msg),
                                ),
                        )
                    }),
            )
    }
}
