use iced::border::Radius;
use iced::widget::{button, column, container, image, progress_bar, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Theme};

use crate::data::model::{fmt_disk_bytes, AppId, InstallStatus, WorkshopItem};
use crate::icons::{self, icon};
use crate::screens::library::State as LibraryState;
use crate::screens::workshop::{Message, State};
use crate::theme::{self, hex, Tokens};
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::spinner::Spinner;

pub const MAX_WIDTH: f32 = 1400.0;

pub const PAD_X: f32 = 36.0;

pub const CARD: Color = hex(0x1C1B1F);

pub const CARD_HIGH: Color = hex(0x2B2930);

pub const TEXT: Color = hex(0xE6E1E5);

pub const MUTED: Color = hex(0xCAC4D0);

pub const OUTLINE: Color = hex(0x49454F);
pub const SUCCESS_BG: Color = hex(0x0F3D26);
pub const SUCCESS_FG: Color = hex(0x9CF2B8);
pub const WARNING_BG: Color = hex(0x4A3210);
pub const WARNING_FG: Color = hex(0xFFD98A);
pub const ERROR: Color = theme::ERROR;

pub fn medium() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Medium,
        ..iced::Font::DEFAULT
    }
}

pub fn semibold() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Semibold,
        ..iced::Font::DEFAULT
    }
}

pub fn bold() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Bold,
        ..iced::Font::DEFAULT
    }
}

pub fn fg(color: Color) -> impl Fn(&Theme) -> text::Style {
    move |_t: &Theme| text::Style { color: Some(color) }
}

pub fn panel(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_t: &Theme| container::Style {
        background: Some(Background::Color(CARD)),
        text_color: Some(TEXT),
        border: Border {
            radius: Radius::from(radius),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

pub fn divider<'a>() -> Element<'a, Message> {
    container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(OUTLINE)),
            ..container::Style::default()
        })
        .into()
}

pub fn scroll<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    scrollable(
        container(container(content).width(Length::Fill).max_width(MAX_WIDTH))
            .width(Length::Fill)
            .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style)
    .into()
}

pub fn section<'a>(content: Element<'a, Message>, padding: iced::Padding) -> Element<'a, Message> {
    container(content).width(Length::Fill).padding(padding).into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Tonal,
    Ghost,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Sm,
    Md,
    Lg,
}

fn label_color(kind: Kind, tokens: Tokens) -> Color {
    match kind {
        Kind::Primary => tokens.on_primary(),
        Kind::Secondary | Kind::Ghost => TEXT,
        Kind::Tonal => tokens.on_secondary_container(),
        Kind::Danger => ERROR,
    }
}

pub fn button_style(kind: Kind, tokens: Tokens) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_t: &Theme, status: button::Status| {
        let disabled = matches!(status, button::Status::Disabled);
        let (background, text_color, border) = match kind {
            Kind::Primary => (
                Some(Background::Color(if disabled {
                    theme::mix(tokens.primary(), CARD, 0.4)
                } else {
                    tokens.primary()
                })),
                if disabled {
                    theme::mix(tokens.on_primary(), CARD, 0.4)
                } else {
                    tokens.on_primary()
                },
                Border {
                    radius: Radius::from(theme::PILL),
                    ..Border::default()
                },
            ),
            Kind::Secondary => (
                None,
                if disabled { theme::mix(TEXT, CARD, 0.45) } else { TEXT },
                Border {
                    color: if disabled {
                        theme::mix(OUTLINE, CARD, 0.5)
                    } else {
                        OUTLINE
                    },
                    width: 1.0,
                    radius: Radius::from(theme::PILL),
                },
            ),
            Kind::Tonal => (
                Some(Background::Color(if disabled {
                    theme::mix(tokens.secondary_container(), CARD, 0.4)
                } else {
                    tokens.secondary_container()
                })),
                if disabled {
                    theme::mix(tokens.on_secondary_container(), CARD, 0.4)
                } else {
                    tokens.on_secondary_container()
                },
                Border {
                    radius: Radius::from(theme::PILL),
                    ..Border::default()
                },
            ),
            Kind::Ghost => (
                None,
                if disabled { theme::mix(TEXT, CARD, 0.45) } else { TEXT },
                Border {
                    radius: Radius::from(theme::PILL),
                    ..Border::default()
                },
            ),
            Kind::Danger => (
                None,
                if disabled { theme::mix(ERROR, CARD, 0.45) } else { ERROR },
                Border {
                    color: OUTLINE,
                    width: 1.0,
                    radius: Radius::from(theme::PILL),
                },
            ),
        };
        button::Style {
            background,
            text_color,
            border,
            ..button::Style::default()
        }
    }
}

