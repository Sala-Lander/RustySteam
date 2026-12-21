//! The look of the client: a true-black Material Design 3 dark theme with a
//! switchable accent (5 presets, same idea as Google's own dark-mode brand
//! colors), used the way M3 intends - sparingly, as status and emphasis.
//!
//! Unlike the first UI pass, this isn't built on iced's auto-derived
//! `Extended` palette (which only gives a handful of tonal rungs per role
//! and can't be hand-tuned per step) - the design reference (a Material 3
//! HTML/CSS mock-up the user supplied) names *exact* surface/outline/accent
//! hex values and a pill-shaped (999px) button/nav language, so this module
//! hand-rolls that same token set as plain constants + an [`Accent`] enum,
//! and every style helper below reads from those tokens directly.
//!
//! Everything a screen needs to draw itself lives in the `surface`,
//! `button_style`, `input_style`, `chip`, `switch_style` and `progress`
//! submodules here - screens import *these*, never raw colors, so the
//! look stays consistent and the accent swap in Settings repaints the
//! whole app for free.

use iced::border::Radius;
use iced::widget::{button, container, progress_bar, text_input, toggler};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

/// Parse a `#rrggbb` literal into a [`Color`] - lets every token below be
/// written as the exact hex from the CSS reference instead of hand-divided
/// floats, so the two stay trivially diffable against each other.
const fn hex(rgb: u32) -> Color {
    Color {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

fn with_alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

/// Flattens `fg` at `alpha` over an opaque `bg` into one solid color -
/// used where iced needs a plain `Color` (a gradient stop, say) but the
/// reference expresses the same tint as a translucent layer over a solid
/// background.
pub fn mix(fg: Color, bg: Color, alpha: f32) -> Color {
    Color {
        r: fg.r * alpha + bg.r * (1.0 - alpha),
        g: fg.g * alpha + bg.g * (1.0 - alpha),
        b: fg.b * alpha + bg.b * (1.0 - alpha),
        a: 1.0,
    }
}

// ---------- neutral surface ladder (真black, per the brief: "mooi zwart"
// first, accents second - deliberately darker/more neutral than M3's usual
// `#121212` dark-surface default) ----------
pub const BACKDROP: Color = hex(0x030304); // window-behind-window page color
pub const BACKGROUND: Color = hex(0x070708);
pub const SURFACE: Color = hex(0x0b0b0d);
pub const SURFACE_LOW: Color = hex(0x101013);
pub const SURFACE_CONTAINER: Color = hex(0x151519);
pub const SURFACE_HIGH: Color = hex(0x1d1d22);
pub const SURFACE_HIGHEST: Color = hex(0x28282e);
pub const ON_SURFACE: Color = hex(0xe7e7ec);
pub const ON_SURFACE_VARIANT: Color = hex(0xa6a6b2);
pub const OUTLINE: Color = hex(0x74747f);
pub const OUTLINE_VARIANT: Color = hex(0x2e2e35);

pub const ERROR: Color = hex(0xffb4ab);
pub const ERROR_CONTAINER: Color = hex(0x93000a);
pub const ON_ERROR_CONTAINER: Color = hex(0xffdad6);
pub const SUCCESS: Color = hex(0x86d993);
pub const WARNING: Color = hex(0xffd27a);

pub const INVERSE_SURFACE: Color = hex(0xe6e6ea);
pub const INVERSE_ON_SURFACE: Color = hex(0x1b1b1f);

/// One of the five switchable look-and-feel accents from the Settings
/// screen's "Weergave" card - matches the mock-up's `data-accent` values
/// one for one (`blauw`/`groen`/`amber`/`violet`/`roze`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Accent {
    #[default]
    Blue,
    Green,
    Amber,
    Violet,
    Pink,
}

impl Accent {
    pub const ALL: [Accent; 5] = [Accent::Blue, Accent::Green, Accent::Amber, Accent::Violet, Accent::Pink];

    pub fn label(self) -> &'static str {
        match self {
            Accent::Blue => "Blauw",
            Accent::Green => "Groen",
            Accent::Amber => "Amber",
            Accent::Violet => "Violet",
            Accent::Pink => "Roze",
        }
    }

    /// (primary, on_primary, primary_container, on_primary_container,
    /// secondary, secondary_container, on_secondary_container, tertiary)
    fn tones(self) -> AccentTones {
        match self {
            Accent::Blue => AccentTones {
                primary: hex(0xa8c7fa),
                on_primary: hex(0x062e6f),
                primary_container: hex(0x0842a0),
                on_primary_container: hex(0xd3e3fd),
                secondary_container: hex(0x123a5e),
                on_secondary_container: hex(0xd0e7ff),
                tertiary: hex(0xf0b8ff),
            },
            Accent::Green => AccentTones {
                primary: hex(0x8bd995),
                on_primary: hex(0x00391a),
                primary_container: hex(0x0a5228),
                on_primary_container: hex(0xa7f5b0),
                secondary_container: hex(0x164a2a),
                on_secondary_container: hex(0xc4f0c9),
                tertiary: hex(0xf8d478),
            },
            Accent::Amber => AccentTones {
                primary: hex(0xffbe6a),
                on_primary: hex(0x432c00),
                primary_container: hex(0x5f4100),
                on_primary_container: hex(0xffdfb3),
                secondary_container: hex(0x4c3a0a),
                on_secondary_container: hex(0xffe2a8),
                tertiary: hex(0x9ad3ff),
            },
            Accent::Violet => AccentTones {
                primary: hex(0xcfbcff),
                on_primary: hex(0x36236b),
                primary_container: hex(0x4d3a82),
                on_primary_container: hex(0xe9ddff),
                secondary_container: hex(0x3b2f63),
                on_secondary_container: hex(0xe8ddff),
                tertiary: hex(0x9fd8ff),
            },
            Accent::Pink => AccentTones {
                primary: hex(0xffb1c8),
                on_primary: hex(0x650030),
                primary_container: hex(0x8c1d4b),
                on_primary_container: hex(0xffd9e2),
                secondary_container: hex(0x56303c),
                on_secondary_container: hex(0xffd9e2),
                tertiary: hex(0xb6d2ff),
            },
        }
    }
}

