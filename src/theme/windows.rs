//! Windows' own colors: which way round its applications are drawn and the
//! accent the user chose, by `UISettings`, and around those the shades of
//! Fluent, the design Windows 11 draws its own applications in.
//!
//! Only the first two are to be had by asking. The rest Windows keeps in the
//! toolkit its own applications are built on, which this is not, and says of
//! them only in its documentation: so they are written out here, named for
//! the resource each is there. What comes back is a [`System`], as it is
//! from AppKit, and [`Theme::from_system`] turns it into the interface's
//! roles.

use windows::UI::ViewManagement::{UIColorType, UISettings};

use super::{Mode, System, Theme};
use crate::render::Color;

/// The theme Windows is set to now, or `None` where it will not say.
pub fn theme() -> Option<Theme> {
    system().ok().map(|system| Theme::from_system(&system))
}

/// Every color [`Theme::from_system`] reads.
fn system() -> windows::core::Result<System> {
    let settings = UISettings::new()?;
    let color = |kind| {
        settings
            .GetColorValue(kind)
            .map(|color| Color::rgb(color.R, color.G, color.B))
    };
    // The ground of an application, which is black or white: there is no
    // setting to ask which of the two it is but the color itself.
    Ok(match color(UIColorType::Background)?.r < 128 {
        // The accent is lightened to be read on a dark ground and darkened
        // to be read on a light one, by shades Windows works out itself.
        true => dark(color(UIColorType::AccentLight2)?),
        false => light(color(UIColorType::AccentDark1)?),
    })
}

/// Fluent's dark shades, around `accent`.
fn dark(accent: Color) -> System {
    System {
        mode: Mode::Dark,
        // SolidBackgroundFillColorBase
        window: Color::rgb(0x20, 0x20, 0x20),
        // TextFillColorPrimary is full white, and leads; the ordinary text
        // is a shade short of it.
        text: Color::rgb(0xff, 0xff, 0xff),
        label: Color::rgba(0xff, 0xff, 0xff, 0xdc),
        // TextFillColorSecondary
        secondary_label: Color::rgba(0xff, 0xff, 0xff, 0xc5),
        // DividerStrokeColorDefault
        separator: Color::rgba(0xff, 0xff, 0xff, 0x15),
        accent,
        // The accent Windows comes with, as it is lightened.
        blue: Color::rgb(0x60, 0xcd, 0xff),
        // SystemFillColorCritical
        red: Color::rgb(0xff, 0x99, 0xa4),
        // SystemFillColorCaution
        yellow: Color::rgb(0xfc, 0xe1, 0x00),
        orange: Color::rgb(0xfc, 0xe1, 0x00),
    }
}

/// And its light ones.
fn light(accent: Color) -> System {
    System {
        mode: Mode::Light,
        window: Color::rgb(0xf3, 0xf3, 0xf3),
        text: Color::rgb(0x00, 0x00, 0x00),
        label: Color::rgba(0x00, 0x00, 0x00, 0xe4),
        secondary_label: Color::rgba(0x00, 0x00, 0x00, 0x9e),
        separator: Color::rgba(0x00, 0x00, 0x00, 0x0f),
        accent,
        blue: Color::rgb(0x00, 0x5f, 0xb8),
        red: Color::rgb(0xc4, 0x2b, 0x1c),
        yellow: Color::rgb(0x9d, 0x5d, 0x00),
        orange: Color::rgb(0x9d, 0x5d, 0x00),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows says which way round it is, and what it says makes a theme.
    #[test]
    fn windows_has_a_theme_to_wear() {
        assert!(theme().is_some());
    }

    /// Fluent's shades on the way through [`Theme::from_system`]: each way
    /// round, the file's name leads the text, which leads the facts, and a
    /// caution is not a warning.
    #[test]
    fn fluents_inks_keep_their_order() {
        let accent = Color::rgb(0x00, 0x78, 0xd4);
        for system in [dark(accent), light(accent)] {
            let theme = Theme::from_system(&system);
            let from_page = |ink: Color| ink.r.abs_diff(theme.bar_background.r);
            assert!(from_page(theme.text_bright) > from_page(theme.text_primary));
            assert!(from_page(theme.text_primary) > from_page(theme.text_dim));
            assert_ne!(theme.warning, theme.caution);
            assert_eq!(theme.accent, accent);
        }
    }
}
