//! The look of the client: a true-black Material Design 3 dark theme with a
//! switchable accent (5 presets, same idea as Google's own dark-mode brand
//! colors), used the way M3 intends - sparingly, as status and emphasis.
//!
//! Every color comes from the exact token set of the design reference (a
//! Material 3 HTML/CSS mock-up): surface ladder, outline tones, semantic
//! colors and the five accents. Screens read these helpers, never raw hex,
//! so switching the accent in Settings repaints the whole app for free.
//!
//! Button *shapes* live here too; the motion (state layer, ripple, hover
//! shadow fade) lives in `widgets::m3button`.

use iced::border::Radius;
use iced::widget::{button, container, progress_bar, scrollable, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

/// Parse a `#rrggbb` literal into a [`Color`].
pub const fn hex(rgb: u32) -> Color {
    Color {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

pub fn with_alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

/// Flattens `fg` at `alpha` over an opaque `bg` into one solid color.
pub fn mix(fg: Color, bg: Color, alpha: f32) -> Color {
    Color {
        r: fg.r * alpha + bg.r * (1.0 - alpha),
        g: fg.g * alpha + bg.g * (1.0 - alpha),
        b: fg.b * alpha + bg.b * (1.0 - alpha),
        a: 1.0,
    }
}

// ---------- neutral surface ladder (true black) ----------
pub const BACKDROP: Color = hex(0x030304);
pub const BACKGROUND: Color = hex(0x070708);
pub const SURFACE: Color = hex(0x0b0b0d);
pub const SURFACE_LOW: Color = hex(0x101013);
pub const SURFACE_CONTAINER: Color = hex(0x151519);
pub const SURFACE_HIGH: Color = hex(0x1d1d22);
pub const SURFACE_HIGHEST: Color = hex(0x28282e);
pub const DIALOG_BG: Color = hex(0x222227);
pub const ON_SURFACE: Color = hex(0xe7e7ec);
pub const ON_SURFACE_VARIANT: Color = hex(0xa6a6b2);
pub const OUTLINE: Color = hex(0x74747f);
pub const OUTLINE_VARIANT: Color = hex(0x2e2e35);

pub const ERROR: Color = hex(0xffb4ab);
pub const ERROR_CONTAINER: Color = hex(0x93000a);
pub const ON_ERROR_CONTAINER: Color = hex(0xffdad6);
pub const SUCCESS: Color = hex(0x86d993);
pub const WARNING: Color = hex(0xffd27a);
pub const CLOSE_HOVER: Color = hex(0xc42b1c);

pub const INVERSE_SURFACE: Color = hex(0xe6e6ea);
pub const INVERSE_ON_SURFACE: Color = hex(0x1b1b1f);
pub const INVERSE_PRIMARY: Color = hex(0x0b57d0);

/// One of the five switchable accents from Settings.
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
/// through `view()` calls as one value.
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
/// color used anywhere in this crate comes from the constants/[`Tokens`].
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

/// Pill radius used by pill-shaped controls.
pub const PILL: f32 = 999.0;

/// Container styles - the surface ladder by M3 elevation intent.
pub mod surface {
    use super::*;

    pub fn backdrop(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(BACKDROP)),
            text_color: Some(ON_SURFACE),
            ..container::Style::default()
        }
    }

    pub fn base(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE)),
            text_color: Some(ON_SURFACE),
            ..container::Style::default()
        }
    }

    pub fn low(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_LOW)),
            text_color: Some(ON_SURFACE),
            ..container::Style::default()
        }
    }

    pub fn card(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_CONTAINER)),
            text_color: Some(ON_SURFACE),
            border: Border { color: OUTLINE_VARIANT, width: 1.0, radius: Radius::from(20.0) },
            ..container::Style::default()
        }
    }

    pub fn row(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_CONTAINER)),
            text_color: Some(ON_SURFACE),
            border: Border { color: OUTLINE_VARIANT, width: 1.0, radius: Radius::from(16.0) },
            ..container::Style::default()
        }
    }

    pub fn high(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_HIGH)),
            text_color: Some(ON_SURFACE),
            border: Border { radius: Radius::from(16.0), ..Border::default() },
            ..container::Style::default()
        }
    }

    pub fn selected(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_HIGH)),
            text_color: Some(ON_SURFACE),
            border: Border { radius: Radius::from(14.0), ..Border::default() },
            ..container::Style::default()
        }
    }

    pub fn divider(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(OUTLINE_VARIANT)),
            ..container::Style::default()
        }
    }

    /// Floating profile menu in the sidebar.
    pub fn popover(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_CONTAINER)),
            text_color: Some(ON_SURFACE),
            border: Border { color: OUTLINE_VARIANT, width: 1.0, radius: Radius::from(16.0) },
            shadow: Shadow { color: with_alpha(Color::BLACK, 0.55), offset: Vector::new(0.0, 14.0), blur_radius: 38.0 },
            ..container::Style::default()
        }
    }

    /// Modal dialog surface (#222227, 28 px corners, deep shadow).
    pub fn dialog(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(DIALOG_BG)),
            text_color: Some(ON_SURFACE),
            border: Border { radius: Radius::from(28.0), ..Border::default() },
            shadow: Shadow { color: with_alpha(Color::BLACK, 0.6), offset: Vector::new(0.0, 18.0), blur_radius: 56.0 },
            ..container::Style::default()
        }
    }

    /// Inverse-surface snackbar.
    pub fn snackbar(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(INVERSE_SURFACE)),
            text_color: Some(INVERSE_ON_SURFACE),
            border: Border { radius: Radius::from(12.0), ..Border::default() },
            shadow: Shadow { color: with_alpha(Color::BLACK, 0.55), offset: Vector::new(0.0, 8.0), blur_radius: 28.0 },
            ..container::Style::default()
        }
    }

    /// Translucent login card floating above the collage.
    pub fn login_card(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(Color { a: 0.90, ..SURFACE_CONTAINER })),
            text_color: Some(ON_SURFACE),
            border: Border { color: OUTLINE_VARIANT, width: 1.0, radius: Radius::from(28.0) },
            shadow: floating_shadow(),
            ..container::Style::default()
        }
    }

    /// Warning/error banner on the login card.
    pub fn error_banner(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(with_alpha(ERROR, 0.12))),
            text_color: Some(ERROR),
            border: Border { radius: Radius::from(12.0), ..Border::default() },
            ..container::Style::default()
        }
    }

    /// Hero scrim: transparent at the top, dark at the bottom so the title
    /// stays readable on every banner.
    pub fn hero_scrim() -> Background {
        use iced::gradient::Linear;
        use iced::Radians;
        Background::Gradient(iced::Gradient::Linear(
            Linear::new(Radians(std::f32::consts::PI))
                .add_stop(0.0, Color { a: 0.02, ..BACKGROUND })
                .add_stop(0.34, Color { a: 0.10, ..BACKGROUND })
                .add_stop(0.70, Color { a: 0.58, ..BACKGROUND })
                .add_stop(1.0, Color { a: 0.95, ..BACKGROUND }),
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Success,
    Warning,
    Danger,
    Neutral,
    Accent,
}

/// A small status-chip background, keyed by semantic role.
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
            border: Border { radius: Radius::from(8.0), ..Border::default() },
            ..container::Style::default()
        }
    }
}