#[derive(Clone, Copy)]
struct AccentTones {
    primary: Color,
    on_primary: Color,
    primary_container: Color,
    on_primary_container: Color,
    secondary_container: Color,
    on_secondary_container: Color,
    tertiary: Color,
}

/// Everything a view needs to pick a color, bundled so it can be threaded
/// through `view()` calls as one value instead of a loose `Accent` that
/// each call site would have to re-derive tones from.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tokens {
    pub accent: Accent,
}

impl Tokens {
    fn tones(self) -> AccentTones {
        self.accent.tones()
    }

    pub fn primary(self) -> Color {
        self.tones().primary
    }
    pub fn on_primary(self) -> Color {
        self.tones().on_primary
    }
    pub fn primary_container(self) -> Color {
        self.tones().primary_container
    }
    pub fn on_primary_container(self) -> Color {
        self.tones().on_primary_container
    }
    pub fn secondary_container(self) -> Color {
        self.tones().secondary_container
    }
    pub fn on_secondary_container(self) -> Color {
        self.tones().on_secondary_container
    }
    pub fn tertiary(self) -> Color {
        self.tones().tertiary
    }
}

/// The app's iced [`Theme`] is always the stock dark palette - every actual
/// color used anywhere in this crate comes from the constants/[`Tokens`]
/// above instead, so the accent switch (which iced's `Theme` can't express
/// on its own, since `Palette` has exactly one `primary`) just means
/// re-rendering with a different [`Tokens`] value, no theme rebuild needed.
pub fn theme() -> Theme {
    Theme::custom(
        "RustySteam Dark".to_string(),
        iced::theme::Palette {
            background: BACKGROUND,
            text: ON_SURFACE,
            primary: hex(0xa8c7fa),
            success: SUCCESS,
            warning: WARNING,
            danger: ERROR,
        },
    )
}

pub mod color {
    use super::*;

    pub fn text(_theme: &Theme) -> Color {
        ON_SURFACE
    }
    pub fn muted(_theme: &Theme) -> Color {
        ON_SURFACE_VARIANT
    }
    pub fn outline(_theme: &Theme) -> Color {
        OUTLINE
    }
    pub fn success(_theme: &Theme) -> Color {
        SUCCESS
    }
    pub fn warning(_theme: &Theme) -> Color {
        WARNING
    }
    pub fn danger(_theme: &Theme) -> Color {
        ERROR
    }
}

/// Pill radius used by every "chip"-shaped control (filled/tonal buttons,
/// nav items, status/filter chips, switches) - the single number that
/// makes the whole UI read as M3 rather than the previous pass's boxier
/// 8px-radius look.
pub const PILL: f32 = 999.0;