pub fn pill<'a>(
    label: impl Into<String>,
    icon_bytes: Option<&'static [u8]>,
    icon_after: bool,
    kind: Kind,
    size: Size,
    tokens: Tokens,
    on_press: Option<Message>,
) -> AnimatedButton<'a, Message> {
    let color = label_color(kind, tokens);
    let (text_size, icon_size, padding, gap) = match size {
        Size::Sm => (13.0, 15.0, theme::padding4(7.0, 14.0, 7.0, 14.0), 6.0),
        Size::Md => (14.0, 16.0, theme::padding4(10.0, 20.0, 10.0, 20.0), 7.0),
        Size::Lg => (14.0, 16.0, theme::padding4(12.0, 16.0, 12.0, 16.0), 8.0),
    };
    let label: Element<'a, Message> = text(label.into()).size(text_size).font(semibold()).style(fg(color)).into();
    let content: Element<'a, Message> = match icon_bytes {
        Some(bytes) if icon_after => row![label, icon(bytes, icon_size, move |_t| color)]
            .spacing(gap)
            .align_y(Alignment::Center)
            .into(),
        Some(bytes) => row![icon(bytes, icon_size, move |_t| color), label]
            .spacing(gap)
            .align_y(Alignment::Center)
            .into(),
        None => label,
    };
    AnimatedButton::new(content)
        .padding(padding)
        .clip_radius(theme::PILL)
        .on_press_maybe(on_press)
        .style(button_style(kind, tokens))
}

pub fn tab<'a>(label: String, active: bool, message: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(text(label).size(13).font(if active { semibold() } else { medium() }))
        .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
        .clip_radius(theme::PILL)
        .on_press(message)
        .style(move |_t: &Theme, _s: button::Status| button::Style {
            background: Some(Background::Color(if active {
                tokens.primary_container()
            } else {
                CARD_HIGH
            })),
            text_color: if active {
                tokens.on_primary_container()
            } else {
                MUTED
            },
            border: Border {
                radius: Radius::from(theme::PILL),
                ..Border::default()
            },
            ..button::Style::default()
        })
        .into()
}

pub fn sort_chip<'a>(label: impl Into<String>, active: bool, message: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(text(label.into()).size(13).font(if active { semibold() } else { medium() }))
        .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
        .clip_radius(theme::PILL)
        .on_press(message)
        .style(move |_t: &Theme, _s: button::Status| button::Style {
            background: Some(Background::Color(if active {
                tokens.secondary_container()
            } else {
                CARD_HIGH
            })),
            text_color: if active {
                tokens.on_secondary_container()
            } else {
                MUTED
            },
            border: Border {
                radius: Radius::from(theme::PILL),
                ..Border::default()
            },
            ..button::Style::default()
        })
        .into()
}

pub fn count_chip<'a>(label: String) -> Element<'a, Message> {
    container(text(label).size(12).font(semibold()).style(fg(MUTED)))
        .padding(theme::padding4(4.0, 10.0, 4.0, 10.0))
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(CARD_HIGH)),
            border: Border {
                radius: Radius::from(8.0),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

pub fn input_style(tokens: Tokens, radius: f32) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_t: &Theme, status: text_input::Status| {
        let focused = matches!(status, text_input::Status::Focused { .. });
        text_input::Style {
            background: Background::Color(CARD),
            border: Border {
                color: if focused { tokens.primary() } else { OUTLINE },
                width: if focused { 1.5 } else { 1.0 },
                radius: Radius::from(radius),
            },
            icon: MUTED,
            placeholder: theme::with_alpha(MUTED, 0.8),
            value: TEXT,
            selection: theme::with_alpha(tokens.primary(), 0.35),
        }
    }
}