/// Button shapes for the M3 button family. Hover/press state layers and
/// ripples are added on top by `widgets::m3button::AnimatedButton`, which
/// draws `text_color` at 8%/12% over the base style - so every style here
/// returns the *resting* background for Active, Hovered and Pressed.
pub mod button_style {
    use super::*;
    use button::Status;

    fn rest(status: Status) -> bool {
        !matches!(status, Status::Disabled)
    }

    /// Emphasized call-to-action: "Spelen", "Installeren".
    pub fn filled(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: Some(Background::Color(if rest(status) { tokens.primary() } else { mix(tokens.primary(), SURFACE, 0.55) })),
            text_color: if rest(status) { tokens.on_primary() } else { mix(tokens.on_primary(), SURFACE, 0.55) },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            shadow: if status == Status::Hovered {
                Shadow { color: with_alpha(Color::BLACK, 0.30), offset: Vector::new(0.0, 1.0), blur_radius: 3.0 }
            } else {
                Shadow::default()
            },
            ..button::Style::default()
        }
    }

    /// Softer filled button: "Eigenschappen", tonal actions.
    pub fn tonal(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: Some(Background::Color(if rest(status) { tokens.secondary_container() } else { SURFACE_HIGH })),
            text_color: if rest(status) { tokens.on_secondary_container() } else { ON_SURFACE_VARIANT },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

    /// Outlined pill button with a primary-tinted label.
    pub fn outlined(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: None,
            text_color: if rest(status) { tokens.primary() } else { OUTLINE },
            border: Border { color: OUTLINE, width: 1.0, radius: Radius::from(PILL) },
            ..button::Style::default()
        }
    }

    /// Outlined pill with an error-red label ("Annuleren" on a download).
    pub fn outlined_danger(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ERROR } else { OUTLINE },
            border: Border { color: OUTLINE, width: 1.0, radius: Radius::from(PILL) },
            ..button::Style::default()
        }
    }

    /// Borderless text button with a primary label.
    pub fn text(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: None,
            text_color: if rest(status) { tokens.primary() } else { OUTLINE },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

    /// Muted text button ("Ander account gebruiken", skip links).
    pub fn text_muted(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ON_SURFACE_VARIANT } else { OUTLINE },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

    /// Error text button ("Verwijderen", "Afmelden").
    pub fn danger(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ERROR } else { OUTLINE },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

    /// Borderless icon button (search-clear, trash, window buttons).
    pub fn icon(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ON_SURFACE_VARIANT } else { OUTLINE },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

    /// Left-rail navigation pill.
    pub fn nav_rail(selected: bool, tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            if selected {
                return button::Style {
                    background: Some(Background::Color(tokens.secondary_container())),
                    text_color: tokens.on_secondary_container(),
                    border: Border { radius: Radius::from(PILL), ..Border::default() },
                    ..button::Style::default()
                };
            }
            button::Style {
                background: None,
                text_color: if rest(status) { ON_SURFACE_VARIANT } else { OUTLINE },
                border: Border { radius: Radius::from(PILL), ..Border::default() },
                ..button::Style::default()
            }
        }
    }

    /// Filter chip in the library sidebar.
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
            button::Style {
                background: None,
                text_color: if rest(status) { ON_SURFACE_VARIANT } else { OUTLINE },
                border: Border { color: OUTLINE, width: 1.0, radius: Radius::from(8.0) },
                ..button::Style::default()
            }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum SegPos {
        Only,
        First,
        Middle,
        Last,
    }

    /// One member of a segmented control (download speed limit).
    pub fn segmented(pos: SegPos, selected: bool, tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| {
            let radius = match pos {
                SegPos::Only => Radius::from(PILL),
                SegPos::First => Radius { top_left: PILL, bottom_left: PILL, top_right: 0.0, bottom_right: 0.0 },
                SegPos::Last => Radius { top_right: PILL, bottom_right: PILL, top_left: 0.0, bottom_left: 0.0 },
                SegPos::Middle => Radius::from(0.0),
            };
            let border = Border { color: OUTLINE, width: 1.0, radius };
            if selected {
                return button::Style {
                    background: Some(Background::Color(tokens.secondary_container())),
                    text_color: tokens.on_secondary_container(),
                    border,
                    ..button::Style::default()
                };
            }
            button::Style {
                background: None,
                text_color: if rest(status) { ON_SURFACE_VARIANT } else { OUTLINE },
                border,
                ..button::Style::default()
            }
        }
    }

    /// Library list row acting as a button.
    pub fn plain_row(selected: bool, tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: if selected { Some(Background::Color(SURFACE_HIGH)) } else { None },
            text_color: if rest(status) { ON_SURFACE } else { OUTLINE },
            border: Border { radius: Radius::from(14.0), ..Border::default() },
            shadow: if selected {
                Shadow { color: with_alpha(tokens.primary(), 0.0), offset: Vector::new(0.0, 0.0), blur_radius: 0.0 }
            } else {
                Shadow::default()
            },
            ..button::Style::default()
        }
    }

    /// Accent swatch (color dot + label drawn by the caller).
    pub fn swatch(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ON_SURFACE_VARIANT } else { OUTLINE },
            border: Border { radius: Radius::from(12.0), ..Border::default() },
            ..button::Style::default()
        }
    }
}

