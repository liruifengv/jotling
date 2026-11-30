use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, ParentElement as _, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

pub type SettingsCallback = std::rc::Rc<dyn Fn(SettingsChange, &mut Window, &mut App)>;

use crate::i18n::{Language, LanguagePref, tr, trf};
use crate::platform::format_hotkey_display;
use crate::store::{AppearancePref, Settings};
use crate::ui::theme::{Palette, footer_hint, icon, kbd, section_label};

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
    },
    ChooseFolder,
    OpenFolder,
    OpenTrash,
    EmptyTrash,
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    settings: &Settings,
    toggle_input: &Entity<InputState>,
    create_input: &Entity<InputState>,
    search_input: &Entity<InputState>,
    folder_display: &str,
    trash_count: usize,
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
                                move |_, window, cx| {
                                    let toggle = toggle_input.read(cx).value().to_string();
                                    let create = create_input.read(cx).value().to_string();
                                    let search = search_input.read(cx).value().to_string();
                                    on_change(
                                        SettingsChange::ApplyHotkeys {
                                            toggle,
                                            create,
                                            search,
                                        },
                                        window,
                                        cx,
                                    );
                                }
                            }),
                    ),
                ),
        );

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
                    tr(lang, "Pressing Esc unfocuses the window instead of hiding it"),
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
                    tr(lang, "Display formatting controls at the bottom of the window"),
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

    let option_btn = |id: &'static str, label: &'static str, active: bool, on_click: Box<dyn Fn(&mut Window, &mut App)>| {
        let mut btn = div()
            .id(id)
            .px_3()
            .py_1()
            .rounded(px(5.))
            .text_xs()
            .font_medium()
            .cursor_pointer()
            .text_color(if active { p.text } else { p.muted })
            .on_click(move |_, window, cx| on_click(window, cx));
        if active {
            btn = btn.bg(p.surface_active);
        } else {
            btn = btn.hover(|s| s.bg(p.surface_hover));
        }
        btn.child(label)
    };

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
                            .child(option_btn(
                                "theme-system",
                                tr(lang, "System"),
                                settings.appearance == AppearancePref::System,
                                Box::new({
                                    let on_change = on_change.clone();
                                    move |w, cx| {
                                        on_change(
                                            SettingsChange::Appearance(AppearancePref::System),
                                            w,
                                            cx,
                                        )
                                    }
                                }),
                            ))
                            .child(option_btn(
                                "theme-light",
                                tr(lang, "Light"),
                                settings.appearance == AppearancePref::Light,
                                Box::new({
                                    let on_change = on_change.clone();
                                    move |w, cx| {
                                        on_change(
                                            SettingsChange::Appearance(AppearancePref::Light),
                                            w,
                                            cx,
                                        )
                                    }
                                }),
                            ))
                            .child(option_btn(
                                "theme-dark",
                                tr(lang, "Dark"),
                                settings.appearance == AppearancePref::Dark,
                                Box::new({
                                    let on_change = on_change.clone();
                                    move |w, cx| {
                                        on_change(
                                            SettingsChange::Appearance(AppearancePref::Dark),
                                            w,
                                            cx,
                                        )
                                    }
                                }),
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
                            .child(option_btn(
                                "lang-system",
                                tr(lang, "System"),
                                settings.language == LanguagePref::System,
                                Box::new({
                                    let on_change = on_change.clone();
                                    move |w, cx| {
                                        on_change(
                                            SettingsChange::Language(LanguagePref::System),
                                            w,
                                            cx,
                                        )
                                    }
                                }),
                            ))
                            .child(option_btn(
                                "lang-english",
                                "English",
                                settings.language == LanguagePref::English,
                                Box::new({
                                    let on_change = on_change.clone();
                                    move |w, cx| {
                                        on_change(
                                            SettingsChange::Language(LanguagePref::English),
                                            w,
                                            cx,
                                        )
                                    }
                                }),
                            ))
                            .child(option_btn(
                                "lang-chinese",
                                "简体中文",
                                settings.language == LanguagePref::Chinese,
                                Box::new({
                                    let on_change = on_change.clone();
                                    move |w, cx| {
                                        on_change(
                                            SettingsChange::Language(LanguagePref::Chinese),
                                            w,
                                            cx,
                                        )
                                    }
                                }),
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
                        tr(lang, "Adjust note text size (⌘+ / ⌘-)"),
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
            .child(
                div().text_xs().text_color(p.subtle).child(tr(
                    lang,
                    "Saved locally as plain .md files. Fully compatible with Obsidian.",
                )),
            ),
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

    let footer = h_flex()
        .w_full()
        .px_4()
        .py_1p5()
        .items_center()
        .justify_between()
        .border_t_1()
        .border_color(p.border)
        .bg(p.toolbar_bg)
        .child(
            div()
                .text_xs()
                .text_color(p.muted)
                .child("note-rs · Built with GPUI"),
        )
        .child(footer_hint(tr(lang, "Done"), &["esc"], p));

    v_flex()
        .size_full()
        .bg(p.window_bg)
        .child(header)
        .child(body)
        .child(footer)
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
                .child(
                    div()
                        .text_xs()
                        .text_color(p.subtle)
                        .child(trf!(
                            lang,
                            format!("Current: {display}"),
                            format!("当前：{display}")
                        )),
                ),
        )
        .child(div().w(px(160.)).child(Input::new(input).small()))
}
