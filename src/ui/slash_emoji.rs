use fuzzy_matcher::FuzzyMatcher as _;
use fuzzy_matcher::skim::SkimMatcherV2;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, Div, InteractiveElement as _, ParentElement as _, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use markdown_editor::BlockId;

use crate::i18n::{Language, tr};
use crate::ui::theme::{Palette, footer_hint, icon, kbd, shortcuts};

fn shortcut_parts(s: &str) -> Vec<&'static str> {
    let mut parts = Vec::new();
    for ch in s.chars() {
        let part: &'static str = match ch {
            '⌥' => "⌥",
            '⌘' => "⌘",
            '⇧' => "⇧",
            '⌃' => "⌃",
            '0' => "0",
            '1' => "1",
            '2' => "2",
            '3' => "3",
            '7' => "7",
            '8' => "8",
            '9' => "9",
            'B' => "B",
            'C' => "C",
            '-' => "-",
            _ => continue,
        };
        parts.push(part);
    }
    parts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlashId {
    Paragraph,
    Heading1,
    Heading2,
    Heading3,
    BulletList,
    OrderedList,
    TaskList,
    Blockquote,
    CodeBlock,
    HorizontalRule,
    Image,
    Table,
}

#[derive(Clone, Copy, Debug)]
pub struct SlashItem {
    pub id: SlashId,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub keywords: &'static str,
    pub icon: IconName,
    pub shortcut: &'static str,
}

pub const SLASH_ITEMS: &[SlashItem] = &[
    SlashItem {
        id: SlashId::Paragraph,
        title: "Text",
        subtitle: "Plain paragraph text",
        keywords: "normal paragraph text p",
        icon: IconName::Type,
        shortcut: "⌥⌘0",
    },
    SlashItem {
        id: SlashId::Heading1,
        title: "Heading 1",
        subtitle: "Large section heading",
        keywords: "h1 title heading 1 big",
        icon: IconName::Heading1,
        shortcut: "⌥⌘1",
    },
    SlashItem {
        id: SlashId::Heading2,
        title: "Heading 2",
        subtitle: "Medium section heading",
        keywords: "h2 subtitle heading 2 medium",
        icon: IconName::Heading2,
        shortcut: "⌥⌘2",
    },
    SlashItem {
        id: SlashId::Heading3,
        title: "Heading 3",
        subtitle: "Small section heading",
        keywords: "h3 subheading heading 3 small",
        icon: IconName::Heading3,
        shortcut: "⌥⌘3",
    },
    SlashItem {
        id: SlashId::BulletList,
        title: "Bulleted List",
        subtitle: "Simple unordered list",
        keywords: "ul bullet unordered list",
        icon: IconName::List,
        shortcut: "⇧⌘8",
    },
    SlashItem {
        id: SlashId::OrderedList,
        title: "Numbered List",
        subtitle: "Ordered list with numbers",
        keywords: "ol numbered ordered list 1",
        icon: IconName::ListOrdered,
        shortcut: "⇧⌘7",
    },
    SlashItem {
        id: SlashId::TaskList,
        title: "Task List",
        subtitle: "Track todos with checkboxes",
        keywords: "todo task checkbox check list",
        icon: IconName::ListTodo,
        shortcut: "⇧⌘9",
    },
    SlashItem {
        id: SlashId::Blockquote,
        title: "Quote",
        subtitle: "Capture a quotation",
        keywords: "quote blockquote citation",
        icon: IconName::Quote,
        shortcut: "⇧⌘B",
    },
    SlashItem {
        id: SlashId::CodeBlock,
        title: "Code Block",
        subtitle: "Fenced code with highlighting",
        keywords: "code block pre snippet rust",
        icon: IconName::Code,
        shortcut: "⌥⌘C",
    },
    SlashItem {
        id: SlashId::HorizontalRule,
        title: "Divider",
        subtitle: "Horizontal separator line",
        keywords: "divider rule hr line separator",
        icon: IconName::Minus,
        shortcut: "---",
    },
    SlashItem {
        id: SlashId::Image,
        title: "Image",
        subtitle: "Insert an image from your Mac",
        keywords: "image photo picture png jpg",
        icon: IconName::Image,
        shortcut: "",
    },
    SlashItem {
        id: SlashId::Table,
        title: "Table",
        subtitle: "Insert a 3 × 3 table",
        keywords: "table grid columns rows",
        icon: IconName::Table,
        shortcut: "",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Slash,
    Emoji,
}

impl Trigger {
    pub fn ch(self) -> char {
        match self {
            Self::Slash => '/',
            Self::Emoji => ':',
        }
    }
}

#[derive(Clone, Debug)]
pub struct InlinePopup {
    pub trigger: Trigger,
    pub block: BlockId,
    pub token_start: usize,
    pub token_len: usize,
    pub query: String,
    pub selected: usize,
    pub anchor: Bounds<Pixels>,
}

#[derive(Clone, Debug)]
pub struct EmojiMatch {
    pub glyph: &'static str,
    pub name: &'static str,
}

impl InlinePopup {
    pub fn slash_matches(&self) -> Vec<&'static SlashItem> {
        filter_slash(&self.query)
    }

    pub fn emoji_matches(&self) -> Vec<EmojiMatch> {
        search_emojis(&self.query)
    }

    pub fn match_count(&self) -> usize {
        match self.trigger {
            Trigger::Slash => filter_slash(&self.query).len(),
            Trigger::Emoji => search_emojis(&self.query).len(),
        }
    }
}

