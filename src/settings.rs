//! In-window modal settings overlay (ViewRS-style single-window overlay, zero extra Win32 windows).

use crate::config::DEFAULT_ASSOCIATED_EXTENSIONS;
use crate::heif_codec::{self, HeifPluginStatus};
use crate::i18n::{Language, Strings, shortcuts_list};
use crate::theme::{Theme, ThemeMode};
use crate::viewer::{GITHUB_REPO_URL, ImageViewer};
use crate::win_ext::{self, ReleaseInfo};
use gpui::{
    AnyElement, Context, CursorStyle, IntoElement, MouseButton, Pixels, SharedString, Size, Task,
    div, img, prelude::*, px, rgba, svg,
};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/lovebai/Simage/releases/latest";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    FileAssociations,
    Shortcuts,
    About,
}

#[derive(Debug, Clone, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate {
        latest_tag: String,
    },
    UpdateAvailable(ReleaseInfo),
    Downloading,
    Launched,
    Failed(String),
}

#[derive(Default)]
pub struct SettingsModalState {
    pub open: bool,
    pub active_tab: SettingsTab,
    pub update_state: UpdateState,
    pub _update_task: Option<Task<()>>,
}

pub fn render_settings_overlay(
    viewer: &ImageViewer,
    vp: Size<Pixels>,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let modal_w = (f32::from(vp.width) - 48.0).clamp(440.0, 800.0);
    let modal_h = (f32::from(vp.height) - 48.0).clamp(320.0, 560.0);
    let overlay_bg = match theme.mode {
        ThemeMode::Dark => rgba(0x000000aa),
        ThemeMode::Light => rgba(0x00000055),
    };

    let active_tab = viewer.settings_modal.active_tab;
    let tab_content = match active_tab {
        SettingsTab::General => render_general_tab(viewer, theme, s, cx),
        SettingsTab::FileAssociations => render_assoc_tab(viewer, theme, s, cx),
        SettingsTab::Shortcuts => render_shortcuts_tab(viewer, theme, s),
        SettingsTab::About => render_about_tab(viewer, theme, s, cx),
    };

    let tab_title = match active_tab {
        SettingsTab::General => s.settings_tab_general,
        SettingsTab::FileAssociations => s.settings_tab_assoc,
        SettingsTab::Shortcuts => s.settings_tab_shortcuts,
        SettingsTab::About => s.settings_tab_about,
    };

    let has_update = matches!(
        viewer.settings_modal.update_state,
        UpdateState::UpdateAvailable(_)
    );

    let panel = div()
        .id("settings-modal-panel")
        .w(px(modal_w))
        .h(px(modal_h))
        .rounded(px(12.0))
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .overflow_hidden()
        .flex()
        .flex_row()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(render_sidebar(active_tab, has_update, theme, s, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                // Header bar with title & close button
                .child(
                    div()
                        .h(px(48.0))
                        .px(px(20.0))
                        .border_b_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(tab_title),
                        )
                        .child(
                            div()
                                .id("settings-modal-close")
                                .w(px(26.0))
                                .h(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |st| st.bg(theme.surface_hover).text_color(theme.text))
                                .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx)))
                                .child("✕"),
                        ),
                )
                // Scrollable body
                .child(
                    div()
                        .id("settings-modal-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(20.0))
                        .child(tab_content),
                ),
        );

    div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(overlay_bg)
        .flex()
        .items_center()
        .justify_center()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.close_settings(cx);
            }),
        )
        .child(panel)
}

