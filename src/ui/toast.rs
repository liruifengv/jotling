use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Bounds, Context, DisplayId, Image, ImageFormat, InteractiveElement as _,
    IntoElement, MouseButton, ObjectFit, ParentElement as _, Pixels, Render, SharedString, Size,
    Styled as _, StyledImage as _, Subscription, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, div, img, point, px, size,
};

use crate::platform::{configure_notes_window, cursor_display_id};
use crate::store::AppearancePref;
use crate::ui::theme::{Palette, icon};
use crate::ui::window::apply_appearance;

const LOGO_PNG: &[u8] = include_bytes!("../../assets/logo-64.png");

fn toast_logo() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    Arc::clone(
        LOGO.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, LOGO_PNG.to_vec()))),
    )
}

const CARD_WIDTH: f32 = 320.0;
const CARD_HEIGHT: f32 = 44.0;
const PAD_X: f32 = 20.0;
const PAD_Y: f32 = 16.0;

pub const TOAST_WIDTH: f32 = CARD_WIDTH + PAD_X * 2.0;
pub const TOAST_HEIGHT: f32 = CARD_HEIGHT + PAD_Y * 2.0;
pub const TOAST_BOTTOM_MARGIN: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Warning,
    Info,
}

pub fn toast_ttl(kind: ToastKind) -> Duration {
    match kind {
        ToastKind::Success => Duration::from_millis(1600),
        ToastKind::Warning | ToastKind::Info => Duration::from_millis(2500),
    }
}

pub fn toast_bounds(
    visible: Bounds<Pixels>,
    toast_size: Size<Pixels>,
    bottom_margin: Pixels,
) -> Bounds<Pixels> {
    let w = toast_size.width.min(visible.size.width);
    let h = toast_size.height.min(visible.size.height);
    let margin = bottom_margin
        .max(px(0.0))
        .min((visible.size.height - h).max(px(0.0)));
    Bounds {
        origin: point(
            visible.origin.x + (visible.size.width - w) / 2.0,
            visible.origin.y + visible.size.height - h - margin,
        ),
        size: size(w, h),
    }
}

pub struct ToastView {
    pub kind: ToastKind,
    pub message: SharedString,
    pub display_id: Option<DisplayId>,
    seq: u64,
    _subscriptions: Vec<Subscription>,
}

impl ToastView {
    pub fn new(
        kind: ToastKind,
        message: SharedString,
        display_id: Option<DisplayId>,
        appearance: AppearancePref,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        if appearance == AppearancePref::System {
            subscriptions.push(cx.observe_window_appearance(window, |_, window, cx| {
                apply_appearance(AppearancePref::System, window, cx);
                cx.notify();
            }));
        }
        let mut view = Self {
            kind,
            message,
            display_id,
            seq: 0,
            _subscriptions: subscriptions,
        };
        view.schedule_dismiss(window, cx);
        view
    }

    pub fn set_content(
        &mut self,
        kind: ToastKind,
        message: SharedString,
        appearance: AppearancePref,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.kind = kind;
        self.message = message;
        apply_appearance(appearance, window, cx);
        self.schedule_dismiss(window, cx);
        cx.notify();
    }

    fn schedule_dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.seq += 1;
        let seq = self.seq;
        let ttl = toast_ttl(self.kind);
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ttl).await;
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.seq == seq {
                        this.dismiss(window, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.seq += 1;
        window.remove_window();
        cx.notify();
    }
}

impl Render for ToastView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::from_cx(cx);
        let (ic, color) = match self.kind {
            ToastKind::Success => (IconName::CircleCheck, p.accent),
            ToastKind::Warning => (IconName::TriangleAlert, p.pin),
            ToastKind::Info => (IconName::Info, p.accent),
        };
        div()
            .size_full()
            .px(px(PAD_X))
            .py(px(PAD_Y))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.dismiss(window, cx)),
            )
            .child(
                h_flex()
                    .size_full()
                    .px_3()
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(14.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .when(cfg!(target_os = "windows"), |el| el.shadow_md())
                    .child(
                        div().flex_shrink_0().child(
                            img(toast_logo())
                                .object_fit(ObjectFit::Contain)
                                .size_5()
                                .rounded(px(5.)),
                        ),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(p.text)
                                    .child("Jotling:"),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .text_color(p.text)
                                    .child(self.message.clone()),
                            ),
                    )
                    .child(icon(ic, color).size_3p5().flex_shrink_0()),
            )
    }
}

pub fn show_toast(
    slot: &mut Option<WindowHandle<ToastView>>,
    kind: ToastKind,
    message: impl Into<SharedString>,
    appearance: AppearancePref,
    cx: &mut App,
) {
    let message = message.into();
    let display_id = cursor_display_id().map(DisplayId::new);
    if let Some(handle) = slot.take() {
        let mut reused = false;
        let _ = handle.update(cx, |view, window, cx| {
            if view.display_id == display_id {
                view.set_content(kind, message.clone(), appearance, window, cx);
                reused = true;
            } else {
                window.remove_window();
            }
        });
        if reused {
            *slot = Some(handle);
            return;
        }
    }
    let display = display_id
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display());
    let bounds = display
        .map(|d| {
            toast_bounds(
                d.visible_bounds(),
                size(px(TOAST_WIDTH), px(TOAST_HEIGHT)),
                px(TOAST_BOTTOM_MARGIN),
            )
        })
        .unwrap_or_else(|| Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(TOAST_WIDTH), px(TOAST_HEIGHT)),
        });
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        app_owns_titlebar_drag: false,
        is_resizable: false,
        is_minimizable: false,
        display_id,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    if let Ok(handle) = cx.open_window(options, |window, cx| {
        configure_notes_window(window, true);
        apply_appearance(appearance, window, cx);
        cx.new(|cx| ToastView::new(kind, message, display_id, appearance, window, cx))
    }) {
        *slot = Some(handle);
    }
}