pub fn filter_slash(query: &str) -> Vec<&'static SlashItem> {
    let query = query.trim();
    if query.is_empty() {
        return SLASH_ITEMS.iter().collect();
    }
    let matcher = SkimMatcherV2::default();
    let mut scored: Vec<(i64, &'static SlashItem)> = SLASH_ITEMS
        .iter()
        .filter_map(|item| {
            let title_score = matcher
                .fuzzy_match(item.title, query)
                .into_iter()
                .chain(matcher.fuzzy_match(tr(Language::Zh, item.title), query))
                .max()
                .map(|s| s * 2);
            let kw_score = matcher.fuzzy_match(item.keywords, query);
            title_score.or(kw_score).map(|s| (s, item))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, item)| item).collect()
}

pub fn search_emojis(query: &str) -> Vec<EmojiMatch> {
    if let Some(exact) = emojis::get_by_shortcode(query) {
        return vec![EmojiMatch {
            glyph: exact.as_str(),
            name: exact.name(),
        }];
    }
    let matcher = SkimMatcherV2::default();
    let mut scored: Vec<(i64, EmojiMatch)> = emojis::iter()
        .filter_map(|e| {
            let name = e.shortcode()?;
            let score = if name.starts_with(query) {
                1000 - name.len() as i64
            } else {
                matcher.fuzzy_match(name, query)?
            };
            Some((
                score,
                EmojiMatch {
                    glyph: e.as_str(),
                    name,
                },
            ))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.truncate(8);
    scored.into_iter().map(|(_, m)| m).collect()
}

pub fn detect_trigger(prefix: &str) -> Option<(Trigger, usize, &str)> {
    let bytes = prefix.as_bytes();
    let mut ix = bytes.len();
    while ix > 0 {
        ix -= 1;
        let b = bytes[ix];
        if b.is_ascii_whitespace() {
            return None;
        }
        if b == b'/' || b == b':' {
            if ix > 0 {
                let prev = prefix[..ix].chars().next_back()?;
                if !prev.is_whitespace() {
                    return None;
                }
            }
            let query = &prefix[ix + 1..];
            if b == b':' && (query.chars().count() < 2 || !query.is_ascii()) {
                return None;
            }
            let trigger = if b == b'/' {
                Trigger::Slash
            } else {
                Trigger::Emoji
            };
            return Some((trigger, ix, query));
        }
    }
    None
}

pub fn render_inline_popup(
    popup: &InlinePopup,
    lang: Language,
    p: &Palette,
    on_pick_slash: impl Fn(SlashId, &mut gpui_kit::Window, &mut App) + 'static + Clone,
    on_pick_emoji: impl Fn(&'static str, &mut gpui_kit::Window, &mut App) + 'static + Clone,
) -> Div {
    let panel = match popup.trigger {
        Trigger::Slash => {
            let matches = popup.slash_matches();
            let mut rows = v_flex()
                .id("slash-menu-scroll")
                .max_h(px(310.))
                .overflow_y_scroll()
                .p_1()
                .gap_px();
            let mut header_list = v_flex().w(px(310.));
            header_list = header_list.child(
                div()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .text_size(px(11.))
                    .font_semibold()
                    .text_color(p.subtle)
                    .child(tr(lang, "Insert or format block")),
            );
            if matches.is_empty() {
                rows = rows.child(
                    div()
                        .px_2()
                        .py_3()
                        .text_sm()
                        .text_color(p.muted)
                        .child(tr(lang, "No matching blocks")),
                );
            }
            for (ix, item) in matches.into_iter().enumerate() {
                let active = ix == popup.selected;
                let on_pick = on_pick_slash.clone();
                let mut row = h_flex()
                    .id(("slash-item", ix))
                    .w_full()
                    .px_2()
                    .py(px(6.))
                    .gap_3()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| on_pick(item.id, window, cx));
                if active {
                    row = row.bg(p.surface_active);
                } else {
                    row = row.hover(|s| s.bg(p.surface_hover));
                }
                row = row
                    .child(
                        div()
                            .size(px(28.))
                            .rounded(px(6.))
                            .bg(p.kbd_bg)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(item.icon, p.text).size_4()),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .text_color(p.text)
                                    .child(tr(lang, item.title)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted)
                                    .truncate()
                                    .child(tr(lang, item.subtitle)),
                            ),
                    );
                if !item.shortcut.is_empty() {
                    let parts = shortcut_parts(item.shortcut);
                    if parts.is_empty() {
                        row = row.child(kbd(item.shortcut, p));
                    } else {
                        row = row.child(shortcuts(&parts, p));
                    }
                }
                rows = rows.child(row);
            }
            header_list.child(rows).child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_1p5()
                    .gap_3()
                    .items_center()
                    .justify_end()
                    .border_t_1()
                    .border_color(p.border)
                    .child(footer_hint(tr(lang, "Navigate"), &["↑", "↓"], p))
                    .child(footer_hint(tr(lang, "Insert"), &["↵"], p)),
            )
        }
        Trigger::Emoji => {
            let matches = popup.emoji_matches();
            let mut list = v_flex().w(px(280.)).p_1().gap_px();
            list = list.child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(11.))
                    .font_semibold()
                    .text_color(p.subtle)
                    .child("Emoji"),
            );
            if matches.is_empty() {
                list = list.child(
                    div()
                        .px_2()
                        .py_3()
                        .text_sm()
                        .text_color(p.muted)
                        .child(tr(lang, "No matching emoji")),
                );
            }
            for (ix, item) in matches.into_iter().enumerate() {
                let active = ix == popup.selected;
                let on_pick = on_pick_emoji.clone();
                let mut row = h_flex()
                    .id(("emoji-item", ix))
                    .w_full()
                    .px_2()
                    .py_1p5()
                    .gap_3()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| on_pick(item.glyph, window, cx));
                if active {
                    row = row.bg(p.surface_active);
                } else {
                    row = row.hover(|s| s.bg(p.surface_hover));
                }
                row = row
                    .child(div().text_lg().child(item.glyph))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(p.text)
                            .child(format!(":{}", item.name)),
                    )
                    .when(active, |el| el.child(kbd("↵", p)));
                list = list.child(row);
            }
            list
        }
    };

    let left = popup.anchor.left().max(px(12.));
    let top = popup.anchor.bottom() + px(6.);

    div()
        .absolute()
        .left(left)
        .top(top)
        .occlude()
        .rounded(px(10.))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .shadow_lg()
        .child(panel)
}

#[allow(dead_code)]
fn _keep(_: SharedString) {}