fn render_sidebar(
    active_tab: SettingsTab,
    has_update: bool,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> impl IntoElement {
    let mut nav_items: Vec<(SettingsTab, &'static str, &'static str, bool)> = vec![(
        SettingsTab::General,
        "icons/settings.svg",
        s.settings_tab_general,
        false,
    )];
    if cfg!(target_os = "windows") {
        nav_items.push((
            SettingsTab::FileAssociations,
            "icons/open.svg",
            s.settings_tab_assoc,
            false,
        ));
    }
    nav_items.push((
        SettingsTab::Shortcuts,
        "icons/help.svg",
        s.settings_tab_shortcuts,
        false,
    ));
    nav_items.push((
        SettingsTab::About,
        "icons/info.svg",
        s.settings_tab_about,
        has_update,
    ));

    div()
        .w(px(186.0))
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
                                .w(px(26.0))
                                .h(px(26.0))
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
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .children(nav_items.into_iter().enumerate().map(
                            |(idx, (tab, icon, label, show_dot))| {
                                let active = active_tab == tab;
                                let bg = if active {
                                    theme.accent_soft
                                } else {
                                    rgba(0x00000000).into()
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
                                    .justify_between()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.settings_modal.active_tab = tab;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(9.0))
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
                                            ),
                                    )
                                    .when(show_dot, |el| {
                                        el.child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded(px(999.0))
                                                .bg(theme.accent),
                                        )
                                    })
                            },
                        )),
                ),
        )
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
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> AnyElement {
    let intervals = [1u64, 2, 3, 5, 10];

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(14.0))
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
                            seg_btn("lang-zh", "简体中文", viewer.language == Language::Zh, theme)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.language != Language::Zh {
                                        this.toggle_language(cx);
                                    }
                                })),
                        )
                        .child(
                            seg_btn("lang-en", "English", viewer.language == Language::En, theme)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.language != Language::En {
                                        this.toggle_language(cx);
                                    }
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
                                viewer.theme_mode == ThemeMode::Dark,
                                theme,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.theme_mode != ThemeMode::Dark {
                                    this.toggle_theme(window, cx);
                                }
                            })),
                        )
                        .child(
                            seg_btn(
                                "theme-light",
                                s.theme_light,
                                viewer.theme_mode == ThemeMode::Light,
                                theme,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.theme_mode != ThemeMode::Light {
                                    this.toggle_theme(window, cx);
                                }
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
                        viewer.show_toolbar,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.settings_toggle_toolbar(cx))),
                )
                .child(
                    toggle_row(
                        "toggle-gallery",
                        s.settings_show_gallery,
                        viewer.show_gallery,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_gallery(cx))),
                )
                .child(
                    toggle_row(
                        "toggle-checker",
                        s.settings_show_checkerboard,
                        viewer.show_checkerboard,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_checkerboard(cx))),
                )
                .when(cfg!(target_os = "windows"), |el| {
                    el.child(
                        toggle_row(
                            "toggle-topmost",
                            s.settings_always_on_top,
                            viewer.always_on_top,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_always_on_top(window, cx)
                        })),
                    )
                    .child(
                        toggle_row(
                            "toggle-frameless",
                            s.settings_frameless_mode,
                            viewer.frameless_mode,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_frameless(window, cx)
                        })),
                    )
                })
                .child(
                    toggle_row(
                        "toggle-zoom-lock",
                        s.settings_zoom_locked,
                        viewer.zoom_locked,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_zoom_lock(cx))),
                )
                .child(
                    toggle_row(
                        "toggle-open-last-file",
                        s.settings_open_last_file,
                        viewer.open_last_file,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_open_last_file(cx))),
                )
                .child(
                    toggle_row(
                        "toggle-remember-window-size",
                        s.settings_remember_window_size,
                        viewer.remember_window_size,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_remember_window_size(window, cx)
                    })),
                )
                .child(
                    toggle_row(
                        "toggle-ignore-hidden-files",
                        s.settings_ignore_hidden_files,
                        viewer.ignore_hidden_files,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_ignore_hidden_files(window, cx)
                    })),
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
                                    let active = viewer.slideshow_interval_secs == sec;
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
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.set_slideshow_interval(sec, Some(window), cx);
                                        }))
                                        .child(format!("{}s", sec))
                                })),
                        ),
                ),
        )
        // Codecs & Plugins Card
        .child({
            let heif_status = heif_codec::plugin_status();
            let heif_status_label = match &heif_status {
                HeifPluginStatus::Bundled(_) => s.settings_codec_heif_bundled,
                HeifPluginStatus::Installed(_) => s.settings_codec_heif_installed,
                HeifPluginStatus::NotInstalled => s.settings_codec_heif_missing,
            };
            let is_installed_user = matches!(heif_status, HeifPluginStatus::Installed(_));
            let is_missing = matches!(heif_status, HeifPluginStatus::NotInstalled);
            let installing = viewer.installing_heif_plugin;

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
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.install_heif_plugin(window, cx);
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
                                                this.settings_uninstall_heif_plugin(cx);
                                            }))
                                            .child(s.settings_codec_uninstall),
                                    )
                                }),
                        ),
                )
        })
        // Configuration Backup / Restore / Reset Card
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
                        .child(s.settings_config_section),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(s.settings_config_desc),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .pt(px(2.0))
                        .child(
                            div()
                                .id("settings-config-backup")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.accent)
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(gpui::white())
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.settings_backup_config(window, cx);
                                }))
                                .child(s.settings_config_backup),
                        )
                        .child(
                            div()
                                .id("settings-config-restore")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .hover(move |st| st.bg(theme.surface_hover))
                                .text_xs()
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.settings_restore_config(window, cx);
                                }))
                                .child(s.settings_config_restore),
                        )
                        .child(
                            div()
                                .id("settings-config-reset")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .hover(move |st| st.bg(theme.surface_hover))
                                .text_xs()
                                .text_color(theme.danger)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.settings_reset_default_config(window, cx);
                                }))
                                .child(s.settings_config_reset),
                        ),
                ),
        )
        .into_any_element()
}

