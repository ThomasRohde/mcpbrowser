use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, rgb};

use crate::settings::ThemePreset;

#[derive(Clone, Copy)]
struct Palette {
    primary: u32,
    primary_hover: u32,
    primary_active: u32,
    primary_fg: u32,
    ring: u32,
    background: u32,
    sidebar: u32,
    chrome: u32,
    tab_bar: u32,
    border: u32,
    accent: u32,
    secondary: u32,
    secondary_hover: u32,
    secondary_active: u32,
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Render Canvas's confirmation sample from the same colors as native chrome.
pub(crate) fn canvas_palette(preset: ThemePreset, dark: bool) -> serde_json::Value {
    let p = palette_for(preset, dark);
    serde_json::json!({
        "tab":format!("#{:06x}",p.tab_bar), "chrome":format!("#{:06x}",p.chrome),
        "page":format!("#{:06x}",p.background), "border":format!("#{:06x}",p.border),
        "accent":format!("#{:06x}",p.primary), "accentText":format!("#{:06x}",p.primary_fg)
    })
}

fn palette_for(preset: ThemePreset, dark_mode: bool) -> Palette {
    match (preset, dark_mode) {
        // Soft Nordic slate-blue: calm light mode with zero harsh black buttons on white.
        (ThemePreset::Nordic, false) => Palette {
            primary: 0x3B6B9B,
            primary_hover: 0x315A84,
            primary_active: 0x284B6E,
            primary_fg: 0xFFFFFF,
            ring: 0x7DA6CE,
            background: 0xFCFDFE,
            sidebar: 0xF3F6FA,
            chrome: 0xEEF2F7,
            tab_bar: 0xE7EDF5,
            border: 0xDCE3EC,
            accent: 0xEBF1F8,
            secondary: 0xE6ECF4,
            secondary_hover: 0xDCE4EE,
            secondary_active: 0xCFD9E6,
        },
        (ThemePreset::Nordic, true) => Palette {
            primary: 0x5B8EC4,
            primary_hover: 0x6E9ED0,
            primary_active: 0x4A7DB3,
            primary_fg: 0xFFFFFF,
            ring: 0x5B8EC4,
            background: 0x10141B,
            sidebar: 0x151A23,
            chrome: 0x131821,
            tab_bar: 0x1B222E,
            border: 0x263040,
            accent: 0x1E2736,
            secondary: 0x1F2836,
            secondary_hover: 0x273244,
            secondary_active: 0x303D52,
        },
        // Clean ocean blue
        (ThemePreset::Ocean, false) => Palette {
            primary: 0x2563EB,
            primary_hover: 0x1D4ED8,
            primary_active: 0x1E40AF,
            primary_fg: 0xFFFFFF,
            ring: 0x93C5FD,
            background: 0xFFFFFF,
            sidebar: 0xF5F8FD,
            chrome: 0xEFF4FB,
            tab_bar: 0xE8EFFA,
            border: 0xDCE5F2,
            accent: 0xEDF4FF,
            secondary: 0xE6EFFC,
            secondary_hover: 0xDAE7FA,
            secondary_active: 0xCBDDF8,
        },
        (ThemePreset::Ocean, true) => Palette {
            primary: 0x3B82F6,
            primary_hover: 0x60A5FA,
            primary_active: 0x2563EB,
            primary_fg: 0xFFFFFF,
            ring: 0x60A5FA,
            background: 0x0D1320,
            sidebar: 0x121A2B,
            chrome: 0x101726,
            tab_bar: 0x192338,
            border: 0x24324C,
            accent: 0x1A263D,
            secondary: 0x1C2840,
            secondary_hover: 0x243350,
            secondary_active: 0x2D3F61,
        },
        // Calm botanical sage
        (ThemePreset::Sage, false) => Palette {
            primary: 0x2D7A5F,
            primary_hover: 0x24654E,
            primary_active: 0x1D5340,
            primary_fg: 0xFFFFFF,
            ring: 0x86C7AE,
            background: 0xFCFDFC,
            sidebar: 0xF3F7F5,
            chrome: 0xEDF3F0,
            tab_bar: 0xE5EEE9,
            border: 0xD9E5DF,
            accent: 0xEAF3EE,
            secondary: 0xE3EEE8,
            secondary_hover: 0xD7E6DE,
            secondary_active: 0xCADCD2,
        },
        (ThemePreset::Sage, true) => Palette {
            primary: 0x3B9B78,
            primary_hover: 0x4CB08C,
            primary_active: 0x2E8465,
            primary_fg: 0xFFFFFF,
            ring: 0x4CB08C,
            background: 0x101614,
            sidebar: 0x151D1A,
            chrome: 0x131A17,
            tab_bar: 0x1B2622,
            border: 0x263530,
            accent: 0x1C2A25,
            secondary: 0x1E2C27,
            secondary_hover: 0x263731,
            secondary_active: 0x2F433C,
        },
        // Soft muted lavender / indigo
        (ThemePreset::Lavender, false) => Palette {
            primary: 0x5B5FC7,
            primary_hover: 0x4C50B5,
            primary_active: 0x3F439E,
            primary_fg: 0xFFFFFF,
            ring: 0xA5A8E8,
            background: 0xFDFDFF,
            sidebar: 0xF5F5FB,
            chrome: 0xEFEFF8,
            tab_bar: 0xE8E8F5,
            border: 0xDFDFEE,
            accent: 0xEEEEFA,
            secondary: 0xE7E7F5,
            secondary_hover: 0xDCDCEE,
            secondary_active: 0xCFCFE7,
        },
        (ThemePreset::Lavender, true) => Palette {
            primary: 0x767AE0,
            primary_hover: 0x8A8EE9,
            primary_active: 0x6266CE,
            primary_fg: 0xFFFFFF,
            ring: 0x8A8EE9,
            background: 0x12121B,
            sidebar: 0x181824,
            chrome: 0x151520,
            tab_bar: 0x202030,
            border: 0x2C2C42,
            accent: 0x222236,
            secondary: 0x242438,
            secondary_hover: 0x2E2E46,
            secondary_active: 0x383854,
        },
        // Warm paper & muted amber/terracotta
        (ThemePreset::Warm, false) => Palette {
            primary: 0xB45309,
            primary_hover: 0x9A4507,
            primary_active: 0x7E3806,
            primary_fg: 0xFFFFFF,
            ring: 0xE2A66E,
            background: 0xFFFDF9,
            sidebar: 0xF9F5EE,
            chrome: 0xF4EFE6,
            tab_bar: 0xEDE6DA,
            border: 0xE5DDD0,
            accent: 0xF4ECE0,
            secondary: 0xEDE4D6,
            secondary_hover: 0xE4D8C6,
            secondary_active: 0xD8C9B4,
        },
        (ThemePreset::Warm, true) => Palette {
            primary: 0xD97706,
            primary_hover: 0xE88D22,
            primary_active: 0xB86204,
            primary_fg: 0xFFFFFF,
            ring: 0xE88D22,
            background: 0x171411,
            sidebar: 0x1E1A16,
            chrome: 0x1B1713,
            tab_bar: 0x27221C,
            border: 0x352E26,
            accent: 0x29231D,
            secondary: 0x2B251E,
            secondary_hover: 0x352E26,
            secondary_active: 0x41382E,
        },
        // Soft graphite neutral (toned-down medium charcoal instead of harsh jet black)
        (ThemePreset::Graphite, false) => Palette {
            primary: 0x525B66,
            primary_hover: 0x434B55,
            primary_active: 0x363D45,
            primary_fg: 0xFFFFFF,
            ring: 0x9AA3AE,
            background: 0xFDFDFD,
            sidebar: 0xF5F6F7,
            chrome: 0xEFF0F2,
            tab_bar: 0xE8EAED,
            border: 0xDFE2E6,
            accent: 0xEDEFF2,
            secondary: 0xE7E9EC,
            secondary_hover: 0xDCDFE4,
            secondary_active: 0xD0D4DB,
        },
        (ThemePreset::Graphite, true) => Palette {
            primary: 0x6B7685,
            primary_hover: 0x7E8999,
            primary_active: 0x5A6472,
            primary_fg: 0xFFFFFF,
            ring: 0x8A95A5,
            background: 0x131416,
            sidebar: 0x191B1E,
            chrome: 0x16181B,
            tab_bar: 0x212428,
            border: 0x2C3036,
            accent: 0x23262B,
            secondary: 0x25282D,
            secondary_hover: 0x2E3238,
            secondary_active: 0x383D45,
        },
    }
}

/// Apply both the Light/Dark base mode and the curated color palette across GPUI Kit's
/// legacy colors, resolved tokens, and Base semantic theme layer.
pub fn apply_app_theme(preset: ThemePreset, dark_mode: bool, cx: &mut App) {
    let mode = if dark_mode {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);

    let p = palette_for(preset, dark_mode);
    Theme::update(cx, |theme| {
        theme.colors.primary = c(p.primary);
        theme.colors.primary_hover = c(p.primary_hover);
        theme.colors.primary_active = c(p.primary_active);
        theme.colors.primary_foreground = c(p.primary_fg);

        theme.colors.button_primary = c(p.primary);
        theme.colors.button_primary_hover = c(p.primary_hover);
        theme.colors.button_primary_active = c(p.primary_active);
        theme.colors.button_primary_foreground = c(p.primary_fg);

        theme.colors.sidebar_primary = c(p.primary);
        theme.colors.sidebar_primary_foreground = c(p.primary_fg);
        theme.colors.progress_bar = c(p.primary);
        theme.colors.slider_bar = c(p.primary);
        theme.colors.ring = c(p.ring);
        theme.colors.link = c(p.primary);
        theme.colors.link_hover = c(p.primary_hover);
        theme.colors.link_active = c(p.primary_active);

        theme.colors.background = c(p.background);
        theme.colors.sidebar = c(p.sidebar);
        theme.colors.title_bar = c(p.chrome);
        theme.colors.status_bar = c(p.chrome);
        theme.colors.tab_bar = c(p.tab_bar);
        theme.colors.tab_bar_segmented = c(p.tab_bar);
        theme.colors.border = c(p.border);
        theme.colors.input = c(p.border);
        theme.colors.sidebar_border = c(p.border);
        theme.colors.title_bar_border = c(p.border);
        theme.colors.status_bar_border = c(p.border);
        theme.colors.accent = c(p.accent);
        theme.colors.secondary = c(p.secondary);
        theme.colors.secondary_hover = c(p.secondary_hover);
        theme.colors.secondary_active = c(p.secondary_active);
    });
}
