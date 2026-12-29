use iced::border::Radius;
use iced::widget::{button, container, progress_bar, scrollable, slider, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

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

pub fn mix(fg: Color, bg: Color, alpha: f32) -> Color {
    Color {
        r: fg.r * alpha + bg.r * (1.0 - alpha),
        g: fg.g * alpha + bg.g * (1.0 - alpha),
        b: fg.b * alpha + bg.b * (1.0 - alpha),
        a: 1.0,
    }
}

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
            Accent::Blue => "Blue",
            Accent::Green => "Green",
            Accent::Amber => "Amber",
            Accent::Violet => "Violet",
            Accent::Pink => "Pink",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Accent::Blue => "blue",
            Accent::Green => "green",
            Accent::Amber => "amber",
            Accent::Violet => "violet",
            Accent::Pink => "pink",
        }
    }

    pub fn from_key(value: &str) -> Accent {
        match value.trim().to_ascii_lowercase().as_str() {
            "green" => Accent::Green,
            "amber" => Accent::Amber,
            "violet" => Accent::Violet,
            "pink" => Accent::Pink,
            _ => Accent::Blue,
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

    pub fn muted(_theme: &Theme) -> Color {
        ON_SURFACE_VARIANT
    }
}

pub const PILL: f32 = 999.0;

pub mod surface {
    use super::*;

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

    pub fn divider(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(OUTLINE_VARIANT)),
            ..container::Style::default()
        }
    }

    pub fn popover(reveal: f32) -> container::Style {
        container::Style {
            background: Some(Background::Color(SURFACE_CONTAINER)),
            text_color: Some(ON_SURFACE),
            border: Border { color: OUTLINE_VARIANT, width: 1.0, radius: Radius::from(16.0) },
            shadow: Shadow { color: with_alpha(Color::BLACK, 0.55 * reveal), offset: Vector::new(0.0, 14.0), blur_radius: 38.0 },
            ..container::Style::default()
        }
    }

    pub fn dialog(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(DIALOG_BG)),
            text_color: Some(ON_SURFACE),
            border: Border { radius: Radius::from(28.0), ..Border::default() },
            shadow: Shadow { color: with_alpha(Color::BLACK, 0.6), offset: Vector::new(0.0, 18.0), blur_radius: 56.0 },
            ..container::Style::default()
        }
    }

    pub fn snackbar(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(INVERSE_SURFACE)),
            text_color: Some(INVERSE_ON_SURFACE),
            border: Border { radius: Radius::from(12.0), ..Border::default() },
            shadow: Shadow { color: with_alpha(Color::BLACK, 0.55), offset: Vector::new(0.0, 8.0), blur_radius: 28.0 },
            ..container::Style::default()
        }
    }

    pub fn login_card(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(Color { a: 0.90, ..SURFACE_CONTAINER })),
            text_color: Some(ON_SURFACE),
            border: Border { color: OUTLINE_VARIANT, width: 1.0, radius: Radius::from(28.0) },
            shadow: floating_shadow(),
            ..container::Style::default()
        }
    }

    pub fn error_banner(_theme: &Theme) -> container::Style {
        container::Style {
            background: Some(Background::Color(with_alpha(ERROR, 0.12))),
            text_color: Some(ERROR),
            border: Border { radius: Radius::from(12.0), ..Border::default() },
            ..container::Style::default()
        }
    }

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

pub mod button_style {
    use super::*;
    use button::Status;

    fn rest(status: Status) -> bool {
        !matches!(status, Status::Disabled)
    }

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

    pub fn tonal(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: Some(Background::Color(if rest(status) { tokens.secondary_container() } else { SURFACE_HIGH })),
            text_color: if rest(status) { tokens.on_secondary_container() } else { ON_SURFACE_VARIANT },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

    pub fn outlined_danger(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ERROR } else { OUTLINE },
            border: Border { color: OUTLINE, width: 1.0, radius: Radius::from(PILL) },
            ..button::Style::default()
        }
    }

    pub fn text(tokens: Tokens) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: None,
            text_color: if rest(status) { tokens.primary() } else { OUTLINE },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

    pub fn danger(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ERROR } else { OUTLINE },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

    pub fn icon(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ON_SURFACE_VARIANT } else { OUTLINE },
            border: Border { radius: Radius::from(PILL), ..Border::default() },
            ..button::Style::default()
        }
    }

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

    pub fn plain_row(selected: bool) -> impl Fn(&Theme, Status) -> button::Style {
        move |_theme, status| button::Style {
            background: if selected { Some(Background::Color(SURFACE_HIGH)) } else { None },
            text_color: if rest(status) { ON_SURFACE } else { OUTLINE },
            border: Border { radius: Radius::from(14.0), ..Border::default() },
            ..button::Style::default()
        }
    }

    pub fn card(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: Some(Background::Color(SURFACE_CONTAINER)),
            text_color: if rest(status) { ON_SURFACE } else { OUTLINE },
            border: Border { color: OUTLINE_VARIANT, width: 1.0, radius: Radius::from(20.0) },
            shadow: if status == Status::Hovered {
                Shadow { color: with_alpha(Color::BLACK, 0.35), offset: Vector::new(0.0, 2.0), blur_radius: 8.0 }
            } else {
                Shadow::default()
            },
            ..button::Style::default()
        }
    }

    pub fn swatch(_theme: &Theme, status: Status) -> button::Style {
        button::Style {
            background: None,
            text_color: if rest(status) { ON_SURFACE_VARIANT } else { OUTLINE },
            border: Border { radius: Radius::from(12.0), ..Border::default() },
            ..button::Style::default()
        }
    }
}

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

pub fn slider_style(tokens: Tokens) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_theme, status| {
        let active = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
        slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    Background::Color(tokens.primary()),
                    Background::Color(tokens.secondary_container()),
                ),
                width: 6.0,
                border: Border { radius: Radius::from(PILL), ..Border::default() },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle {
                    radius: if active { 10.0 } else { 9.0 },
                },
                background: Background::Color(tokens.primary()),
                border_width: 3.0,
                border_color: SURFACE,
            },
        }
    }
}

pub fn progress_style(tokens: Tokens) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_theme| progress_bar::Style {
        background: Background::Color(tokens.secondary_container()),
        bar: Background::Color(tokens.primary()),
        border: Border { radius: Radius::from(PILL), ..Border::default() },
    }
}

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

pub fn padding4(top: f32, right: f32, bottom: f32, left: f32) -> iced::Padding {
    iced::Padding::new(0.0).top(top).right(right).bottom(bottom).left(left)
}

pub fn space(width: impl Into<iced::Length>, height: impl Into<iced::Length>) -> iced::widget::Space {
    iced::widget::Space::new().width(width).height(height)
}

pub fn floating_shadow() -> Shadow {
    Shadow { color: with_alpha(Color::BLACK, 0.5), offset: Vector::new(0.0, 20.0), blur_radius: 60.0 }
}

pub fn elapsed() -> std::time::Duration {
    use std::sync::OnceLock;
    use std::time::Instant;
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed()
}

pub fn now_secs() -> f32 {
    elapsed().as_secs_f32()
}