pub fn progress_style(tokens: Tokens) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_t: &Theme| progress_bar::Style {
        background: Background::Color(CARD_HIGH),
        bar: Background::Color(tokens.primary()),
        border: Border {
            radius: Radius::from(theme::PILL),
            ..Border::default()
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Warning,
    Accent,
    Neutral,
}

pub fn badge<'a>(
    label: impl Into<String>,
    tone: Tone,
    icon_bytes: Option<&'static [u8]>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let (bg, color) = match tone {
        Tone::Success => (SUCCESS_BG, SUCCESS_FG),
        Tone::Warning => (WARNING_BG, WARNING_FG),
        Tone::Accent => (tokens.primary_container(), tokens.on_primary_container()),
        Tone::Neutral => (CARD_HIGH, MUTED),
    };
    let label = text(label.into()).size(12).font(semibold()).style(fg(color));
    let content: Element<'a, Message> = match icon_bytes {
        Some(bytes) => row![icon(bytes, 12.0, move |_t| color), label]
            .spacing(5)
            .align_y(Alignment::Center)
            .into(),
        None => label.into(),
    };
    container(content)
        .padding(theme::padding4(5.0, 10.0, 5.0, 10.0))
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            text_color: Some(color),
            border: Border {
                radius: Radius::from(theme::PILL),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

pub fn tag<'a>(label: impl Into<String>, radius: f32, pad_v: f32, pad_h: f32) -> Element<'a, Message> {
    container(text(label.into()).size(12).style(fg(MUTED)))
        .padding(theme::padding4(pad_v, pad_h, pad_v, pad_h))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(CARD_HIGH)),
            border: Border {
                radius: Radius::from(radius),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

pub fn preview_slot<'a>(
    state: &'a State,
    url: &str,
    width: Length,
    height: f32,
    radius: impl Into<Radius>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let radius: Radius = radius.into();
    if let Some(handle) = state.images.get(url).map(|path| state.art.file(path)) {
        return image(handle)
            .width(width)
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .into();
    }
    let failed = url.trim().is_empty() || state.images_failed.contains(url);
    let body: Element<'a, Message> = if failed {
        column![
            icon(icons::SCREENSHOT, 22.0, move |_t| MUTED),
            text("No preview").size(12).style(fg(MUTED)),
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .into()
    } else {
        column![
            Spinner::new(18.0, tokens.primary()).track_visible(false).thickness(2.0).view(),
            text("Loading preview…").size(12).style(fg(MUTED)),
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .into()
    };
    container(body)
        .width(width)
        .height(Length::Fixed(height))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(CARD_HIGH)),
            border: Border {
                radius,
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

pub fn mini_card<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let mut meta: Vec<String> = vec![format!("{} subscribers", fmt_short(item.subscriptions))];
    if item.file_size > 0 {
        meta.push(fmt_disk_bytes(item.file_size));
    }
    let url = item.preview_url.clone();
    let picture = iced::widget::responsive(move |size| {
        let height = (size.width / 1.7778).max(80.0);
        preview_slot(state, &url, Length::Fill, height, 16.0, tokens)
    })
    .width(Length::Fill);
    let body = column![
        picture,
        text(shorten(&item.title, 40))
            .size(15)
            .font(semibold())
            .style(fg(TEXT))
            .width(Length::Fill)
            .wrapping(iced::widget::text::Wrapping::None),
        text(meta.join(" · "))
            .size(12)
            .style(fg(MUTED))
            .width(Length::Fill)
            .wrapping(iced::widget::text::Wrapping::None),
    ]
    .spacing(8)
    .width(Length::Fill);
    iced::widget::mouse_area(body)
        .on_press(Message::OpenItem(item.id))
        .into()
}

pub fn loading<'a>(label: &'static str, tokens: Tokens) -> Element<'a, Message> {
    container(
        row![
            Spinner::new(20.0, tokens.primary()).view(),
            text(label).size(14).style(fg(MUTED)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(36.0, 0.0, 36.0, 0.0))
    .align_x(Alignment::Center)
    .into()
}

pub fn empty_note<'a>(message: &str, tokens: Tokens) -> Element<'a, Message> {
    container(
        column![
            icon(icons::WORKSHOP, 30.0, move |_t| tokens.primary()),
            text(message.to_string())
                .size(14)
                .style(fg(MUTED))
                .width(Length::Fill)
                .align_x(Alignment::Center),
        ]
        .spacing(10)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(36.0, 24.0, 36.0, 24.0))
    .align_x(Alignment::Center)
    .style(panel(24.0))
    .into()
}

pub fn error_box<'a>(message: &str, action: &'static str, on_press: Message, tokens: Tokens) -> Element<'a, Message> {
    let retry = pill(action, None, false, Kind::Tonal, Size::Sm, tokens, Some(on_press));
    container(
        row![
            text(message.to_string()).size(14).style(fg(ERROR)).width(Length::Fill),
            retry,
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(16.0, 20.0, 16.0, 20.0))
    .style(panel(20.0))
    .into()
}

pub fn has_update(state: &State, item: &WorkshopItem) -> bool {
    item.manifest_id != 0
        && state
            .installed_entry(item.id)
            .map(|entry| entry.manifest_id != item.manifest_id)
            .unwrap_or(false)
}

pub fn game_installed(library: &LibraryState, app_id: AppId) -> bool {
    matches!(
        library.game(app_id).map(|game| &game.status),
        Some(InstallStatus::Installed { .. })
    )
}

pub fn fmt_count(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn fmt_short(value: u32) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 10_000 {
        format!("{:.0}k", value as f64 / 1_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

pub fn format_date(unix: u32) -> String {
    if unix == 0 {
        return String::new();
    }
    let unix = unix as u64;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    if now <= unix {
        return "Today".to_string();
    }
    let days = (now - unix) / 86_400;
    match days {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        days if days < 30 => format!("{days} days ago"),
        days if days < 365 => format!("{} months ago", days / 30),
        days => format!("{} years ago", days / 365),
    }
}

pub fn format_absolute_date(unix: u32) -> String {
    if unix == 0 {
        return String::new();
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

    let days = (unix as i64) / 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{day} {} {year}", MONTHS[(month - 1) as usize])
}

pub fn shorten(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max_chars).collect();
    if let Some(pos) = cut.rfind(' ') {
        if pos > max_chars / 2 {
            cut.truncate(pos);
        }
    }
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::{fmt_short, format_absolute_date, shorten};

    #[test]
    fn short_counts_follow_the_concept() {
        assert_eq!(fmt_short(0), "0");
        assert_eq!(fmt_short(999), "999");
        assert_eq!(fmt_short(8_400), "8.4k");
        assert_eq!(fmt_short(47_000), "47k");
        assert_eq!(fmt_short(128_412), "128k");
        assert_eq!(fmt_short(2_400_000), "2.4M");
    }

    #[test]
    fn absolute_date_is_day_month_year() {
        assert_eq!(format_absolute_date(0), "");
        assert_eq!(format_absolute_date(1_773_273_600), "12 Mar 2026");
        assert_eq!(format_absolute_date(1_767_225_600), "1 Jan 2026");
    }

    #[test]
    fn shorten_cuts_on_a_word_and_adds_an_ellipsis() {
        assert_eq!(shorten("Short title", 20), "Short title");
        assert_eq!(shorten("A very long Workshop title here", 12), "A very long…");
    }
}
