//! Downloads screen: the active download card with its live wavy progress
//! bar, the queue list (removable without a dialog), the "Voltooid" list of
//! this session, and the plain disk-space meter.

use iced::widget::{column, container, progress_bar, row, scrollable, text};
use iced::{Alignment, Element, Length, Theme};

use crate::data::model::{AppId, InstallStatus};
use crate::icons::{self, icon};
use crate::screens::library;
use crate::theme::{self, Tokens};
use crate::widgets::game_tile::{cover, install_progress, status_chip};
use crate::widgets::m3button::AnimatedButton;

#[derive(Debug, Clone)]
pub enum Message {
    PauseAllToggled,
    PauseToggled(AppId),
    CancelRequested(AppId),
    QueueRemove(AppId),
    QueueMoveUp(AppId),
    QueueMoveDown(AppId),
    GoLibrary,
}

pub fn view(state: &library::State, tokens: Tokens) -> Element<'_, Message> {
    let active = state.active_download();
    let paused = active.map(|g| matches!(g.status, InstallStatus::Paused { .. })).unwrap_or(false);
    let updating = active.map(|g| matches!(g.status, InstallStatus::Updating { .. })).unwrap_or(false);
    let queued = state.queued();
    let completed = state.completed();

    let sub = if active.is_some() {
        if updating {
            "Updating"
        } else if paused {
            "Paused"
        } else {
            "Downloading"
        }
    } else if !queued.is_empty() {
        "In the queue"
    } else {
        "No active downloads"
    };

    let mut head_children: Vec<Element<'_, Message>> = vec![
        column![
            text("Downloads")
                .size(24)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            text(sub).size(13).style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(3)
        .into(),
    ];
    if active.is_some() && !updating {
        let (label, icon_bytes, fg) = if paused {
            ("Resume all", icons::PLAY, tokens.on_secondary_container())
        } else {
            ("Pause all", icons::PAUSE, tokens.on_secondary_container())
        };
        let button = AnimatedButton::new(
            row![icon(icon_bytes, 18.0, move |_t| fg), text(label).size(14)].spacing(8).align_y(Alignment::Center),
        )
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::PauseAllToggled)
        .style(theme::button_style::tonal(tokens));
        head_children.push(container(button).width(Length::Fill).align_x(Alignment::End).into());
    }
    let head = row(head_children).align_y(Alignment::End).width(Length::Fill);

    let mut body: Vec<Element<'_, Message>> = Vec::new();

    // -- active download card -------------------------------------------
    if let Some(game) = active {
        let (progress, paused, updating) = match &game.status {
            InstallStatus::Installing { progress } => (progress, false, false),
            InstallStatus::Paused { progress } => (progress, true, false),
            InstallStatus::Updating { progress } => (progress, false, true),
            _ => unreachable!(),
        };
        let pct_color = if paused { theme::WARNING } else { tokens.primary() };
        let top = row![
            status_chip::<Message>(&game.status, tokens),
            theme::space(Length::Fill, Length::Shrink),
            text(format!("{}%", progress.percent_floor()))
                .size(22)
                .font(iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT })
                .style(move |_t: &Theme| iced::widget::text::Style { color: Some(pct_color) }),
        ]
        .align_y(Alignment::Center)
        .spacing(12);

        let (pause_label, pause_icon, fg) = if paused {
            ("Resume", icons::PLAY, tokens.on_secondary_container())
        } else {
            ("Pause", icons::PAUSE, tokens.on_secondary_container())
        };
        let pause_btn = AnimatedButton::new(
            row![icon(pause_icon, 18.0, move |_t| fg), text(pause_label).size(14)].spacing(8).align_y(Alignment::Center),
        )
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::PauseToggled(game.app_id))
        .style(theme::button_style::tonal(tokens));
        let cancel_btn = AnimatedButton::new(
            row![icon(icons::CLOSE, 18.0, |_t| theme::ERROR), text("Cancel").size(14)].spacing(8).align_y(Alignment::Center),
        )
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::CancelRequested(game.app_id))
        .style(theme::button_style::outlined_danger);

        let wave_time = if paused { state.frozen_time() } else { theme::now_secs() };
        // An update cannot be paused: it only gets a button to stop it.
        let buttons: Element<'_, Message> = if updating {
            row![cancel_btn].spacing(8).into()
        } else {
            row![pause_btn, cancel_btn].spacing(8).into()
        };
        let info = column![
            top,
            text(game.name.clone())
                .size(20)
                .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
            container(install_progress(progress, &game.size_label, paused, wave_time, tokens))
                .padding(theme::padding4(14.0, 0.0, 0.0, 0.0)),
            container(buttons).padding(theme::padding4(14.0, 0.0, 0.0, 0.0)),
        ]
        .spacing(0)
        .width(Length::Fill);

        body.push(
            container(row![cover(state.art(), game, 100.0, 150.0), info].spacing(18).align_y(Alignment::Start))
                .width(Length::Fill)
                .padding(18)
                .style(theme::surface::card)
                .into(),
        );
    } else if queued.is_empty() && completed.is_empty() {
        // -- empty state --------------------------------------------------
        let icon_circle = container(icon(icons::DOWNLOADS, 28.0, move |_t| tokens.on_secondary_container()))
            .width(Length::Fixed(64.0))
            .height(Length::Fixed(64.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t: &Theme| container::Style {
                background: Some(iced::Background::Color(tokens.secondary_container())),
                border: iced::Border { radius: 32.0.into(), ..iced::Border::default() },
                ..container::Style::default()
            });
        let go = AnimatedButton::new(text("Go to library").size(14))
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::GoLibrary)
            .style(theme::button_style::tonal(tokens));
        let empty = container(
            column![
                icon_circle,
                text("No active downloads")
                    .size(18)
                    .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                text("Games that you install show up here with their progress.")
                    .size(13)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) })
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
                go,
            ]
            .spacing(8)
            .align_x(Alignment::Center)
            .max_width(320.0),
        )
        .width(Length::Fill)
        .padding(theme::padding4(52.0, 24.0, 52.0, 24.0))
        .align_x(Alignment::Center)
        .style(theme::surface::card);
        body.push(empty.into());
    }

    // -- queue -------------------------------------------------------------
    if !queued.is_empty() {
        body.push(section_title(format!("In the queue ({})", queued.len())));
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        let queue_len = queued.len();
        for (index, game) in queued.iter().enumerate() {
            let up = queue_move_button(icons::ARROW_UP, index > 0, Message::QueueMoveUp(game.app_id));
            let down = queue_move_button(icons::ARROW_DOWN, index + 1 < queue_len, Message::QueueMoveDown(game.app_id));
            let remove = AnimatedButton::new(icon(icons::TRASH, 19.0, theme::color::muted))
                .width(Length::Fixed(40.0))
                .height(Length::Fixed(40.0))
                .padding(0)
                .clip_radius(theme::PILL)
                .on_press(Message::QueueRemove(game.app_id))
                .style(theme::button_style::icon);
            let row_el = row![
                cover(state.art(), game, 36.0, 54.0),
                column![
                    text(game.name.clone())
                        .size(14)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                    text(format!("{} · waiting for a free spot", game.size_label))
                        .size(12)
                        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                ]
                .spacing(1)
                .width(Length::Fill),
                up,
                down,
                remove,
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            rows.push(container(row_el).width(Length::Fill).padding(theme::padding4(10.0, 12.0, 10.0, 14.0)).into());
        }
        body.push(
            container(column(rows).width(Length::Fill))
                .width(Length::Fill)
                .clip(true)
                .style(theme::surface::card)
                .into(),
        );
    }

    // -- completed -----------------------------------------------------------
    if !completed.is_empty() {
        body.push(section_title("Completed".to_string()));
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        for item in completed {
            let done_icon = container(icon(icons::CHECK, 16.0, |_t| theme::SUCCESS))
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(28.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(|_t: &Theme| container::Style {
                    background: Some(iced::Background::Color(theme::with_alpha(theme::SUCCESS, 0.14))),
                    border: iced::Border { radius: 14.0.into(), ..iced::Border::default() },
                    ..container::Style::default()
                });
            let row_el = row![
                done_icon,
                column![
                    text(item.title.clone())
                        .size(14)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                    text("Installed in this session")
                        .size(12)
                        .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
                ]
                .spacing(1)
                .width(Length::Fill),
                text(item.size_label.clone())
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .spacing(12)
            .align_y(Alignment::Center);
            rows.push(container(row_el).width(Length::Fill).padding(theme::padding4(10.0, 14.0, 10.0, 14.0)).into());
        }
        body.push(
            container(column(rows).width(Length::Fill))
                .width(Length::Fill)
                .clip(true)
                .style(theme::surface::card)
                .into(),
        );
    }

    // -- disk-space meter (plain bar, no wave) -----------------------------
    let total = state.disk_total_bytes();
    let used = if total > 0 {
        (state.disk_used_bytes() as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let free_text = if total > 0 {
        format!(
            "{} free of {}",
            crate::data::model::fmt_disk_bytes(state.disk_free_bytes()),
            crate::data::model::fmt_disk_bytes(total)
        )
    } else {
        "—".to_string()
    };
    let used_text = if total > 0 {
        format!(
            "{} · {} used",
            state.disk_label(),
            crate::data::model::fmt_disk_bytes(state.disk_used_bytes())
        )
    } else {
        "Disk space is not available.".to_string()
    };
    let meter = progress_bar(0.0..=1.0, used)
        .girth(Length::Fixed(6.0))
        .length(Length::Fill)
        .style(theme::progress_style(tokens));
    let storage = container(
        column![
            row![
                row![icon(icons::DISK, 18.0, move |_t| tokens.primary()), text("Disk space").size(14).font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })]
                    .spacing(9)
                    .align_y(Alignment::Center),
                theme::space(Length::Fill, Length::Shrink),
                text(free_text)
                    .size(12)
                    .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
            ]
            .align_y(Alignment::Center),
            meter,
            text(used_text)
                .size(12)
                .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
        ]
        .spacing(10),
    )
    .width(Length::Fill)
    .padding(theme::padding4(16.0, 18.0, 18.0, 18.0))
    .style(theme::surface::card);
    body.push(container(storage).padding(theme::padding4(8.0, 0.0, 0.0, 0.0)).into());

    let content = container(column(body).spacing(0).width(Length::Fill))
        .width(Length::Fill)
        .max_width(1400.0);

    let scroll = scrollable(
        container(content)
            .width(Length::Fill)
            .padding(theme::padding4(8.0, 38.0, 32.0, 28.0))
            .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style);

    column![container(head).width(Length::Fill).padding(theme::padding4(24.0, 28.0, 12.0, 28.0)), scroll]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Small arrow button to move a queued game up or down in the queue.
fn queue_move_button<'a>(icon_bytes: &'static [u8], enabled: bool, message: Message) -> Element<'a, Message> {
    let ink = if enabled { theme::ON_SURFACE_VARIANT } else { theme::OUTLINE };
    AnimatedButton::new(icon(icon_bytes, 18.0, move |_| ink))
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(36.0))
        .padding(0)
        .clip_radius(theme::PILL)
        .on_press_maybe(enabled.then_some(message))
        .disabled(!enabled)
        .style(theme::button_style::icon)
        .into()
}

fn section_title<'a>(label: String) -> Element<'a, Message> {
    container(
        text(label)
            .size(14)
            .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT })
            .style(|t: &Theme| iced::widget::text::Style { color: Some(theme::color::muted(t)) }),
    )
    .padding(theme::padding4(22.0, 4.0, 8.0, 4.0))
    .into()
}
