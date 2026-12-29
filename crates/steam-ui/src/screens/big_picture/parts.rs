use iced::font::Weight;
use iced::widget::{column, container, image, mouse_area, row, stack, text, Column, Container, Row, Text};
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Length, Shadow, Size, Theme, Vector,
};

use crate::data::model::{Account, Game};
use crate::icons::{self, icon};
use crate::screens::big_picture::{Message, Tab};
use crate::screens::library;
use crate::theme::{self, Tokens};

pub const BG: Color = theme::hex(0x131316);
pub const CARD: Color = theme::hex(0x1C1B1F);
pub const CARD_HIGH: Color = theme::hex(0x2B2930);
pub const TEXT: Color = theme::hex(0xE6E1E5);
pub const MUTED: Color = theme::hex(0xCAC4D0);
pub const SUCCESS_BG: Color = theme::hex(0x0F3D26);
pub const SUCCESS_FG: Color = theme::hex(0x9CF2B8);
pub const WARNING_BG: Color = theme::hex(0x4A3210);
pub const WARNING_FG: Color = theme::hex(0xFFD98A);

pub const DARK_PILL: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.6 };
pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

pub const LOGO_END: Color = theme::hex(0xFFB4AB);

pub fn scale(window: Size) -> f32 {
    let w = if window.width.is_finite() && window.width > 0.0 { window.width } else { 1920.0 };
    let h = if window.height.is_finite() && window.height > 0.0 { window.height } else { 1080.0 };
    (w / 1920.0).min(h / 1080.0).clamp(0.2, 8.0)
}

pub const CANVAS_W: f32 = 1920.0;
pub const CANVAS_H: f32 = 1080.0;

pub const SIDE: f32 = 64.0;

#[derive(Clone, Copy)]
pub struct Ui {
    pub s: f32,
    pub tokens: Tokens,
}

impl Ui {
    pub fn new(tokens: Tokens, window: Size) -> Self {
        Self { s: scale(window), tokens }
    }

    pub fn f(self, v: f32) -> f32 {
        v * self.s
    }

    pub fn fixed(self, v: f32) -> Length {
        Length::Fixed(self.f(v))
    }

    pub fn pad(self, top: f32, right: f32, bottom: f32, left: f32) -> iced::Padding {
        theme::padding4(self.f(top), self.f(right), self.f(bottom), self.f(left))
    }

    pub fn pad_all(self, v: f32) -> iced::Padding {
        self.pad(v, v, v, v)
    }

    pub fn primary(self) -> Color {
        self.tokens.primary()
    }
}

fn weight(w: u16) -> Weight {
    match w {
        300 => Weight::Light,
        500 => Weight::Medium,
        600 => Weight::Semibold,
        700 => Weight::Bold,
        800 => Weight::ExtraBold,
        _ => Weight::Normal,
    }
}

pub fn label<'a>(ui: Ui, content: impl Into<String>, size: f32, w: u16, color: Color) -> Text<'a> {
    let content: String = content.into();
    text(content)
        .size(ui.f(size))
        .font(iced::Font { weight: weight(w), ..iced::Font::DEFAULT })
        .style(move |_t: &Theme| iced::widget::text::Style { color: Some(color) })
}

pub fn glow(ui: Ui) -> Shadow {
    Shadow {
        color: theme::with_alpha(ui.primary(), 0.5),
        offset: Vector::new(0.0, 0.0),
        blur_radius: ui.f(24.0),
    }
}

pub fn focus_wrap<'a>(
    ui: Ui,
    focused: bool,
    pad: f32,
    radius: f32,
    child: impl Into<Element<'a, Message>>,
) -> Container<'a, Message> {
    let primary = ui.primary();
    container(child).padding(ui.pad_all(pad)).style(move |_t: &Theme| container::Style {
        border: Border {
            color: if focused { primary } else { Color::TRANSPARENT },
            width: ui.f(3.0),
            radius: ui.f(radius).into(),
        },
        shadow: if focused { glow(ui) } else { Shadow::default() },
        ..container::Style::default()
    })
}

pub fn gap<'a>(width: Length, height: Length) -> Element<'a, Message> {
    container(theme::space(width, height)).into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Installed,
    Subscribed,
    Update,
    NotInstalled,
    ContinuePlaying,
}

