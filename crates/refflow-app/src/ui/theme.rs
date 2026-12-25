#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{Hsla, Pixels, px, rgb, rgba};

/// Global lock-free color mode switch (`true` = Dark Zinc, `false` = Light Zinc).
static DARK_MODE: AtomicBool = AtomicBool::new(true);

pub fn set_dark_mode(dark: bool) {
    DARK_MODE.store(dark, Ordering::Relaxed);
}

#[must_use]
pub fn is_dark_mode() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

#[inline]
fn pick_rgb(dark: u32, light: u32) -> Hsla {
    if is_dark_mode() {
        rgb(dark).into()
    } else {
        rgb(light).into()
    }
}

#[inline]
fn pick_rgba(dark: u32, light: u32) -> Hsla {
    if is_dark_mode() {
        rgba(dark).into()
    } else {
        rgba(light).into()
    }
}

/// Dark/Light Zinc palette and layout tokens matching RefFlow v1.2.0.
pub const TITLEBAR_HEIGHT: Pixels = px(40.0);

pub const RADIUS_SM: Pixels = px(4.0);
pub const RADIUS_MD: Pixels = px(6.0);
pub const RADIUS_LG: Pixels = px(8.0);
pub const RADIUS_XL: Pixels = px(12.0);
pub const RADIUS_PILL: Pixels = px(9999.0);

pub const SPACE_1: Pixels = px(4.0);
pub const SPACE_2: Pixels = px(8.0);
pub const SPACE_3: Pixels = px(12.0);
pub const SPACE_4: Pixels = px(16.0);
pub const SPACE_5: Pixels = px(20.0);
pub const SPACE_6: Pixels = px(24.0);

// Surfaces
pub fn bg_canvas() -> Hsla {
    pick_rgb(0x000000, 0xe4e4e7)
}

pub fn bg_app() -> Hsla {
    pick_rgb(0x09090b, 0xf4f4f5)
}

pub fn bg_surface() -> Hsla {
    pick_rgb(0x18181b, 0xffffff)
}

pub fn bg_elevated() -> Hsla {
    pick_rgb(0x202024, 0xfafafa)
}

pub fn bg_control() -> Hsla {
    pick_rgb(0x27272a, 0xf4f4f5)
}

pub fn bg_control_hover() -> Hsla {
    pick_rgb(0x3f3f46, 0xe4e4e7)
}

pub fn bg_titlebar() -> Hsla {
    pick_rgba(0x000000e6, 0xffffffeb)
}

pub fn bg_backdrop() -> Hsla {
    pick_rgba(0x000000b8, 0x09090b80)
}

pub fn bg_break_backdrop() -> Hsla {
    pick_rgba(0x000000e6, 0x18181be6)
}

pub fn bg_hud_pill() -> Hsla {
    pick_rgba(0x18181bd9, 0xffffffe0)
}

// Borders
pub fn border_subtle() -> Hsla {
    pick_rgb(0x27272a, 0xe4e4e7)
}

pub fn border_strong() -> Hsla {
    pick_rgb(0x3f3f46, 0xd4d4d8)
}

pub fn border_titlebar() -> Hsla {
    pick_rgba(0xffffff1a, 0xe4e4e7ff)
}

pub fn border_blue() -> Hsla {
    pick_rgba(0x3b82f680, 0x2563eb66)
}

pub fn border_purple() -> Hsla {
    pick_rgba(0xa855f780, 0x9333ea66)
}

pub fn border_amber() -> Hsla {
    pick_rgba(0xf59e0b80, 0xd9770666)
}

pub fn border_green() -> Hsla {
    pick_rgba(0x22c55e80, 0x16a34a66)
}

pub fn border_red() -> Hsla {
    pick_rgba(0xef444480, 0xdc262666)
}

// Legacy control aliases
pub fn control_hover() -> Hsla {
    pick_rgb(0x27272a, 0xe4e4e7)
}

pub fn control_active_blue() -> Hsla {
    rgb(0x2563eb).into()
}

// Semantic accents & soft tints
pub fn accent_blue() -> Hsla {
    pick_rgb(0x3b82f6, 0x2563eb)
}

pub fn accent_blue_hover() -> Hsla {
    pick_rgb(0x2563eb, 0x1d4ed8)
}

pub fn accent_blue_soft() -> Hsla {
    pick_rgba(0x3b82f624, 0x2563eb1a)
}

pub fn accent_indigo() -> Hsla {
    rgb(0x4f46e5).into()
}

pub fn accent_purple() -> Hsla {
    pick_rgb(0xa855f7, 0x9333ea)
}

pub fn accent_purple_soft() -> Hsla {
    pick_rgba(0xa855f724, 0x9333ea1a)
}

pub fn accent_green() -> Hsla {
    pick_rgb(0x22c55e, 0x16a34a)
}

pub fn accent_green_soft() -> Hsla {
    pick_rgba(0x22c55e24, 0x16a34a1a)
}

pub fn accent_amber() -> Hsla {
    pick_rgb(0xf59e0b, 0xd97706)
}

pub fn accent_amber_soft() -> Hsla {
    pick_rgba(0xf59e0b24, 0xd977061a)
}

pub fn accent_yellow() -> Hsla {
    pick_rgb(0xeab308, 0xca8a04)
}

pub fn accent_orange() -> Hsla {
    pick_rgb(0xf97316, 0xea580c)
}

pub fn danger_red() -> Hsla {
    rgb(0xdc2626).into()
}

pub fn danger_red_hover() -> Hsla {
    rgb(0xb91c1c).into()
}

pub fn danger_red_soft() -> Hsla {
    pick_rgba(0xef444424, 0xdc26261a)
}

// Text
pub fn text_primary() -> Hsla {
    pick_rgb(0xf4f4f5, 0x18181b)
}

pub fn text_secondary() -> Hsla {
    pick_rgb(0xa1a1aa, 0x52525b)
}

pub fn text_muted() -> Hsla {
    rgb(0x71717a).into()
}

/// Pure white foreground for text/icons placed on solid accent fills in both modes.
pub fn text_on_accent() -> Hsla {
    rgb(0xffffff).into()
}