/// Container styles - the app's "surface" ladder, named by M3 elevation
/// intent rather than by raw tone.
pub mod surface {
    use super::*;

    pub fn backdrop(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(BACKDROP)),
            text_color: Some(ON_SURFACE),
            ..container::Style::default()
        }
    }

    /// The window's base surface - whatever sits directly under a screen.
    pub fn base(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE)),
            text_color: Some(ON_SURFACE),
            ..container::Style::default()
        }
    }

    /// One elevation step down from `base` - the sidebar, the title bar.
    pub fn low(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_LOW)),
            text_color: Some(ON_SURFACE),
            ..container::Style::default()
        }
    }

    /// Cards, rows, the list pane - the surface a screen's content sits on.
    pub fn card(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_CONTAINER)),
            text_color: Some(ON_SURFACE),
            border: Border {
                color: OUTLINE_VARIANT,
                width: 1.0,
                radius: Radius::from(16.0),
            },
            ..container::Style::default()
        }
    }

    /// Same tone as [`card`] but square-ish corners, for a row inside a
    /// list rather than a standalone card.
    pub fn row(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_CONTAINER)),
            text_color: Some(ON_SURFACE),
            border: Border {
                color: OUTLINE_VARIANT,
                width: 1.0,
                radius: Radius::from(14.0),
            },
            ..container::Style::default()
        }
    }

    /// Two steps up - a hovered/selected row, a popover.
    pub fn high(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_HIGH)),
            text_color: Some(ON_SURFACE),
            border: Border {
                radius: Radius::from(14.0),
                ..Border::default()
            },
            ..container::Style::default()
        }
    }

    /// A row in a list that's currently selected (the active library item)
    /// - a subtle tonal fill plus the mock-up's left accent bar is drawn by
    /// the caller (see `widgets::game_tile::library_row`).
    pub fn selected(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_HIGH)),
            text_color: Some(ON_SURFACE),
            border: Border {
                radius: Radius::from(14.0),
                ..Border::default()
            },
            ..container::Style::default()
        }
    }

    pub fn divider(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(OUTLINE_VARIANT)),
            ..container::Style::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Success,
    Warning,
    Danger,
    Neutral,
    /// Tinted with the current accent instead of a fixed semantic color -
    /// the "downloading" status chip.
    Accent,
}

/// A small status-chip background, keyed by semantic role (and the
/// current accent, for [`Role::Accent`]).
pub fn chip_style(role: Role, tokens: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let (bg, fg) = match role {
            Role::Success => (with_alpha(SUCCESS, 0.14), SUCCESS),
            Role::Warning => (with_alpha(WARNING, 0.14), WARNING),
            Role::Danger => (with_alpha(ERROR, 0.14), ERROR),
            Role::Accent => (with_alpha(tokens.primary(), 0.12), tokens.primary()),
            Role::Neutral => (SURFACE_HIGH, ON_SURFACE_VARIANT),
        };
        container::Style {
            background: Some(Background::Color(bg)),
            text_color: Some(fg),
            // The reference's `.status-chip` is only lightly rounded
            // (border-radius: 8px) - a pill here would be a visible
            // mismatch, since these chips sit right next to 8px-radius
            // filter chips of the same height.
            border: Border {
                radius: Radius::from(8.0),
                ..Border::default()
            },
            ..container::Style::default()
        }
    }
}

/// Button styles - the M3 button family (filled / tonal / outlined /
/// text), all pill-shaped per the reference, plus icon-only/nav buttons.
pub mod button_style {
    use super::*;
    use button::Status;

    fn pressed_overlay(color: Color, status: Status) -> Color {
        match status {
            Status::Hovered => with_alpha(color, (color.a * 0.92).max(0.0)),
            Status::Pressed => with_alpha(color, (color.a * 0.82).max(0.0)),
            Status::Active | Status::Disabled => color,
        }
    }

