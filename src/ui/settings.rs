use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, ParentElement as _, ScrollHandle, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

pub type SettingsCallback = std::rc::Rc<dyn Fn(SettingsChange, &mut Window, &mut App)>;

use crate::i18n::{Language, LanguagePref, tr, trf};
use crate::platform::format_hotkey_display;
use crate::store::{AppearancePref, Settings};
use crate::ui::theme::{Palette, footer_hint, icon, kbd, section_label, shortcut_hint};

#[derive(Clone, Debug)]
pub enum SettingsChange {
    AlwaysOnTop(bool),
    ShowMenuBar(bool),
    EscapeLosesFocus(bool),
    FormatBar(bool),
    Appearance(AppearancePref),
    Language(LanguagePref),
    Zoom(i32),
    ApplyHotkeys {
        toggle: String,
        create: String,
        search: String,
        capture: String,
    },
    DoubleShiftCapture(bool),
    OpenAccessibilitySettings,
    ChooseFolder,
    OpenFolder,
    OpenTrash,
    EmptyTrash,
    SetupProtocol,
    AutoCheckUpdates(bool),
    CheckUpdates,
    DownloadUpdate,
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    settings: &Settings,
    toggle_input: &Entity<InputState>,
    create_input: &Entity<InputState>,
    search_input: &Entity<InputState>,
    capture_input: &Entity<InputState>,
    accessibility_trusted: bool,
    status_message: Option<&str>,
    folder_display: &str,
    trash_count: usize,
    available_update: Option<&str>,
    checking_updates: bool,
    scroll: &ScrollHandle,
    lang: Language,
    p: &Palette,
    on_change: SettingsCallback,
    _cx: &App,
) -> Div {
    let header = h_flex()
        .w_full()
        .px_4()
        .py_3()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(p.border)
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(icon(IconName::Settings, p.muted).size_4())
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .text_color(p.text)
                        .child(tr(lang, "Settings")),
                ),
        )
        .child(kbd("esc", p));

    let mut body = v_flex()
        .id("settings-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .p_4()
        .gap_2();

    body = body
        .child(section_label(tr(lang, "Global Hotkeys"), p))
        .child(
            v_flex()
                .w_full()
                .rounded(px(8.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .p_3()
                .gap_3()
                .child(hotkey_row(
                    tr(lang, "Toggle Notes Window"),
                    toggle_input,
                    &format_hotkey_display(&settings.toggle_hotkey),
                    lang,
                    p,
                ))
                .child(hotkey_row(
                    tr(lang, "Create New Note"),
                    create_input,
                    &format_hotkey_display(&settings.create_hotkey),
                    lang,
                    p,
                ))
                .child(hotkey_row(
                    tr(lang, "Search Notes"),
                    search_input,
                    &format_hotkey_display(&settings.search_hotkey),
                    lang,
                    p,
                ))
                .child(hotkey_row(
                    tr(lang, "Capture Selection to Inbox"),
                    capture_input,
                    &format_hotkey_display(&settings.capture_hotkey),
                    lang,
                    p,
                ))
                .child(
                    h_flex().justify_end().child(
                        Button::new("apply-hotkeys")
                            .primary()
                            .compact()
                            .small()
                            .label(tr(lang, "Save Hotkeys"))
                            .on_click({
                                let on_change = on_change.clone();
                                let toggle_input = toggle_input.clone();
                                let create_input = create_input.clone();
                                let search_input = search_input.clone();
                                let capture_input = capture_input.clone();
                                move |_, window, cx| {
                                    let toggle = toggle_input.read(cx).value().to_string();
                                    let create = create_input.read(cx).value().to_string();
                                    let search = search_input.read(cx).value().to_string();
                                    let capture = capture_input.read(cx).value().to_string();
                                    on_change(
                                        SettingsChange::ApplyHotkeys {
                                            toggle,
                                            create,
                                            search,
                                            capture,
                                        },
                                        window,
                                        cx,
                                    );
                                }
                            }),
                    ),
                ),
        );

    let mut capture_card = v_flex()
        .w_full()
        .rounded(px(8.))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .px_3()
        .py_1()
        .child(toggle_row(
            "set-double-shift-capture",
            tr(lang, "Double-tap Left Shift to Capture"),
            tr(
                lang,
                "Capture selected text by quickly pressing Left Shift twice",
            ),
            settings.double_shift_capture,
            p,
            {
                let on_change = on_change.clone();
                move |checked, window, cx| {
                    on_change(SettingsChange::DoubleShiftCapture(checked), window, cx)
                }
            },
        ));
    if cfg!(target_os = "macos") {
        capture_card = capture_card.child(div().h(px(1.)).bg(p.border)).child(
            h_flex()
                .w_full()
                .py_2()
                .items_center()
                .justify_between()
                .gap_3()
                .child(label_block(
                    tr(lang, "Accessibility Access"),
                    if accessibility_trusted {
                        tr(lang, "Granted — selection capture is ready")
                    } else {
                        tr(
                            lang,
                            "Required to read selected text and detect double-Shift",
                        )
                    },
                    p,
                ))
                .child(
                    Button::new("settings-open-accessibility")
                        .outline()
                        .compact()
                        .small()
                        .label(tr(lang, "Open System Settings"))
                        .on_click({
                            let on_change = on_change.clone();
                            move |_, w, cx| {
                                on_change(SettingsChange::OpenAccessibilitySettings, w, cx)
                            }
                        }),
                ),
        );
    }
    body = body
        .child(section_label(tr(lang, "Selection Capture"), p))
        .child(capture_card);

    body = body
        .child(section_label(tr(lang, "Notes Window"), p))
        .child(
            v_flex()
                .w_full()
                .rounded(px(8.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .px_3()
                .py_1()
                .child(toggle_row(
                    "set-always-top",
                    tr(lang, "Always on Top"),
                    tr(lang, "Float above other windows and across all Spaces"),
                    settings.always_on_top,
                    p,
                    {
                        let on_change = on_change.clone();
                        move |checked, window, cx| {
                            on_change(SettingsChange::AlwaysOnTop(checked), window, cx)
                        }
                    },
                ))
                .child(div().h(px(1.)).bg(p.border))
                .child(toggle_row(
                    "set-menubar",
                    tr(lang, "Show Toggle Button in Menu Bar"),
                    tr(lang, "Quickly show or hide Notes from the macOS menu bar"),
                    settings.show_menu_bar,
                    p,
                    {
                        let on_change = on_change.clone();
                        move |checked, window, cx| {
                            on_change(SettingsChange::ShowMenuBar(checked), window, cx)
                        }
                    },
                ))
                .child(div().h(px(1.)).bg(p.border))
                .child(toggle_row(
                    "set-esc-focus",
                    tr(lang, "Escape Key Loses Focus"),
                    tr(
                        lang,
                        "Pressing Esc unfocuses the window instead of hiding it",
                    ),
                    settings.escape_loses_focus,
                    p,
                    {
                        let on_change = on_change.clone();
                        move |checked, window, cx| {
                            on_change(SettingsChange::EscapeLosesFocus(checked), window, cx)
                        }
                    },
                ))
                .child(div().h(px(1.)).bg(p.border))
                .child(toggle_row(
                    "set-format-bar",
                    tr(lang, "Show Format Bar"),
                    tr(
                        lang,
                        "Display formatting controls at the bottom of the window",
                    ),
                    settings.format_bar_visible,
                    p,
                    {
                        let on_change = on_change.clone();
                        move |checked, window, cx| {
                            on_change(SettingsChange::FormatBar(checked), window, cx)
                        }
                    },
                )),
        );

    body = body.child(section_label(tr(lang, "Appearance"), p)).child(
        v_flex()
            .w_full()
            .rounded(px(8.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .px_3()
            .py_1()
            .child(
                h_flex()
                    .w_full()
                    .py_2()
                    .items_center()
                    .justify_between()
                    .child(label_block(
                        tr(lang, "Theme"),
                        tr(lang, "Follow macOS or force light / dark"),
                        p,
                    ))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(pref_button(
                                "theme-system",
                                tr(lang, "System"),
                                settings.appearance == AppearancePref::System,
                                AppearancePref::System,
                                p,
                                on_change.clone(),
                                SettingsChange::Appearance,
                            ))
                            .child(pref_button(
                                "theme-light",
                                tr(lang, "Light"),
                                settings.appearance == AppearancePref::Light,
                                AppearancePref::Light,
                                p,
                                on_change.clone(),
                                SettingsChange::Appearance,
                            ))
                            .child(pref_button(
                                "theme-dark",
                                tr(lang, "Dark"),
                                settings.appearance == AppearancePref::Dark,
                                AppearancePref::Dark,
                                p,
                                on_change.clone(),
                                SettingsChange::Appearance,
                            )),
                    ),
            )
            .child(div().h(px(1.)).bg(p.border))
            .child(
                h_flex()
                    .w_full()
                    .py_2()
                    .items_center()
                    .justify_between()
                    .child(label_block(
                        tr(lang, "Language"),
                        tr(lang, "Follow macOS or choose a language"),
                        p,
                    ))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(pref_button(
                                "lang-system",
                                tr(lang, "System"),
                                settings.language == LanguagePref::System,
                                LanguagePref::System,
                                p,
                                on_change.clone(),
                                SettingsChange::Language,
                            ))
                            .child(pref_button(
                                "lang-english",
                                "English",
                                settings.language == LanguagePref::English,
                                LanguagePref::English,
                                p,
                                on_change.clone(),
                                SettingsChange::Language,
                            ))
                            .child(pref_button(
                                "lang-chinese",
                                "简体中文",
                                settings.language == LanguagePref::Chinese,
                                LanguagePref::Chinese,
                                p,
                                on_change.clone(),
                                SettingsChange::Language,
                            )),
                    ),
            )
            .child(div().h(px(1.)).bg(p.border))
            .child(
                h_flex()
                    .w_full()
                    .py_2()
                    .items_center()
                    .justify_between()
                    .child(label_block(
                        tr(lang, "Zoom"),
                        &shortcut_hint(tr(lang, "Adjust note text size (⌘+ / ⌘-)")),
                        p,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Button::new("zoom-dec")
                                    .ghost()
                                    .compact()
                                    .small()
                                    .icon(icon(IconName::Minus, p.muted))
                                    .on_click({
                                        let on_change = on_change.clone();
                                        move |_, w, cx| on_change(SettingsChange::Zoom(-10), w, cx)
                                    }),
                            )
                            .child(
                                div()
                                    .w(px(44.))
                                    .text_center()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(p.text)
                                    .child(format!("{}%", settings.zoom_percent)),
                            )
                            .child(
                                Button::new("zoom-inc")
                                    .ghost()
                                    .compact()
                                    .small()
                                    .icon(icon(IconName::Plus, p.muted))
                                    .on_click({
                                        let on_change = on_change.clone();
                                        move |_, w, cx| on_change(SettingsChange::Zoom(10), w, cx)
                                    }),
                            ),
                    ),
            ),
    );

    body = body.child(section_label(tr(lang, "Storage"), p)).child(
        v_flex()
            .w_full()
            .rounded(px(8.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .text_color(p.text)
                                    .child(tr(lang, "Notes Folder")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(folder_display.to_string()),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("open-folder")
                                    .ghost()
                                    .compact()
                                    .small()
                                    .label(tr(lang, "Reveal"))
                                    .on_click({
                                        let on_change = on_change.clone();
                                        move |_, w, cx| on_change(SettingsChange::OpenFolder, w, cx)
                                    }),
                            )
                            .child(
                                Button::new("choose-folder")
                                    .outline()
                                    .compact()
                                    .small()
                                    .label(tr(lang, "Change…"))
                                    .on_click({
                                        let on_change = on_change.clone();
                                        move |_, w, cx| {
                                            on_change(SettingsChange::ChooseFolder, w, cx)
                                        }
                                    }),
                            ),
                    ),
            )
            .child(div().text_xs().text_color(p.subtle).child(tr(
                lang,
                "Saved locally as plain .md files. Fully compatible with Obsidian.",
            ))),
    );

    body = body
        .child(section_label(tr(lang, "Protocol & CLI"), p))
        .child(
            h_flex()
                .w_full()
                .rounded(px(8.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .p_3()
                .items_center()
                .justify_between()
                .child(label_block(
                    "jotling:// · jotling CLI",
                    tr(lang, "Let scripts and AI agents capture notes silently"),
                    p,
                ))
                .child(
                    Button::new("settings-setup-protocol")
                        .outline()
                        .compact()
                        .small()
                        .label(if cfg!(target_os = "macos") {
                            tr(lang, "Install CLI")
                        } else {
                            tr(lang, "Re-register Protocol")
                        })
                        .on_click({
                            let on_change = on_change.clone();
                            move |_, w, cx| on_change(SettingsChange::SetupProtocol, w, cx)
                        }),
                ),
        );

    let update_desc = match available_update {
        Some(v) => trf!(
            lang,
            format!("Version {v} is available"),
            format!("发现新版本 v{v}")
        ),
        None => tr(lang, "Check GitHub Releases for new versions").to_string(),
    };
    let update_button = if checking_updates {
        Button::new("settings-check-updates")
            .outline()
            .compact()
            .small()
            .disabled(true)
            .label(tr(lang, "Checking…"))
    } else if available_update.is_some() {
        Button::new("settings-check-updates")
            .primary()
            .compact()
            .small()
            .label(tr(lang, "Download"))
            .on_click({
                let on_change = on_change.clone();
                move |_, w, cx| on_change(SettingsChange::DownloadUpdate, w, cx)
            })
    } else {
        Button::new("settings-check-updates")
            .outline()
            .compact()
            .small()
            .label(tr(lang, "Check Now"))
            .on_click({
                let on_change = on_change.clone();
                move |_, w, cx| on_change(SettingsChange::CheckUpdates, w, cx)
            })
    };

    body = body
        .child(section_label(tr(lang, "Software Update"), p))
        .child(
            v_flex()
                .w_full()
                .rounded(px(8.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .p_3()
                .gap_2()
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(label_block(
                            &format!("Jotling v{}", env!("CARGO_PKG_VERSION")),
                            &update_desc,
                            p,
                        ))
                        .child(update_button),
                )
                .child(toggle_row(
                    "setting-auto-check-updates",
                    tr(lang, "Automatically check for updates"),
                    tr(lang, "Check once a day in the background"),
                    settings.auto_check_updates,
                    p,
                    {
                        let on_change = on_change.clone();
                        move |checked, w, cx| {
                            on_change(SettingsChange::AutoCheckUpdates(checked), w, cx)
                        }
                    },
                )),
        );

    body = body
        .child(section_label(tr(lang, "Recently Deleted"), p))
        .child(
            h_flex()
                .w_full()
                .rounded(px(8.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .p_3()
                .items_center()
                .justify_between()
                .child(label_block(
                    &trf!(
                        lang,
                        format!("{trash_count} deleted note(s)"),
                        format!("{trash_count} 篇已删除笔记")
                    ),
                    tr(lang, "Notes in Recently Deleted can be restored"),
                    p,
                ))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("settings-open-trash")
                                .ghost()
                                .compact()
                                .small()
                                .label(tr(lang, "Browse"))
                                .on_click({
                                    let on_change = on_change.clone();
                                    move |_, w, cx| on_change(SettingsChange::OpenTrash, w, cx)
                                }),
                        )
                        .when(trash_count > 0, |el| {
                            el.child(
                                Button::new("settings-empty-trash")
                                    .danger()
                                    .compact()
                                    .small()
                                    .label(tr(lang, "Empty…"))
                                    .on_click({
                                        let on_change = on_change.clone();
                                        move |_, w, cx| on_change(SettingsChange::EmptyTrash, w, cx)
                                    }),
                            )
                        }),
                ),
        );

    let footer_left = if let Some(msg) = status_message {
        h_flex()
            .min_w_0()
            .gap_2()
            .items_center()
            .child(icon(IconName::Info, p.accent).size_3p5())
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(p.text)
                    .child(settings_footer_text(Some(msg)).to_string()),
            )
    } else {
        h_flex().min_w_0().child(
            div()
                .text_xs()
                .text_color(p.muted)
                .child(settings_footer_text(None)),
        )
    };

    let footer = h_flex()
        .w_full()
        .gap_2()
        .px_4()
        .py_1p5()
        .items_center()
        .justify_between()
        .border_t_1()
        .border_color(p.border)
        .bg(p.toolbar_bg)
        .child(footer_left)
        .child(footer_hint(tr(lang, "Done"), &["esc"], p));

    v_flex()
        .size_full()
        .bg(p.window_bg)
        .child(header)
        .child(body)
        .child(footer)
}

pub fn settings_footer_text(status: Option<&str>) -> &str {
    status.unwrap_or("Jotling · Built with GPUI")
}

#[allow(clippy::too_many_arguments)]
fn pref_button<T: Copy + 'static>(
    id: &'static str,
    label: &'static str,
    active: bool,
    value: T,
    p: &Palette,
    on_change: SettingsCallback,
    to_change: impl Fn(T) -> SettingsChange + 'static,
) -> Stateful<Div> {
    let mut btn = div()
        .id(id)
        .px_3()
        .py_1()
        .rounded(px(5.))
        .text_xs()
        .font_medium()
        .cursor_pointer()
        .text_color(if active { p.text } else { p.muted })
        .on_click(move |_, window, cx| on_change(to_change(value), window, cx));
    if active {
        btn = btn.bg(p.surface_active);
    } else {
        btn = btn.hover(|s| s.bg(p.surface_hover));
    }
    btn.child(label)
}

fn label_block(title: &str, desc: &str, p: &Palette) -> Div {
    v_flex()
        .min_w_0()
        .child(
            div()
                .text_sm()
                .font_medium()
                .text_color(p.text)
                .child(title.to_string()),
        )
        .child(div().text_xs().text_color(p.muted).child(desc.to_string()))
}

fn toggle_row<F>(
    id: &'static str,
    title: &str,
    desc: &str,
    checked: bool,
    p: &Palette,
    on_toggle: F,
) -> Div
where
    F: Fn(bool, &mut Window, &mut App) + 'static,
{
    h_flex()
        .w_full()
        .py_2()
        .items_center()
        .justify_between()
        .gap_3()
        .child(label_block(title, desc, p))
        .child(
            Switch::new(id)
                .checked(checked)
                .small()
                .on_click(move |value, window, cx| on_toggle(*value, window, cx)),
        )
}

fn hotkey_row(
    label: &str,
    input: &Entity<InputState>,
    display: &str,
    lang: Language,
    p: &Palette,
) -> Div {
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            v_flex()
                .child(
                    div()
                        .text_sm()
                        .font_medium()
                        .text_color(p.text)
                        .child(label.to_string()),
                )
                .child(div().text_xs().text_color(p.subtle).child(trf!(
                    lang,
                    format!("Current: {display}"),
                    format!("当前：{display}")
                ))),
        )
        .child(div().w(px(160.)).child(Input::new(input).small()))
}