pub fn badge<'a>(ui: Ui, kind: Badge) -> Element<'a, Message> {
    let (bg, fg, icon_bytes, text): (Color, Color, Option<&'static [u8]>, &'static str) = match kind {
        Badge::Installed => (SUCCESS_BG, SUCCESS_FG, Some(icons::CHECK), "Installed"),
        Badge::Subscribed => (
            ui.tokens.primary_container(),
            ui.tokens.on_primary_container(),
            Some(icons::CHECK),
            "Subscribed",
        ),
        Badge::Update => (WARNING_BG, WARNING_FG, Some(icons::DOWNLOADS), "Update available"),
        Badge::NotInstalled => (DARK_PILL, WHITE, None, "Not installed"),
        Badge::ContinuePlaying => (DARK_PILL, WHITE, None, "CONTINUE PLAYING"),
    };
    let mut content: Row<'a, Message> = Row::new().spacing(ui.f(5.0)).align_y(Alignment::Center);
    if let Some(bytes) = icon_bytes {
        content = content.push(icon(bytes, ui.f(12.0), move |_t| fg));
    }
    content = content.push(label(ui, text, 12.0, 600, fg));
    container(content)
        .padding(ui.pad(5.0, 10.0, 5.0, 10.0))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: ui.f(999.0).into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Primary,
    Secondary,
    Ghost,
}

pub fn button<'a>(
    ui: Ui,
    text_content: &'a str,
    variant: Variant,
    large: bool,
    focused: bool,
    row_index: usize,
    col: usize,
    icon_bytes: Option<&'static [u8]>,
    icon_after: bool,
) -> Element<'a, Message> {
    let (bg, fg) = match variant {
        Variant::Primary => (ui.primary(), ui.tokens.on_primary()),
        Variant::Secondary => (CARD_HIGH, TEXT),
        Variant::Ghost => (Color::TRANSPARENT, MUTED),
    };
    let (size, pad) = if large { (20.0, (16.0, 28.0)) } else { (16.0, (10.0, 18.0)) };
    let icon_size = if large { 20.0 } else { 18.0 };
    let text_el = label(ui, text_content, size, 600, fg);
    let mut content: Row<'a, Message> = Row::new().spacing(ui.f(10.0)).align_y(Alignment::Center);
    if let Some(bytes) = icon_bytes {
        if !icon_after {
            content = content.push(icon(bytes, ui.f(icon_size), move |_t| fg));
        }
    }
    content = content.push(text_el);
    if let Some(bytes) = icon_bytes {
        if icon_after {
            content = content.push(icon(bytes, ui.f(icon_size), move |_t| fg));
        }
    }
    let body = container(content)
        .padding(ui.pad(pad.0, pad.1, pad.0, pad.1))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: ui.f(999.0).into(), ..Border::default() },
            ..container::Style::default()
        });
    let clickable = mouse_area(focus_wrap(ui, focused, 4.0, 999.0, body)).on_press(Message::Press(row_index, col));
    clickable.into()
}

pub fn pill<'a>(
    ui: Ui,
    text_content: &'a str,
    active: bool,
    focused: bool,
    row_index: usize,
    col: usize,
) -> Element<'a, Message> {
    let (bg, fg, w) = if active {
        (ui.tokens.secondary_container(), ui.tokens.on_secondary_container(), 600)
    } else {
        (CARD_HIGH, MUTED, 500)
    };
    let body = container(label(ui, text_content, 18.0, w, fg))
        .padding(ui.pad(9.0, 22.0, 9.0, 22.0))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: ui.f(999.0).into(), ..Border::default() },
            ..container::Style::default()
        });
    mouse_area(focus_wrap(ui, focused, 3.0, 999.0, body)).on_press(Message::Press(row_index, col)).into()
}

pub enum RightHint {

    Exit,