    /// The emphasized call-to-action: "Spelen", "Installeren".
    pub fn filled(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            let background = if status == Status::Disabled {
                SURFACE_HIGHEST
            } else {
                pressed_overlay(tokens.primary(), status)
            };
            button::Style {
                background: Some(Background::Color(background)),
                text_color: if status == Status::Disabled { ON_SURFACE_VARIANT } else { tokens.on_primary() },
                border: Border {
                    radius: Radius::from(PILL),
                    ..Border::default()
                },
                shadow: if status == Status::Hovered {
                    Shadow { color: with_alpha(Color::BLACK, 0.3), offset: Vector::new(0.0, 1.0), blur_radius: 3.0 }
                } else {
                    Shadow::default()
                },
                ..button::Style::default()
            }
        }
    }

    /// A softer filled button for secondary actions: "Bijwerken", tonal
    /// chips, segmented-control selection.
    pub fn tonal(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: Some(Background::Color(pressed_overlay(tokens.secondary_container(), status))),
            text_color: tokens.on_secondary_container(),
            border: Border {
                radius: Radius::from(PILL),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }

    /// An outlined pill button: secondary choices like "Eigenschappen".
    /// The reference's `.btn.outlined` keeps the outline neutral but
    /// tints the label with the current accent's primary tone.
    pub fn outlined(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            let background = match status {
                Status::Hovered => Some(Background::Color(with_alpha(Color::WHITE, 0.06))),
                _ => None,
            };
            button::Style {
                background,
                text_color: tokens.primary(),
                border: Border { color: OUTLINE, width: 1.0, radius: Radius::from(PILL) },
                ..button::Style::default()
            }
        }
    }

    /// The same outlined pill, but for a destructive choice ("Annuleren"
    /// on an active download) - `.btn.outlined.error` in the reference:
    /// same neutral outline, error-red label.
    pub fn outlined_danger(_theme: &Theme, status: Status) -> button::Style {
        let background = match status {
            Status::Hovered | Status::Pressed => Some(Background::Color(with_alpha(ERROR, 0.1))),
            Status::Active | Status::Disabled => None,
        };
        button::Style {
            background,
            text_color: ERROR,
            border: Border { color: OUTLINE, width: 1.0, radius: Radius::from(PILL) },
            ..button::Style::default()
        }
    }

    /// A no-background text button: "Uitloggen", inline links, "Preview:
    /// ga direct naar..." style skip links.
    pub fn text(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            let text_color = match status {
                Status::Hovered | Status::Pressed => tokens.primary(),
                Status::Active => ON_SURFACE_VARIANT,
                Status::Disabled => OUTLINE,
            };
            button::Style { background: None, text_color, ..button::Style::default() }
        }
    }

    /// The destructive variant: "Verwijderen", "Afmelden".
    pub fn danger(_theme: &Theme, status: Status) -> button::Style {
        let pair = ERROR;
        button::Style {
            background: match status {
                Status::Hovered | Status::Pressed => Some(Background::Color(with_alpha(pair, 0.14))),
                Status::Active | Status::Disabled => None,
            },
            text_color: pair,
            border: Border {
                radius: Radius::from(PILL),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }

    /// A borderless icon button (title bar, search-clear) - a faint tint
    /// on hover/press, optionally the "this one closes the window" red.
    pub fn icon(destructive: bool) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            let hover_color = if destructive { hex(0xc42b1c) } else { Color::WHITE };
            let hover_alpha = if destructive { 1.0 } else { 0.08 };
            let background = match status {
                Status::Hovered => Some(Background::Color(with_alpha(hover_color, hover_alpha))),
                Status::Pressed => Some(Background::Color(with_alpha(hover_color, hover_alpha * 1.4))),
                Status::Active | Status::Disabled => None,
            };
            let text_color = match (status, destructive) {
                (Status::Hovered | Status::Pressed, true) => Color::WHITE,
                _ => ON_SURFACE_VARIANT,
            };
            button::Style {
                background,
                text_color,
                border: Border { radius: Radius::from(8.0), ..Border::default() },
                ..button::Style::default()
            }
        }
    }

    /// A left-rail navigation pill: filled with the secondary-container
    /// tone when `selected`, otherwise a faint hover tint.
    pub fn nav_rail(selected: bool, tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            if selected {
                return button::Style {
                    background: Some(Background::Color(tokens.secondary_container())),
                    text_color: tokens.on_secondary_container(),
                    border: Border {
                        radius: Radius::from(PILL),
                        ..Border::default()
                    },
                    ..button::Style::default()
                };
            }
            let background = match status {
                Status::Hovered => Some(Background::Color(with_alpha(Color::WHITE, 0.06))),
                _ => None,
            };
            button::Style {
                background,
                text_color: match status {
                    Status::Hovered | Status::Pressed => ON_SURFACE,
                    _ => ON_SURFACE_VARIANT,
                },
                border: Border { radius: Radius::from(PILL), ..Border::default() },
                ..button::Style::default()
            }
        }
    }

    /// A chip-shaped filter toggle: "Alles" / "Geïnstalleerd" / ... in the
    /// library sidebar.
    pub fn filter_chip(selected: bool, tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            if selected {
                return button::Style {
                    background: Some(Background::Color(tokens.secondary_container())),
                    text_color: tokens.on_secondary_container(),
                    border: Border { radius: Radius::from(8.0), ..Border::default() },
                    ..button::Style::default()
                };
            }
            let background = match status {
                Status::Hovered => Some(Background::Color(with_alpha(Color::WHITE, 0.06))),
                _ => None,
            };
            button::Style {
                background,
                text_color: match status {
                    Status::Hovered | Status::Pressed => ON_SURFACE,
                    _ => ON_SURFACE_VARIANT,
                },
                border: Border { color: OUTLINE, width: 1.0, radius: Radius::from(8.0) },
                ..button::Style::default()
            }
        }
    }

    /// Where a [`segmented`] member sits in its row - the reference's
    /// `.segmented` is one continuous pill (`overflow: hidden` on the
    /// outer row), so only the first/last member actually curves; a
    /// middle member is square so the fills butt up against each other
    /// with no visible gap.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum SegPos {
        Only,
        First,
        Middle,
        Last,
    }

    /// One member of a segmented control (the download speed-limit
    /// picker): part of one continuous outlined capsule, selected state
    /// uses the tonal fill.
    pub fn segmented(pos: SegPos, selected: bool, tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            let radius = match pos {
                SegPos::Only => Radius::from(PILL),
                SegPos::First => Radius { top_left: PILL, bottom_left: PILL, top_right: 0.0, bottom_right: 0.0 },
                SegPos::Last => Radius { top_right: PILL, bottom_right: PILL, top_left: 0.0, bottom_left: 0.0 },
                SegPos::Middle => Radius::from(0.0),
            };
            // A divider between members, drawn as each member's own
            // border so the row never needs to clip its children - only
            // the first/last member's outer corners are ever rounded.
            let border = Border { color: OUTLINE, width: 1.0, radius };
            if selected {
                return button::Style {
                    background: Some(Background::Color(tokens.secondary_container())),
                    text_color: tokens.on_secondary_container(),
                    border,
                    ..button::Style::default()
                };
            }
            let background = match status {
                Status::Hovered => Some(Background::Color(with_alpha(Color::WHITE, 0.06))),
                _ => None,
            };
            button::Style {
                background,
                text_color: match status {
                    Status::Hovered | Status::Pressed => ON_SURFACE,
                    _ => ON_SURFACE_VARIANT,
                },
                border,
                ..button::Style::default()
            }
        }
    }

    /// A library/list row acting as a button: transparent, a faint hover
    /// tint, no visible border (the selection bar is drawn separately).
    pub fn plain_row(_theme: &Theme, status: Status) -> button::Style {
        let background = match status {
            Status::Hovered => Some(Background::Color(with_alpha(Color::WHITE, 0.055))),
            _ => None,
        };
        button::Style {
            background,
            text_color: ON_SURFACE,
            border: Border { radius: Radius::from(14.0), ..Border::default() },
            ..button::Style::default()
        }
    }
}

