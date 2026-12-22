//! Colors of the clean Nuchdesk look, light and dark, following Windows.

use windows::Win32::Foundation::COLORREF;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::w;

pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((b as u32) << 16 | (g as u32) << 8 | r as u32)
}

/// The live dot while the AI works.
pub const ORANGE: COLORREF = rgb(0xFF, 0x8A, 0x00);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bg: COLORREF,
    pub box_: COLORREF,
    pub border: COLORREF,
    pub text: COLORREF,
    /// Secondary text (55% of text over bg).
    pub muted: COLORREF,
    pub primary_bg: COLORREF,
    pub primary_fg: COLORREF,
    pub secondary_border: COLORREF,
}

pub fn palette(light: bool) -> Palette {
    if light {
        Palette {
            bg: rgb(0xFF, 0xFF, 0xFF),
            box_: rgb(0xF4, 0xF4, 0xF4),
            border: rgb(0xE5, 0xE5, 0xE5),
            text: rgb(0x0D, 0x0D, 0x0D),
            muted: rgb(0x78, 0x78, 0x78),
            primary_bg: rgb(0x0D, 0x0D, 0x0D),
            primary_fg: rgb(0xFF, 0xFF, 0xFF),
            secondary_border: rgb(0xD9, 0xD9, 0xD9),
        }
    } else {
        Palette {
            bg: rgb(0x21, 0x21, 0x21),
            box_: rgb(0x2A, 0x2A, 0x2A),
            border: rgb(0x3A, 0x3A, 0x3A),
            text: rgb(0xEC, 0xEC, 0xEC),
            muted: rgb(0x93, 0x93, 0x93),
            primary_bg: rgb(0xEC, 0xEC, 0xEC),
            primary_fg: rgb(0x0D, 0x0D, 0x0D),
            secondary_border: rgb(0x4A, 0x4A, 0x4A),
        }
    }
}

/// Apps use the light theme (Windows Settings > Personalization > Colors).
pub fn is_light() -> bool {
    let mut v = 1u32;
    let mut len = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as _),
            Some(&mut len),
        )
    };
    r.is_err() || v != 0
}