    Back,
    Tag(&'static str),
}

fn hint<'a>(ui: Ui, key: &'static str, action: &'a str) -> Element<'a, Message> {
    let cap: Element<'a, Message> = if key.len() == 1 && key != "A" {
        container(label(ui, key, 18.0, 700, ui.tokens.on_secondary_container()))
            .width(ui.fixed(40.0))
            .height(ui.fixed(40.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(CARD_HIGH)),
                border: Border { radius: ui.f(999.0).into(), ..Border::default() },
                ..container::Style::default()
            })
            .into()
    } else if key == "A" {
        container(label(ui, key, 18.0, 700, ui.tokens.on_primary()))
            .width(ui.fixed(40.0))
            .height(ui.fixed(40.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(ui.primary())),
                border: Border { radius: ui.f(999.0).into(), ..Border::default() },
                ..container::Style::default()
            })
            .into()
    } else {
        container(label(ui, key, 12.0, 600, ui.tokens.on_secondary_container()))
            .padding(ui.pad(8.0, 14.0, 8.0, 14.0))
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(CARD_HIGH)),
                border: Border { radius: ui.f(999.0).into(), ..Border::default() },
                ..container::Style::default()
            })
            .into()
    };
    row![cap, label(ui, action, 18.0, 500, MUTED)].spacing(ui.f(10.0)).align_y(Alignment::Center).into()
}

pub fn hints<'a>(
    ui: Ui,
    items: &[(&'static str, &'a str)],
    right: RightHint,
) -> Element<'a, Message> {
    let mut left: Row<'a, Message> = Row::new().spacing(ui.f(32.0)).align_y(Alignment::Center);
    for (key, action) in items {
        left = left.push(hint(ui, key, action));
    }
    let right_el: Element<'a, Message> = match right {
        RightHint::Exit | RightHint::Back => {
            let action = match right {
                RightHint::Exit => "Exit Big Picture",
                _ => "Back",
            };
            row![
                container(label(ui, "ESC", 12.0, 600, ui.tokens.on_secondary_container()))
                    .padding(ui.pad(8.0, 14.0, 8.0, 14.0))
                    .style(move |_t: &Theme| container::Style {
                        background: Some(Background::Color(CARD_HIGH)),
                        border: Border { radius: ui.f(999.0).into(), ..Border::default() },
                        ..container::Style::default()
                    }),
                label(ui, action, 16.0, 400, MUTED),
            ]
            .spacing(ui.f(10.0))
            .align_y(Alignment::Center)
            .into()
        }
        RightHint::Tag(tag) => label(ui, tag, 12.0, 600, MUTED).into(),
    };
    container(row![left, theme::space(Length::Fill, Length::Shrink), right_el].align_y(Alignment::Center).width(Length::Fill))
        .padding(ui.pad(16.0, SIDE, 28.0, SIDE))
        .width(Length::Fill)
        .into()
}

pub fn clock_text() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}", steam_backend::current_local_hour() % 24, (secs / 60) % 60)
}

pub fn status_cluster<'a>(ui: Ui, account: Option<&'a Account>) -> Element<'a, Message> {
    let initial = account.map(|a| a.initial()).unwrap_or_else(|| "?".to_string());
    row![
        icon(icons::CLOCK, ui.f(22.0), move |_t| MUTED),
        label(ui, clock_text(), 18.0, 500, TEXT),
        container(label(ui, initial, 18.0, 700, ui.tokens.on_primary_container()))
            .width(ui.fixed(44.0))
            .height(ui.fixed(44.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(ui.tokens.primary_container())),
                border: Border { radius: ui.f(999.0).into(), ..Border::default() },
                ..container::Style::default()
            }),
    ]
    .spacing(ui.f(20.0))
    .align_y(Alignment::Center)
    .into()
}