/// Text input style: a flat, filled M3 field that only grows a visible
/// border on focus, with a danger variant for a rejected login/code.
pub mod input_style {
    use super::*;
    use text_input::Status;

    fn base(status: Status, invalid: bool, tokens: Tokens) -> text_input::Style {
        let border_color = if invalid {
            ERROR
        } else {
            match status {
                Status::Focused { .. } => tokens.primary(),
                Status::Hovered => OUTLINE,
                _ => OUTLINE_VARIANT,
            }
        };
        text_input::Style {
            background: Background::Color(SURFACE_LOW),
            border: Border {
                color: border_color,
                width: if matches!(status, Status::Focused { .. }) || invalid { 2.0 } else { 1.0 },
                radius: Radius::from(12.0),
            },
            icon: ON_SURFACE_VARIANT,
            placeholder: ON_SURFACE_VARIANT,
            value: ON_SURFACE,
            selection: with_alpha(tokens.primary(), 0.35),
        }
    }

    pub fn normal(tokens: Tokens) -> impl Fn(&Theme, Status) -> text_input::Style {
        move |_theme, status| base(status, false, tokens)
    }

    pub fn invalid(tokens: Tokens) -> impl Fn(&Theme, Status) -> text_input::Style {
        move |_theme, status| base(status, true, tokens)
    }

