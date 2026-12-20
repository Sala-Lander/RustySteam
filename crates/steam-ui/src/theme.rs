//! The look of the client: a near-black Material Design 3 dark theme with
//! Google's own dark-mode-tuned brand colors as its semantic accents
//! (primary/success/warning/danger), used the way M3 intends - sparingly,
//! as status and emphasis, not as a rainbow UI.
//!
//! [`palette`] builds an [`iced::theme::Palette`] that [`iced::Theme::custom`]
//! expands into the full tonal [`iced::theme::palette::Extended`] role set
//! (`background.{weakest,weaker,weak,neutral,strong,stronger,strongest}`,
//! `primary.{weak,base,strong}`, ...) - that tonal ladder *is* M3's surface
//! elevation system, already built into Iced, so the style helpers below
//! just pick the right rung of it for each widget rather than hand-rolling
//! a parallel color system.
//!
//! Everything a screen needs to draw itself lives in the `container`,
//! `button`, `text_input`, `checkbox` and `progress_bar` submodules here -
//! screens import *these*, never raw colors, so the look stays consistent
//! and themeable from one place.

use iced::border::Radius;
use iced::theme::palette::Extended;
use iced::theme::Palette;
use iced::widget::{button, checkbox, container, progress_bar, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

/// A true, near-black base - deliberately darker and more neutral than M3's
/// usual `#121212` dark-surface default (and than Steam's own blue-grey
/// dark theme), per the brief: "mooi zwart" first, accents second.
const BACKGROUND: Color = Color::from_rgb(0.039, 0.043, 0.051); // #0A0B0D
/// Google's on-dark body text tone (the one Google's own dark surfaces use
/// instead of flat white, for less eye strain on a black background).
const TEXT: Color = Color::from_rgb(0.906, 0.918, 0.925); // #E8EAED
/// Google Blue, dark-mode tuned (`#8AB4F8`) - the client's primary accent:
/// the "Play"/"Install" button, selection, focus rings, links.
const PRIMARY: Color = Color::from_rgb(0.541, 0.706, 0.973);
/// Google Green, dark-mode tuned (`#81C995`) - installed/ready/up to date.
const SUCCESS: Color = Color::from_rgb(0.506, 0.788, 0.584);
/// Google Yellow, dark-mode tuned (`#FDD663`) - update available, paused.
const WARNING: Color = Color::from_rgb(0.992, 0.839, 0.388);
/// Google Red, dark-mode tuned (`#F28B82`) - errors, uninstall, sign out.
const DANGER: Color = Color::from_rgb(0.949, 0.545, 0.510);

/// The app's only theme. Built once in `main` and threaded through
/// `iced::application(...).theme(...)`.
pub fn theme() -> Theme {
    Theme::custom(
        "RustySteam Dark".to_string(),
        Palette {
            background: BACKGROUND,
            text: TEXT,
            primary: PRIMARY,
            success: SUCCESS,
            warning: WARNING,
            danger: DANGER,
        },
    )
}

fn roles(theme: &Theme) -> &Extended {
    theme.extended_palette()
}

/// Standalone color helpers for the handful of places that need a color
/// directly (e.g. `text(...).color(...)`) rather than a full widget style
/// closure - still derived from the theme's roles, never a bare literal.
pub mod color {
    use super::*;

    pub fn muted(theme: &Theme) -> Color {
        roles(theme).background.strong.color
    }

    pub fn success(theme: &Theme) -> Color {
        roles(theme).success.base.color
    }

    pub fn warning(theme: &Theme) -> Color {
        roles(theme).warning.base.color
    }

    pub fn danger(theme: &Theme) -> Color {
        roles(theme).danger.base.color
    }

    pub fn primary(theme: &Theme) -> Color {
        roles(theme).primary.base.color
    }
}

/// Container styles - the app's "surface" ladder. Named by M3 elevation
/// intent rather than by raw tone, so a screen reads as "this panel sits
/// above that one" rather than picking colors by eye.
pub mod surface {
    use super::*;

    /// The window's base surface - whatever sits directly on the backdrop.
    pub fn base(theme: &Theme) -> container::Style {
        let p = roles(theme);
        container::Style {
            background: Some(Background::Color(p.background.base.color)),
            text_color: Some(p.background.base.text),
            ..container::Style::default()
        }
    }

    /// One elevation step up - cards, the nav rail, the detail hero panel.
    pub fn raised(theme: &Theme) -> container::Style {
        let p = roles(theme);
        container::Style {
            background: Some(Background::Color(p.background.weak.color)),
            text_color: Some(p.background.weak.text),
            border: Border {
                radius: Radius::from(12.0),
                ..Border::default()
            },
            ..container::Style::default()
        }
    }

    /// Two steps up - the custom title bar, modal/overlay surfaces.
    pub fn highest(theme: &Theme) -> container::Style {
        let p = roles(theme);
        container::Style {
            background: Some(Background::Color(p.background.weaker.color)),
            text_color: Some(p.background.weaker.text),
            ..container::Style::default()
        }
    }

    /// A hairline divider between sections.
    // Part of the M3 surface-elevation toolkit; no screen in this phase has
    // needed an explicit divider line yet (spacing/containers do the job),
    // kept ready for when one does.
    #[allow(dead_code)]
    pub fn divider(theme: &Theme) -> container::Style {
        let p = roles(theme);
        container::Style {
            background: Some(Background::Color(p.background.strong.color)),
            ..container::Style::default()
        }
    }

    /// A row in a list that's currently selected (the active library item).
    pub fn selected(theme: &Theme) -> container::Style {
        let p = roles(theme);
        container::Style {
            background: Some(Background::Color(p.primary.weak.color)),
            text_color: Some(p.primary.weak.text),
            border: Border {
                radius: Radius::from(8.0),
                ..Border::default()
            },
            ..container::Style::default()
        }
    }

    /// A small status chip background, keyed by semantic role.
    pub fn chip(role: Role) -> impl Fn(&Theme) -> container::Style {
        move |theme| {
            let p = roles(theme);
            let pair = match role {
                Role::Success => p.success.weak,
                Role::Warning => p.warning.weak,
                Role::Danger => p.danger.weak,
                Role::Neutral => p.background.strong,
            };
            container::Style {
                background: Some(Background::Color(pair.color)),
                text_color: Some(pair.text),
                border: Border {
                    radius: Radius::from(999.0), // pill
                    ..Border::default()
                },
                ..container::Style::default()
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Success,
    Warning,
    Danger,
    Neutral,
}

/// Button styles - the M3 button family (filled / tonal / outlined / text),
/// plus the icon-only buttons the title bar and nav rail use.
pub mod button_style {
    use super::*;
    use button::Status;

    fn pressed_overlay(color: Color, status: Status) -> Color {
        match status {
            Status::Hovered => Color { a: (color.a * 0.92).max(0.0), ..color },
            Status::Pressed => Color { a: (color.a * 0.82).max(0.0), ..color },
            Status::Active | Status::Disabled => color,
        }
    }

    /// The emphasized call-to-action: "Spelen", "Installeren".
    pub fn filled(theme: &Theme, status: Status) -> button::Style {
        let p = roles(theme);
        let pair = p.primary.base;
        let background = if status == Status::Disabled {
            p.background.strong.color
        } else {
            pressed_overlay(pair.color, status)
        };
        button::Style {
            background: Some(Background::Color(background)),
            text_color: if status == Status::Disabled {
                p.background.strong.text
            } else {
                pair.text
            },
            border: Border {
                radius: Radius::from(8.0),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }

    /// A softer filled button for secondary actions: "Vriendenlijst",
    /// "Instellingen opslaan".
    pub fn tonal(theme: &Theme, status: Status) -> button::Style {
        let p = roles(theme);
        let pair = p.primary.weak;
        button::Style {
            background: Some(Background::Color(pressed_overlay(pair.color, status))),
            text_color: pair.text,
            border: Border {
                radius: Radius::from(8.0),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }

    /// An outlined button: "Annuleren", secondary choices in a dialog.
    // Design-system piece for future dialogs/secondary-choice rows; no
    // screen in this phase needs a bordered secondary button yet.
    #[allow(dead_code)]
    pub fn outlined(theme: &Theme, status: Status) -> button::Style {
        let p = roles(theme);
        let border_color = match status {
            Status::Hovered | Status::Pressed => p.primary.base.color,
            Status::Active | Status::Disabled => p.background.strong.color,
        };
        button::Style {
            background: None,
            text_color: p.background.base.text,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(8.0),
            },
            ..button::Style::default()
        }
    }

    /// A no-background text button: "Uitloggen", inline links.
    pub fn text(theme: &Theme, status: Status) -> button::Style {
        let p = roles(theme);
        let text_color = match status {
            Status::Hovered | Status::Pressed => p.primary.base.color,
            Status::Active => p.background.base.text,
            Status::Disabled => p.background.strong.color,
        };
        button::Style {
            background: None,
            text_color,
            ..button::Style::default()
        }
    }

    /// The destructive variant of [`text`]/[`outlined`]: "Verwijderen",
    /// "Installatie verwijderen".
    pub fn danger(theme: &Theme, status: Status) -> button::Style {
        let p = roles(theme);
        let pair = p.danger.base;
        button::Style {
            background: match status {
                Status::Hovered | Status::Pressed => Some(Background::Color(pressed_overlay(pair.color, status))),
                Status::Active | Status::Disabled => None,
            },
            text_color: match status {
                Status::Hovered | Status::Pressed => pair.text,
                Status::Active | Status::Disabled => pair.color,
            },
            border: Border {
                color: pair.color,
                width: 1.0,
                radius: Radius::from(8.0),
            },
            ..button::Style::default()
        }
    }

    /// A borderless icon button (title bar, nav rail) that only shows a
    /// faint tint on hover/press - optionally in the "this one closes the
    /// window" red-on-hover flavor used by the title bar's close button.
    pub fn icon(destructive: bool) -> impl Fn(&Theme, Status) -> button::Style {
        move |theme, status| {
            let p = roles(theme);
            let hover_color = if destructive { p.danger.base.color } else { p.background.strong.color };
            let background = match status {
                Status::Hovered => Some(Background::Color(Color { a: 0.85, ..hover_color })),
                Status::Pressed => Some(Background::Color(hover_color)),
                Status::Active | Status::Disabled => None,
            };
            let text_color = match (status, destructive) {
                (Status::Hovered | Status::Pressed, true) => Color::WHITE,
                _ => p.background.base.text,
            };
            button::Style {
                background,
                text_color,
                border: Border {
                    radius: Radius::from(6.0),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        }
    }

    /// A left-rail navigation icon: a filled pill when `selected`, otherwise
    /// the same faint hover tint as [`icon`].
    pub fn nav_rail(selected: bool) -> impl Fn(&Theme, Status) -> button::Style {
        move |theme, status| {
            let p = roles(theme);
            if selected {
                return button::Style {
                    background: Some(Background::Color(p.primary.weak.color)),
                    text_color: p.primary.weak.text,
                    border: Border {
                        radius: Radius::from(10.0),
                        ..Border::default()
                    },
                    ..button::Style::default()
                };
            }
            icon(false)(theme, status)
        }
    }
}

/// Text input style: a flat, filled M3 field that only grows a visible
/// border on focus, with a danger variant for a rejected login/code.
pub mod input_style {
    use super::*;
    use text_input::Status;

    fn base(theme: &Theme, status: Status, invalid: bool) -> text_input::Style {
        let p = roles(theme);
        let border_color = if invalid {
            p.danger.base.color
        } else {
            match status {
                Status::Focused { .. } => p.primary.base.color,
                _ => Color::TRANSPARENT,
            }
        };
        text_input::Style {
            background: Background::Color(p.background.weaker.color),
            border: Border {
                color: border_color,
                width: if matches!(status, Status::Focused { .. }) || invalid { 2.0 } else { 1.0 },
                radius: Radius::from(8.0),
            },
            icon: p.background.strong.color,
            placeholder: p.background.strong.color,
            value: p.background.base.text,
            selection: p.primary.weak.color,
        }
    }

    pub fn normal(theme: &Theme, status: Status) -> text_input::Style {
        base(theme, status, false)
    }

    // Validation-error variant of the text input (red outline); no screen
    // in this phase does live field validation yet, e.g. a login error
    // highlighting the wrong field - kept ready for that.
    #[allow(dead_code)]
    pub fn invalid(theme: &Theme, status: Status) -> text_input::Style {
        base(theme, status, true)
    }
}

/// Checkbox style matching the rest of the filled M3 look (a filled
/// primary square when checked, a faint outline otherwise).
pub fn checkbox_style(theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let p = roles(theme);
    let checked = matches!(
        status,
        checkbox::Status::Active { is_checked: true } | checkbox::Status::Hovered { is_checked: true }
    );
    checkbox::Style {
        background: if checked {
            Background::Color(p.primary.base.color)
        } else {
            Background::Color(Color::TRANSPARENT)
        },
        icon_color: p.primary.base.text,
        border: Border {
            color: if checked { p.primary.base.color } else { p.background.strong.color },
            width: 1.5,
            radius: Radius::from(4.0),
        },
        text_color: Some(p.background.base.text),
    }
}

/// The install/download progress bar: primary-colored fill on a faint
/// track, the standard M3 linear indicator.
pub fn progress_style(theme: &Theme) -> progress_bar::Style {
    let p = roles(theme);
    progress_bar::Style {
        background: Background::Color(p.background.strong.color),
        bar: Background::Color(p.primary.base.color),
        border: Border {
            radius: Radius::from(999.0),
            ..Border::default()
        },
    }
}

/// Four-sided padding in CSS shorthand order (top, right, bottom, left) -
/// this iced version's `Padding` only has `From` impls for a scalar or a
/// `[top_bottom, left_right]` pair, not a 4-element array, so call sites
/// that need all four sides independent go through this instead of
/// `.padding([a, b, c, d])`.
pub fn padding4(top: f32, right: f32, bottom: f32, left: f32) -> iced::Padding {
    iced::Padding::new(0.0).top(top).right(right).bottom(bottom).left(left)
}

/// `Space::new()` takes no constructor arguments in this iced version (size
/// is set via its `.width()`/`.height()` builder methods) - this tiny
/// helper keeps every call site elsewhere in the crate as the familiar
/// two-argument `space(w, h)` shape instead of repeating the builder chain.
pub fn space(width: impl Into<iced::Length>, height: impl Into<iced::Length>) -> iced::widget::Space {
    iced::widget::Space::new().width(width).height(height)
}

/// A soft drop shadow for elevated/floating surfaces (the title bar, modal
/// dialogs) - kept as one named constant so elevation reads consistently.
// Not yet applied anywhere - this phase's title bar and cards use flat M3
// tonal surfaces instead of a shadow, but a future modal/popover will want
// this.
#[allow(dead_code)]
pub fn floating_shadow() -> Shadow {
    Shadow {
        color: Color { a: 0.35, ..Color::BLACK },
        offset: Vector::new(0.0, 2.0),
        blur_radius: 10.0,
    }
}