pub fn top_bar<'a>(
    ui: Ui,
    active: Tab,
    tab_focus: Option<usize>,
    account: Option<&'a Account>,
) -> Element<'a, Message> {
    use iced::gradient::Linear;
    use iced::Radians;
    let grad = Linear::new(Radians(std::f32::consts::PI * 0.75))
        .add_stop(0.0, ui.primary())
        .add_stop(1.0, LOGO_END);
    let logo = container(label(ui, "R", 24.0, 800, WHITE))
        .width(ui.fixed(44.0))
        .height(ui.fixed(44.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Gradient(iced::Gradient::Linear(grad))),
            border: Border { radius: ui.f(12.0).into(), ..Border::default() },
            ..container::Style::default()
        });
    let mut tabs: Row<'a, Message> = Row::new().spacing(ui.f(8.0)).align_y(Alignment::Center);
    for (index, tab) in Tab::ALL.iter().enumerate() {
        let is_active = *tab == active;
        let (bg, fg, w) = if is_active {
            (ui.tokens.primary_container(), ui.tokens.on_primary_container(), 600)
        } else {
            (Color::TRANSPARENT, MUTED, 500)
        };
        let pill = container(label(ui, tab.label(), 18.0, w, fg))
            .padding(ui.pad(10.0, 24.0, 10.0, 24.0))
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(bg)),
                border: Border { radius: ui.f(999.0).into(), ..Border::default() },
                ..container::Style::default()
            });
        let wrapped = focus_wrap(ui, tab_focus == Some(index), 2.0, 999.0, pill);
        tabs = tabs.push(mouse_area(wrapped).on_press(Message::Press(0, index)));
    }
    let left = row![logo, label(ui, "RustySteam", 26.0, 800, TEXT), container(tabs).padding(ui.pad(0.0, 0.0, 0.0, 12.0))]
        .spacing(ui.f(16.0))
        .align_y(Alignment::Center);
    container(
        row![left, theme::space(Length::Fill, Length::Shrink), status_cluster(ui, account)]
            .spacing(ui.f(24.0))
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .padding(ui.pad(28.0, SIDE, 16.0, SIDE))
    .width(Length::Fill)
    .into()
}

pub fn art<'a>(
    ui: Ui,
    library: &'a library::State,
    game: &'a Game,
    width: f32,
    height: f32,
    radius_top: f32,
    radius_bottom: f32,
    hero: bool,
) -> Element<'a, Message> {
    let cache = library.art();
    let handle = if hero {
        cache.hero(game).or_else(|| cache.cover(game))
    } else {
        cache.cover(game).or_else(|| cache.hero(game))
    };
    let radius = iced::border::Radius {
        top_left: ui.f(radius_top),
        top_right: ui.f(radius_top),
        bottom_right: ui.f(radius_bottom),
        bottom_left: ui.f(radius_bottom),
    };
    match handle {
        Some(handle) => image(handle)
            .width(ui.fixed(width))
            .height(ui.fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .into(),
        None => {
            let letter = game
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
            container(label(ui, letter, 44.0, 800, MUTED))
                .width(ui.fixed(width))
                .height(ui.fixed(height))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_t: &Theme| container::Style {
                    background: Some(Background::Color(CARD_HIGH)),
                    border: Border { radius, ..Border::default() },
                    ..container::Style::default()
                })
                .into()
        }
    }
}

pub fn tile<'a>(
    ui: Ui,
    width: f32,
    focused: bool,
    art: Element<'a, Message>,
    badge_kind: Option<Badge>,
    name: &'a str,
    meta: String,
    row_index: usize,
    col: usize,
) -> Element<'a, Message> {
    let inner = width - 6.0;
    let art_h = inner / 1.7778;
    let art_box: Element<'a, Message> = match badge_kind {
        Some(kind) => stack![
            container(art).width(ui.fixed(inner)).height(ui.fixed(art_h)),
            container(badge(ui, kind))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Start)
                .align_y(Alignment::Start)
                .padding(ui.pad_all(12.0)),
        ]
        .width(ui.fixed(inner))
        .height(ui.fixed(art_h))
        .into(),
        None => container(art).width(ui.fixed(inner)).height(ui.fixed(art_h)).into(),
    };
    let text_col = column![label(ui, name, 18.0, 600, TEXT), label(ui, meta, 15.0, 400, MUTED)]
        .spacing(ui.f(4.0))
        .width(Length::Fill);
    let body = column![
        art_box,
        container(text_col).padding(ui.pad(14.0, 16.0, 16.0, 16.0)).width(Length::Fill)
    ]
    .width(ui.fixed(inner));
    let bg_card = container(body)
        .width(ui.fixed(inner))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(CARD)),
            border: Border { radius: ui.f(21.0).into(), ..Border::default() },
            ..container::Style::default()
        });
    let primary = ui.primary();
    let outer = container(bg_card).width(ui.fixed(width)).padding(ui.pad_all(3.0)).style(move |_t: &Theme| container::Style {
        border: Border {
            color: if focused { primary } else { Color::TRANSPARENT },
            width: ui.f(3.0),
            radius: ui.f(24.0).into(),
        },
        shadow: if focused { glow(ui) } else { Shadow::default() },
        ..container::Style::default()
    });
    mouse_area(outer).on_press(Message::Press(row_index, col)).into()
}