/// Text field styles: filled M3 fields with a primary focus border, error
/// and read-only variants, plus the pill search field of the library.
pub mod input_style {
    use super::*;
    use text_input::Status;

    fn base(status: Status, invalid: bool, tokens: Tokens) -> text_input::Style {
        let focused = matches!(status, Status::Focused { .. });
        let border_color = if invalid {
            ERROR
        } else if focused {
            tokens.primary()
        } else {
            OUTLINE
        };
        text_input::Style {
            background: Background::Color(SURFACE_LOW),
            border: Border { color: border_color, width: if focused || invalid { 2.0 } else { 1.0 }, radius: Radius::from(12.0) },
            icon: ON_SURFACE_VARIANT,
            placeholder: with_alpha(ON_SURFACE_VARIANT, 0.85),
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

    pub fn code(tokens: Tokens) -> impl Fn(&Theme, Status) -> text_input::Style {
        normal(tokens)
    }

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

    /// Pill-shaped search input: transparent until focused, then outlined in
    /// the accent and slightly darker.
    pub fn search(tokens: Tokens) -> impl Fn(&Theme, Status) -> text_input::Style {
        move |_theme, status| {
            let focused = matches!(status, Status::Focused { .. });
            text_input::Style {
                background: Background::Color(if focused { SURFACE_LOW } else { SURFACE_CONTAINER }),
                border: Border {
                    color: if focused { tokens.primary() } else { Color::TRANSPARENT },
                    width: 1.0,
                    radius: Radius::from(PILL),
                },
                icon: ON_SURFACE_VARIANT,
                placeholder: with_alpha(ON_SURFACE_VARIANT, 0.85),
                value: ON_SURFACE,
                selection: with_alpha(tokens.primary(), 0.35),
            }
        }
    }
}

/// Plain linear progress for the disk-space meter (no wave).
pub fn progress_style(tokens: Tokens) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_theme| progress_bar::Style {
        background: Background::Color(tokens.secondary_container()),
        bar: Background::Color(tokens.primary()),
        border: Border { radius: Radius::from(PILL), ..Border::default() },
    }
}

/// Thin overlay scrollbar in the surface-highest tone.
pub fn scrollable_style(_theme: &Theme, _status: scrollable::Status) -> scrollable::Style {
    let rail = scrollable::Rail {
        background: None,
        border: Border { radius: Radius::from(4.0), ..Border::default() },
        scroller: scrollable::Scroller {
            background: Background::Color(SURFACE_HIGHEST),
            border: Border { radius: Radius::from(4.0), ..Border::default() },
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: Background::Color(SURFACE_HIGH),
            border: Border { radius: Radius::from(8.0), ..Border::default() },
            shadow: floating_shadow(),
            icon: ON_SURFACE_VARIANT,
        },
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

/// A soft drop shadow for elevated/floating surfaces.
pub fn floating_shadow() -> Shadow {
    Shadow { color: with_alpha(Color::BLACK, 0.5), offset: Vector::new(0.0, 20.0), blur_radius: 60.0 }
}

/// A monotonic clock shared by every continuously-animated widget (wave
/// progress bars, spinners) - one process-wide epoch.
pub fn elapsed() -> std::time::Duration {
    use std::sync::OnceLock;
    use std::time::Instant;
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed()
}

pub fn now_secs() -> f32 {
    elapsed().as_secs_f32()
}
