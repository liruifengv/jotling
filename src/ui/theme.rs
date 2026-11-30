use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::{
    AnyView, App, AppContext as _, ClickEvent, Div, Hsla, ParentElement as _, SharedString,
    Styled as _, Window, div, px, rgb,
};

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn ca(hex: u32, alpha: f32) -> Hsla {
    c(hex).alpha(alpha)
}

pub fn text_tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip::new(text.clone())).into()
}

pub fn kbd_label(label: &str) -> String {
    if cfg!(target_os = "macos") {
        return label.to_string();
    }
    let mut out = String::new();
    let mut chars = label.chars().peekable();
    while let Some(ch) = chars.next() {
        if matches!(ch, '⌘' | '⌥' | '⇧' | '⌃') {
            let mut ctrl = false;
            let mut alt = false;
            let mut shift = false;
            let mut cur = Some(ch);
            while let Some(c) = cur {
                match c {
                    '⌘' | '⌃' => ctrl = true,
                    '⌥' => alt = true,
                    '⇧' => shift = true,
                    _ => break,
                }
                cur = chars.next();
            }
            if ctrl {
                out.push_str("Ctrl+");
            }
            if alt {
                out.push_str("Alt+");
            }
            if shift {
                out.push_str("Shift+");
            }
            if let Some(c) = cur {
                out.push(c);
            }
        } else {
            out.push_str(match ch {
                '↵' => "Enter",
                '⌫' => "Bksp",
                other => {
                    out.push(other);
                    continue;
                }
            });
        }
    }
    out
}

pub fn shortcut_hint(s: &str) -> String {
    if cfg!(target_os = "macos") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if matches!(ch, '⌘' | '⌥' | '⇧' | '⌃') {
            let mut ctrl = false;
            let mut alt = false;
            let mut shift = false;
            let mut cur = Some(ch);
            while let Some(c) = cur {
                match c {
                    '⌘' | '⌃' => ctrl = true,
                    '⌥' => alt = true,
                    '⇧' => shift = true,
                    _ => break,
                }
                cur = chars.next();
            }
            let mut parts = Vec::new();
            if ctrl {
                parts.push("Ctrl");
            }
            if alt {
                parts.push("Alt");
            }
            if shift {
                parts.push("Shift");
            }
            out.push_str(&parts.join("+"));
            if let Some(c) = cur {
                if c != '-' {
                    out.push('+');
                }
                out.push(c);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub window_bg: Hsla,
    pub toolbar_bg: Hsla,
    pub surface: Hsla,
    pub surface_hover: Hsla,
    pub surface_active: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub subtle: Hsla,
    pub accent: Hsla,
    pub danger: Hsla,
    pub pin: Hsla,
    pub kbd_bg: Hsla,
    pub kbd_border: Hsla,
    pub dark: bool,
}

impl Palette {
    pub fn from_cx(cx: &App) -> Self {
        let theme = cx.theme();
        if theme.is_dark() {
            Self {
                window_bg: ca(0x232327, 0.94),
                toolbar_bg: ca(0x1d1d21, 0.88),
                surface: ca(0x29292e, 0.98),
                surface_hover: c(0x34343b),
                surface_active: c(0x3e3e47),
                border: ca(0xffffff, 0.09),
                text: c(0xf3f3f5),
                muted: c(0x9c9ca6),
                subtle: c(0x6e6e78),
                accent: c(0x5e8cff),
                danger: c(0xff5f57),
                pin: c(0xffb340),
                kbd_bg: ca(0xffffff, 0.07),
                kbd_border: ca(0xffffff, 0.10),
                dark: true,
            }
        } else {
            Self {
                window_bg: ca(0xfafafc, 0.95),
                toolbar_bg: ca(0xf2f2f5, 0.90),
                surface: ca(0xffffff, 0.98),
                surface_hover: c(0xeeeef2),
                surface_active: c(0xe4e4ea),
                border: ca(0x000000, 0.09),
                text: c(0x1c1c1f),
                muted: c(0x62626c),
                subtle: c(0x96969f),
                accent: c(0x346dff),
                danger: c(0xe03e3e),
                pin: c(0xd98200),
                kbd_bg: ca(0x000000, 0.04),
                kbd_border: ca(0x000000, 0.08),
                dark: false,
            }
        }
    }
}

pub fn icon(name: IconName, color: Hsla) -> Icon {
    Icon::new(name).text_color(color)
}

pub fn kbd(label: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .px_1()
        .min_w(px(17.))
        .h(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(p.kbd_bg)
        .border_1()
        .border_color(p.kbd_border)
        .text_size(px(11.))
        .font_medium()
        .text_color(p.muted)
        .child(kbd_label(&label.into()))
}

pub fn shortcuts(keys: &[&str], p: &Palette) -> Div {
    let mut row = h_flex().gap_1().items_center();
    for key in keys {
        row = row.child(kbd(*key, p));
    }
    row
}

pub fn toolbar_button(
    id: &'static str,
    name: IconName,
    tooltip: impl Into<SharedString>,
    p: &Palette,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id)
        .ghost()
        .compact()
        .small()
        .icon(icon(
            name,
            if enabled {
                p.muted
            } else {
                p.subtle.alpha(0.45)
            },
        ))
        .tooltip(tooltip)
        .disabled(!enabled)
        .on_click(on_click)
}

pub fn section_label(title: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .px_3()
        .pt_2()
        .pb_1()
        .text_size(px(11.))
        .font_semibold()
        .text_color(p.subtle)
        .child(title.into())
}

pub fn footer_hint(action: &str, keys: &[&str], p: &Palette) -> Div {
    h_flex()
        .gap_2()
        .items_center()
        .child(shortcuts(keys, p))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(p.muted)
                .child(action.to_string()),
        )
}

pub fn empty_state(icon_name: IconName, title: &str, subtitle: &str, p: &Palette) -> Div {
    v_flex()
        .w_full()
        .py_10()
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            div()
                .p_3()
                .rounded_full()
                .bg(p.surface_hover)
                .child(icon(icon_name, p.subtle).size_6()),
        )
        .child(
            div()
                .pt_2()
                .text_sm()
                .font_semibold()
                .text_color(p.text)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.muted)
                .child(subtitle.to_string()),
        )
}
