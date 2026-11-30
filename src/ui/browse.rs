use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, ParentElement as _, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::i18n::{Language, relative_time, tr, tr_text, trf};
use crate::store::NoteSummary;
use crate::ui::theme::{Palette, empty_state, footer_hint, icon, kbd, section_label};

pub type NoteCallback = std::rc::Rc<dyn Fn(String, &mut Window, &mut App)>;
pub type SimpleCallback = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

pub struct BrowseCallbacks {
    pub on_open: NoteCallback,
    pub on_toggle_trash: SimpleCallback,
}

#[allow(clippy::too_many_arguments)]
pub fn render_browse(
    input: &Entity<InputState>,
    notes: &[NoteSummary],
    selected: usize,
    in_trash: bool,
    trash_count: usize,
    scroll: &ScrollHandle,
    lang: Language,
    p: &Palette,
    cb: BrowseCallbacks,
    cx: &App,
) -> Div {
    let query = input.read(cx).value().to_string();
    let query_empty = query.trim().is_empty();

    let mut list = v_flex()
        .id("browse-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .p_1();

    if notes.is_empty() {
        let (icon_name, title, sub) = if in_trash {
            (
                IconName::Trash,
                tr(lang, "Recently Deleted is Empty"),
                tr(
                    lang,
                    "Deleted notes will appear here before being removed permanently.",
                ),
            )
        } else if !query_empty {
            (
                IconName::SearchX,
                tr(lang, "No Notes Found"),
                tr(
                    lang,
                    "Try a different title or keyword, or press ⌘N to create a note.",
                ),
            )
        } else {
            (
                IconName::FileText,
                tr(lang, "No Notes Yet"),
                tr(lang, "Press ⌘N to capture your first thought."),
            )
        };
        list = list.child(empty_state(icon_name, title, sub, p));
    } else {
        let has_pinned = !in_trash && query_empty && notes.iter().any(|n| n.pinned);
        let mut in_recent = false;
        for (ix, note) in notes.iter().enumerate() {
            if query_empty {
                if note.pinned && ix == 0 {
                    list = list.child(section_label(tr(lang, "Pinned"), p));
                } else if (!note.pinned || in_trash) && !in_recent {
                    if has_pinned {
                        list = list.child(section_label(tr(lang, "Recent"), p));
                    } else if in_trash {
                        list = list.child(section_label(tr(lang, "Recently Deleted"), p));
                    } else {
                        list = list.child(section_label(tr(lang, "Notes"), p));
                    }
                    in_recent = true;
                }
            } else if ix == 0 {
                list = list.child(section_label(
                    trf!(
                        lang,
                        format!("Results ({})", notes.len()),
                        format!("搜索结果 ({})", notes.len())
                    ),
                    p,
                ));
            }

            let active = ix == selected;
            let id_for_open = note.id.clone();
            let on_open = cb.on_open.clone();

            let mut row = h_flex()
                .id(("note-row", ix))
                .w_full()
                .px_3()
                .py_2p5()
                .gap_3()
                .items_center()
                .rounded(px(7.))
                .cursor_pointer()
                .on_click(move |_, window, cx| on_open(id_for_open.clone(), window, cx));
            if active {
                row = row.bg(p.surface_active);
            } else {
                row = row.hover(|s| s.bg(p.surface_hover));
            }

            let leading_icon = if in_trash {
                IconName::Trash
            } else if note.pinned {
                IconName::Pin
            } else {
                IconName::FileText
            };
            let leading_color = if note.pinned && !in_trash {
                p.pin
            } else {
                p.muted
            };

            let time_label = if let Some(deleted) = note.deleted_at {
                relative_time(lang, deleted, true)
            } else {
                relative_time(lang, note.updated_at, false)
            };

            row = row
                .child(icon(leading_icon, leading_color).size_4().flex_shrink_0())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(p.text)
                                .truncate()
                                .child(tr_text(lang, &note.title)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted)
                                .truncate()
                                .child(tr_text(lang, &note.snippet)),
                        ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap_2()
                        .items_center()
                        .when_some(note.pin_order.filter(|_| !in_trash), |el, order| {
                            if (1..=9).contains(&order) {
                                el.child(kbd(format!("⌘{order}"), p))
                            } else {
                                el
                            }
                        })
                        .child(div().text_xs().text_color(p.subtle).child(time_label)),
                );

            list = list.child(row);
        }
    }

    let header = h_flex()
        .w_full()
        .px_3()
        .py_2()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.border)
        .child(icon(IconName::Search, p.muted).size_4())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(input).appearance(false).text_sm()),
        )
        .child(
            div()
                .id("toggle-trash-btn")
                .cursor_pointer()
                .rounded(px(5.))
                .px_2()
                .py_1()
                .when(in_trash, |el| el.bg(p.surface_active))
                .hover(|s| s.bg(p.surface_hover))
                .on_click(move |_, window, cx| (cb.on_toggle_trash)(window, cx))
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            icon(IconName::Trash, if in_trash { p.pin } else { p.muted })
                                .size_3p5(),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if in_trash { p.text } else { p.muted })
                                .child(if in_trash {
                                    tr(lang, "Viewing Trash").to_string()
                                } else {
                                    trf!(
                                        lang,
                                        format!("Trash ({trash_count})"),
                                        format!("最近删除 ({trash_count})")
                                    )
                                }),
                        ),
                ),
        );

    let selected_title = notes
        .get(selected)
        .map(|n| tr_text(lang, &n.title))
        .unwrap_or_else(|| {
            if in_trash {
                tr(lang, "Recently Deleted").into()
            } else {
                tr(lang, "Notes").into()
            }
        });

    let mut footer_right =
        h_flex()
            .gap_3()
            .items_center()
            .child(footer_hint(tr(lang, "Open Note"), &["↵"], p));
    if !notes.is_empty() {
        if in_trash {
            footer_right = footer_right
                .child(footer_hint(tr(lang, "Restore"), &["⇧", "⌘", "R"], p))
                .child(footer_hint(tr(lang, "Delete Forever"), &["⌃", "⌫"], p));
        } else {
            footer_right = footer_right
                .child(footer_hint(tr(lang, "Pin"), &["⌘", "."], p))
                .child(footer_hint(tr(lang, "Delete"), &["⌃", "⌫"], p));
        }
    }
    footer_right = footer_right.child(footer_hint(tr(lang, "Close"), &["esc"], p));

    let footer = h_flex()
        .w_full()
        .px_3()
        .py_1p5()
        .items_center()
        .justify_between()
        .border_t_1()
        .border_color(p.border)
        .bg(p.toolbar_bg)
        .child(
            h_flex()
                .min_w_0()
                .gap_2()
                .items_center()
                .child(icon(IconName::FileText, p.muted).size_3p5())
                .child(
                    div()
                        .max_w(px(200.))
                        .truncate()
                        .text_xs()
                        .font_medium()
                        .text_color(p.text)
                        .child(selected_title),
                ),
        )
        .child(footer_right);

    v_flex()
        .size_full()
        .bg(p.window_bg)
        .child(header)
        .child(list)
        .child(footer)
}