    /// The Steam Guard code field: wide letter-spacing is handled by the
    /// caller (iced's `text_input` has no letter-spacing knob), this is
    /// otherwise identical to [`normal`].
    pub fn code(tokens: Tokens) -> impl Fn(&Theme, Status) -> text_input::Style {
        normal(tokens)
    }

    /// The read-only "installatiemap" field: same shape, muted text, no
    /// focus ring (it never actually takes focus/input).
    pub fn readonly(_theme: &Theme, _status: Status) -> text_input::Style {
        text_input::Style {
            background: Background::Color(SURFACE_LOW),
            border: Border { color: OUTLINE_VARIANT, width: 1.0, radius: Radius::from(12.0) },
            icon: ON_SURFACE_VARIANT,
            placeholder: ON_SURFACE_VARIANT,
            value: ON_SURFACE_VARIANT,
            selection: with_alpha(ON_SURFACE_VARIANT, 0.25),
        }
    }
}

/// The M3 switch (`toggler`): a pill track, filled with the accent and a
/// bigger knob when on.
pub fn switch_style(tokens: Tokens) -> impl Fn(&Theme, toggler::Status) -> toggler::Style {
    move |_theme, status| {
        let is_toggled = matches!(
            status,
            toggler::Status::Active { is_toggled: true } | toggler::Status::Hovered { is_toggled: true }
        );
        toggler::Style {
            background: Background::Color(if is_toggled { tokens.primary() } else { SURFACE_HIGHEST }),
            background_border_width: 2.0,
            background_border_color: if is_toggled { tokens.primary() } else { OUTLINE },
            foreground: Background::Color(if is_toggled { tokens.on_primary() } else { OUTLINE }),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: Some(ON_SURFACE),
            border_radius: Some(Radius::from(PILL)),
            padding_ratio: 0.12,
        }
    }
}

/// Checkbox style matching the rest of the filled M3 look (a filled
/// primary square when checked, a faint outline otherwise) - kept for the
/// one spot that still reads better as a checkbox than a switch
/// ("Onthoud mij" on the login form, where it sits inline in a form
/// rather than as a settings row).
pub fn checkbox_style(tokens: Tokens) -> impl Fn(&Theme, iced::widget::checkbox::Status) -> iced::widget::checkbox::Style {
    use iced::widget::checkbox;
    move |_theme, status| {
        let checked = matches!(
            status,
            checkbox::Status::Active { is_checked: true } | checkbox::Status::Hovered { is_checked: true }
        );
        checkbox::Style {
            background: if checked { Background::Color(tokens.primary()) } else { Background::Color(Color::TRANSPARENT) },
            icon_color: tokens.on_primary(),
            border: Border {
                color: if checked { tokens.primary() } else { OUTLINE },
                width: 1.5,
                radius: Radius::from(4.0),
            },
            text_color: Some(ON_SURFACE),
        }
    }
}

/// The plain (non-wave) linear progress fallback - used for the disk-space
/// meter, which the mock-up explicitly draws *without* the wave pattern
/// (`.progress.plain`, "meters that aren't progress"). The animated wave
/// variant used for installs/downloads lives in `widgets::wave_progress`.
pub fn progress_style(tokens: Tokens) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_theme| progress_bar::Style {
        background: Background::Color(tokens.secondary_container()),
        bar: Background::Color(tokens.primary()),
        border: Border { radius: Radius::from(PILL), ..Border::default() },
    }
}

/// Four-sided padding in CSS shorthand order (top, right, bottom, left).
pub fn padding4(top: f32, right: f32, bottom: f32, left: f32) -> iced::Padding {
    iced::Padding::new(0.0).top(top).right(right).bottom(bottom).left(left)
}

/// `Space::new()` takes no constructor arguments in this iced version.
pub fn space(width: impl Into<iced::Length>, height: impl Into<iced::Length>) -> iced::widget::Space {
    iced::widget::Space::new().width(width).height(height)
}

/// A soft drop shadow for elevated/floating surfaces (the login card).
pub fn floating_shadow() -> Shadow {
    Shadow {
        color: with_alpha(Color::BLACK, 0.5),
        offset: Vector::new(0.0, 20.0),
        blur_radius: 60.0,
    }
}

/// A monotonic clock shared by every continuously-animated widget (the
/// wave progress bar, the connecting spinner) - a single process-wide
/// epoch rather than threading a `Instant` through every piece of state,
/// since none of these animations need to persist/resume across restarts,
/// only to keep advancing smoothly while they're on screen.
pub fn elapsed() -> std::time::Duration {
    use std::sync::OnceLock;
    use std::time::Instant;
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed()
}