pub fn info_card<'a>(
    ui: Ui,
    width: f32,
    caption: &'a str,
    value: String,
    sub: String,
    focused: bool,
    action: Option<(usize, usize)>,
) -> Element<'a, Message> {
    let content = column![
        label(ui, caption, 12.0, 600, MUTED),
        label(ui, value, 26.0, 700, TEXT),
        label(ui, sub, 16.0, 400, MUTED),
    ]
    .spacing(ui.f(8.0))
    .width(Length::Fill);
    let body = container(content)
        .padding(ui.pad_all(28.0))
        .width(ui.fixed(width))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(CARD)),
            border: Border { radius: ui.f(24.0).into(), ..Border::default() },
            ..container::Style::default()
        });
    let card = focus_wrap(ui, focused, 3.0, 27.0, body);
    match action {
        Some((row_index, col)) => mouse_area(card).on_press(Message::Press(row_index, col)).into(),
        None => card.into(),
    }
}

pub fn progress<'a>(ui: Ui, fraction: f32, width: f32, height: f32, fg: Color) -> Element<'a, Message> {
    let done = (fraction.clamp(0.0, 1.0) * width).max(0.0);
    let fill: Element<'a, Message> = container(theme::space(Length::Fixed(ui.f(done)), Length::Fixed(ui.f(height))))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(fg)),
            border: Border { radius: ui.f(999.0).into(), ..Border::default() },
            ..container::Style::default()
        })
        .into();
    container(row![fill].align_y(Alignment::Start))
        .width(ui.fixed(width))
        .height(ui.fixed(height))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(CARD_HIGH)),
            border: Border { radius: ui.f(999.0).into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

pub fn empty<'a>(ui: Ui, message: &'a str) -> Element<'a, Message> {
    container(label(ui, message, 20.0, 500, MUTED))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into()
}

pub fn key_pill<'a>(ui: Ui, text_content: &'a str) -> Element<'a, Message> {
    container(label(ui, text_content, 12.0, 600, MUTED))
        .padding(ui.pad(4.0, 12.0, 4.0, 12.0))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(CARD_HIGH)),
            border: Border { radius: ui.f(8.0).into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

pub fn section_head<'a>(ui: Ui, title: &'a str, sub: String, right: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let left = row![label(ui, title, 28.0, 700, TEXT), label(ui, sub, 16.0, 400, MUTED)]
        .spacing(ui.f(16.0))
        .align_y(Alignment::Center);
    let right_row: Row<'a, Message> = Row::with_children(right).spacing(ui.f(10.0)).align_y(Alignment::Center);
    container(row![left, theme::space(Length::Fill, Length::Shrink), right_row].align_y(Alignment::Center).width(Length::Fill))
        .padding(ui.pad(28.0, SIDE, 12.0, SIDE))
        .width(Length::Fill)
        .into()
}

pub fn page<'a>(children: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    Column::with_children(children).spacing(0).width(Length::Fill).height(Length::Fill).into()
}

#[cfg(test)]
mod tests {
    use super::scale;
    use iced::Size;

    #[test]
    fn the_scale_factor_fits_the_canvas_in_any_window() {
        assert!((scale(Size::new(1920.0, 1080.0)) - 1.0).abs() < 1e-6);
        assert!((scale(Size::new(3840.0, 2160.0)) - 2.0).abs() < 1e-6);

        assert!((scale(Size::new(1280.0, 800.0)) - 1280.0 / 1920.0).abs() < 1e-6);
        assert!((scale(Size::new(1280.0, 720.0)) - 1280.0 / 1920.0).abs() < 1e-6);

        assert!((scale(Size::new(1000.0, 2000.0)) - 1000.0 / 1920.0).abs() < 1e-6);

        assert!((scale(Size::new(0.0, 0.0)) - 1.0).abs() < 1e-6);
    }
}