fn render_assoc_tab(
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> AnyElement {
    let is_msix = win_ext::is_packaged_msix();
    let selected_count = viewer.config.associated_extensions.len();
    let total_count = DEFAULT_ASSOCIATED_EXTENSIONS.len();

    let assoc_card = if is_msix {
        setting_card(theme)
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(s.settings_assoc_formats_title),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(s.settings_assoc_msix_desc),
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
                            .id("settings-default-apps")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(6.0))
                            .bg(theme.accent)
                            .text_color(gpui::white())
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_center()
                            .cursor(CursorStyle::PointingHand)
                            .on_click(|_, _, _| win_ext::open_windows_default_apps())
                            .child(s.settings_assoc_default_apps),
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
                                this.settings_unregister_associations(cx)
                            }))
                            .child(s.settings_assoc_remove),
                    ),
            )
    } else {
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
                                        this.settings_select_all_extensions(cx)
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
                                        this.settings_clear_all_extensions(cx)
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
                            let checked = viewer
                                .config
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
                                    this.settings_toggle_extension(ext, cx);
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
                                this.settings_register_associations(cx)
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
                                this.settings_unregister_associations(cx)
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
            )
    };

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // Card 1: Image File Associations
        .child(assoc_card)
        // Card 2: Windows Explorer Context Menu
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
                                    this.settings_register_context_menu(cx)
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
                                    this.settings_unregister_context_menu(cx)
                                }))
                                .child(s.settings_context_menu_remove),
                        ),
                ),
        )
        .into_any_element()
}

fn render_shortcuts_tab(viewer: &ImageViewer, theme: Theme, s: Strings) -> AnyElement {
    let shortcuts = shortcuts_list(viewer.language);

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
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
    viewer: &ImageViewer,
    theme: Theme,
    s: Strings,
    cx: &mut Context<ImageViewer>,
) -> AnyElement {
    let is_checking = matches!(
        viewer.settings_modal.update_state,
        UpdateState::Checking | UpdateState::Downloading
    );

    let update_status_el: AnyElement = match &viewer.settings_modal.update_state {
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
                                        this.settings_start_silent_upgrade(
                                            install_info.clone(),
                                            cx,
                                        );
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
        .gap(px(14.0))
        // App identity card
        .child(
            setting_card(theme)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .child(
                    img("icons/app_logo.png")
                        .w(px(52.0))
                        .h(px(52.0))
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
                                    "{}: v{}   •   {}: GPL-3.0",
                                    s.settings_about_version, APP_VERSION, s.settings_about_license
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
                                        this.settings_check_for_updates(cx)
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
                                    this.settings_copy_repo_url(cx)
                                }))
                                .child(s.settings_copy_repo),
                        ),
                ),
        )
        .into_any_element()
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
