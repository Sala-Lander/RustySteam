use super::*;
use iced::widget::column;

pub(super) fn placeholder<'a>(width: Length, height: f32) -> Element<'a, Message> {
    container(theme::space(width, Length::Fixed(height)))
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 10.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

pub(super) fn section_card<'a>(title: impl Into<String>, body: Element<'a, Message>) -> Element<'a, Message> {
    container(
        column![
            text(title.into()).size(18).font(medium()),
            body,
        ]
        .spacing(12)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(20.0, 22.0, 22.0, 22.0))
    .style(surface_style(24.0))
    .into()
}

pub(super) fn divider<'a>() -> Element<'a, Message> {
    container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(theme::surface::divider)
        .into()
}

pub(super) fn playtime_text(minutes: u32) -> String {
    if minutes == 0 {
        "No playtime recorded".to_string()
    } else if minutes < 60 {
        format!("{minutes} min on record")
    } else {
        format!("{:.1} hrs on record", minutes as f32 / 60.0)
    }
}

pub(super) fn format_date(unix: u64) -> String {
    if unix == 0 {
        return String::new();
    }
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

pub(super) fn shorten(text: &str, max_chars: usize) -> String {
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

pub(super) fn detail_view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let back = AnimatedButton::new(icon(icons::BACK, 19.0, theme::color::muted))
        .width(Length::Fixed(38.0))
        .height(Length::Fixed(38.0))
        .padding(0)
        .clip_radius(theme::PILL)
        .on_press(Message::Back)
        .style(theme::button_style::icon);

    if state.detail.is_none() {
        let body: Element<'a, Message> = if state.detail_loading {
            loading("Loading the game page…", tokens)
        } else if let Some(error) = &state.detail_error {
            error_box(error, "Try again", Message::RetryDetail, tokens)
        } else {
            empty_note("Pick a game in the Store to see its page.", tokens)
        };
        return column![back, body].spacing(16).width(Length::Fill).into();
    }
    let Some(detail) = &state.detail else {
        return column![back].width(Length::Fill).into();
    };

    let owned = library.game(AppId(detail.app_id)).is_some();
    let breadcrumb = match detail.genres.first() {
        Some(genre) => format!("Store  /  {genre}  /  {}", detail.name),
        None => format!("Store  /  {}", detail.name),
    };
    let community = AnimatedButton::new(
        row![
            icon(icons::FRIENDS, 16.0, move |_t| tokens.on_secondary_container()),
            text("Community hub").size(13).font(medium()),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenUrl(format!("https://steamcommunity.com/app/{}/", detail.app_id)))
    .style(theme::button_style::tonal(tokens));
    let top_row = row![
        back,
        text(breadcrumb).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        community,
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let subtitle = if detail.genres.is_empty() {
        detail.developers.join(" · ")
    } else {
        detail.genres.join(" · ")
    };
    let mut title_parts: Vec<Element<'a, Message>> = vec![text(detail.name.clone()).size(34).font(medium()).into()];
    if !subtitle.is_empty() {
        title_parts.push(
            text(subtitle)
                .size(14)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }

    let movies: Vec<&StoreMovie> = detail.movies.iter().take(MAX_SCREENSHOTS).collect();
    let shots: Vec<&StoreScreenshot> = detail.screenshots.iter().take(MAX_SCREENSHOTS).collect();
    let total_media = movies.len() + shots.len();
    let media_index = state.media.min(total_media.saturating_sub(1));

    let mut left: Vec<Element<'a, Message>> = Vec::new();
    if total_media > 0 {

        left.push(
            responsive(move |size| {
                let height = (size.width * 9.0 / 16.0).clamp(280.0, 720.0);
                let mut parts: Vec<Element<'a, Message>> = Vec::new();
                if media_index < movies.len() {
                    parts.push(movie_viewer(state, movies[media_index], detail.app_id, tokens, height));
                } else {
                    parts.push(screenshot_viewer(state, shots[media_index - movies.len()], tokens, height));
                }
                let mut thumbs: Vec<Element<'a, Message>> = Vec::new();
                for (index, movie) in movies.iter().enumerate() {
                    thumbs.push(media_thumb(state, &movie.thumbnail, index, index == media_index, true, tokens));
                }
                for (offset, shot) in shots.iter().enumerate() {
                    let index = movies.len() + offset;
                    thumbs.push(media_thumb(state, &shot.thumbnail, index, index == media_index, false, tokens));
                }
                parts.push(FlowRow::new(thumbs, 10.0).line_spacing(10.0).width(Length::Fill).into());
                let caption = if media_index < movies.len() {
                    let name = movies[media_index].name.trim();
                    if name.is_empty() {
                        "Trailer · opens in your browser".to_string()
                    } else {
                        format!("Trailer · {name} · opens in your browser")
                    }
                } else {
                    format!("Screenshot {} of {}", media_index - movies.len() + 1, shots.len())
                };
                parts.push(text(caption).size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into());
                column(parts).spacing(14).width(Length::Fill).into()
            })
            .width(Length::Fill)
            .into(),
        );
    }
    if !detail.description.is_empty() {
        left.push(section_card("About this game", description_view(&detail.description)));
    }
    let left_col = column(left).spacing(14).width(Length::Fill);

    let info_card = buy_box(state, detail, owned, tokens);
    let mut children: Vec<Element<'a, Message>> = vec![
        top_row.into(),
        column(title_parts).spacing(4).width(Length::Fill).into(),
        row![left_col, info_card]
            .spacing(24)
            .align_y(Alignment::Start)
            .width(Length::Fill)
            .into(),
    ];

    if !detail.requirements_minimum.is_empty() || !detail.requirements_recommended.is_empty() {
        let mut req: Vec<Element<'a, Message>> = Vec::new();
        if !detail.requirements_minimum.is_empty() {
            req.push(text("Minimum").size(13).font(medium()).into());
            req.push(requirements_view(&detail.requirements_minimum));
        }
        if !detail.requirements_recommended.is_empty() {
            if !detail.requirements_minimum.is_empty() {
                req.push(divider());
            }
            req.push(text("Recommended").size(13).font(medium()).into());
            req.push(requirements_view(&detail.requirements_recommended));
        }
        children.push(section_card(
            "System requirements",
            column(req).spacing(8).width(Length::Fill).into(),
        ));
    }

    if !detail.dlc.is_empty() {
        let cards: Vec<Element<'a, Message>> = detail
            .dlc
            .iter()
            .map(|id| {
                let card = state.dlc_cards.get(id);
                let name = card
                    .map(|card| card.name.clone())
                    .unwrap_or_else(|| format!("DLC · App {id}"));
                let price = card
                    .and_then(|card| card.price.as_ref())
                    .map(|price| {
                        if price.is_free() {
                            "Free".to_string()
                        } else {
                            price.final_formatted.clone()
                        }
                    })
                    .unwrap_or_default();
                let content = column![
                    text(name).size(13).font(medium()).width(Length::Fixed(210.0)),
                    text(price).size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
                ]
                .spacing(2);
                AnimatedButton::new(content)
                    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
                    .clip_radius(20.0)
                    .on_press(Message::OpenGame(*id))
                    .style(theme::button_style::card)
                    .into()
            })
            .collect();
        children.push(section_card(
            format!("Downloadable Content ({})", detail.dlc.len()),
            FlowRow::new(cards, 10.0).line_spacing(10.0).width(Length::Fill).into(),
        ));
    }

    children.push(section_card("More like this", more_like_block(state, library, tokens)));

    children.push(section_card("Community guides", guides_block(state, tokens)));

    children.push(section_card("News & patch notes", news_block(state, tokens)));

    children.push(section_card("Reviews", reviews_block(state, tokens)));

    column(children).spacing(16).width(Length::Fill).into()
}

pub(super) fn buy_box<'a>(
    state: &'a State,
    detail: &'a StoreGameDetails,
    owned: bool,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut items: Vec<Element<'a, Message>> = Vec::new();
    items.push(capsule_img(state, &detail.header_image, tokens));

    let mut badges: Vec<Element<'a, Message>> = Vec::new();
    if owned {
        badges.push(chip("In Library", theme::Role::Success, tokens));
    }
    if detail.is_free_now() {
        badges.push(chip("Free", theme::Role::Accent, tokens));
    }
    if detail.coming_soon {
        badges.push(chip("Coming soon", theme::Role::Warning, tokens));
    }
    if !badges.is_empty() {
        items.push(FlowRow::new(badges, 6.0).line_spacing(6.0).width(Length::Fill).into());
    }

    match (&state.reviews, state.reviews_loading) {
        (Some(reviews), _) => {
            if let Some(summary) = &reviews.summary {
                items.push(fact_row(
                    "Recent reviews",
                    format!("{} ({})", summary.score_desc, summary.total_reviews),
                    true,
                    tokens,
                ));
                items.push(fact_row(
                    "Positive",
                    format!("{}% of {} reviews", summary.positive_percent(), summary.total_reviews),
                    false,
                    tokens,
                ));
            }
        }
        (None, true) => items.push(fact_row("Recent reviews", "Loading…".to_string(), false, tokens)),
        _ => {}
    }

    let mut facts: Vec<Element<'a, Message>> = Vec::new();
    if !detail.release_date.trim().is_empty() {
        facts.push(fact_row(
            "Release date",
            detail.release_date.trim().to_string(),
            false,
            tokens,
        ));
    }
    if !detail.developers.is_empty() {
        facts.push(fact_row("Developer", detail.developers.join(", "), true, tokens));
    }
    if !detail.publishers.is_empty() {
        facts.push(fact_row("Publisher", detail.publishers.join(", "), true, tokens));
    }
    if !facts.is_empty() {
        items.push(divider());
        items.push(column(facts).spacing(8).width(Length::Fill).into());
    }

    let mut tags: Vec<Element<'a, Message>> = Vec::new();
    for genre in &detail.genres {
        tags.push(tag_chip(genre.clone()));
    }
    if detail.platforms.windows {
        tags.push(tag_chip("Windows".to_string()));
    }
    if detail.platforms.mac {
        tags.push(tag_chip("macOS".to_string()));
    }
    if detail.platforms.linux {
        tags.push(tag_chip("Linux".to_string()));
    }
    if !tags.is_empty() {
        items.push(divider());
        items.push(
            column![
                text("POPULAR TAGS")
                    .size(11)
                    .font(medium())
                    .style(text_color(theme::ON_SURFACE_VARIANT)),
                FlowRow::new(tags, 8.0).line_spacing(8.0).width(Length::Fill),
            ]
            .spacing(8)
            .width(Length::Fill)
            .into(),
        );
    }

    if let Some(price) = &detail.price {
        if !price.is_free() {
            items.push(price_block(Some(price), false, 24.0, tokens));
        }
    }
    if detail.is_free_now() {
        items.push(price_block(None, true, 24.0, tokens));
    }

    if detail.is_free_now() && !owned {
        let claiming_this = state.claiming == Some(detail.app_id);
        let content: Element<'a, Message> = if claiming_this {
            row![
                Spinner::new(15.0, tokens.on_primary()).track_visible(false).thickness(2.0).view(),
                text("Adding…").size(14).font(medium()),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            text("Add to Library").size(14).font(medium()).into()
        };
        let claim_btn = AnimatedButton::new(container(content).width(Length::Fill).align_x(Alignment::Center))
            .width(Length::Fill)
            .padding(theme::padding4(11.0, 20.0, 11.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press_maybe(if claiming_this || state.claiming.is_some() {
                None
            } else {
                Some(Message::ClaimFree(detail.app_id))
            })
            .disabled(claiming_this || state.claiming.is_some())
            .style(theme::button_style::filled(tokens));
        items.push(claim_btn.into());
    } else if let Some(price) = &detail.price {
        if !price.is_free() && !owned {
            let buy_btn = AnimatedButton::new(
                container(
                    row![
                        icon(icons::EXTERNAL, 16.0, move |_t| tokens.on_primary()),
                        text(format!("Buy on Steam · {}", price.final_formatted)).size(14).font(medium()),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(theme::padding4(11.0, 20.0, 11.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::BuyOnSteam(detail.app_id))
            .style(theme::button_style::filled(tokens));
            items.push(buy_btn.into());
        }
    }

    let wishlisted = state.wishlist.contains(&detail.app_id);
    let busy_wish = state.wishlist_busy == Some(detail.app_id);
    let heart_color = if wishlisted {
        theme::hex(0xff8fa3)
    } else {
        tokens.on_secondary_container()
    };
    let wishlist_btn = AnimatedButton::new(
        container(
            row![
                icon(
                    if wishlisted { icons::HEART_FILLED } else { icons::HEART },
                    17.0,
                    move |_t| heart_color,
                ),
                text(if wishlisted { "On Wishlist" } else { "Add to Wishlist" }).size(14),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 20.0, 11.0, 20.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy_wish { None } else { Some(Message::WishlistToggle(detail.app_id)) })
    .disabled(busy_wish)
    .style(theme::button_style::tonal(tokens));
    items.push(wishlist_btn.into());

    let open_btn = AnimatedButton::new(
        container(
            row![
                icon(icons::EXTERNAL, 16.0, theme::color::muted),
                text("Open in browser").size(13).font(medium()),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenUrl(page_url(detail.app_id)))
    .style(theme::button_style::text(tokens));
    items.push(open_btn.into());

    container(column(items).spacing(12).width(Length::Fill))
        .width(Length::Fixed(380.0))
        .padding(24)
        .style(surface_style(24.0))
        .into()
}

pub(super) fn fact_row<'a>(label: &'static str, value: String, accent: bool, tokens: Tokens) -> Element<'a, Message> {
    let color = if accent { tokens.primary() } else { theme::ON_SURFACE };
    row![
        text(label).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        text(value)
            .size(13)
            .style(text_color(color))
            .width(Length::Fill)
            .align_x(Alignment::End)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
    ]
    .spacing(10)
    .align_y(Alignment::Start)
    .width(Length::Fill)
    .into()
}

pub(super) fn tag_chip<'a>(label: String) -> Element<'a, Message> {
    container(
        text(label)
            .size(12)
            .font(medium())
            .style(text_color(theme::ON_SURFACE_VARIANT)),
    )
    .padding(theme::padding4(5.0, 12.0, 5.0, 12.0))
    .style(|_t: &Theme| container::Style {
        background: Some(Background::Color(theme::SURFACE_HIGH)),
        border: Border { radius: 8.0.into(), ..Border::default() },
        ..container::Style::default()
    })
    .into()
}

pub(super) fn more_like_block<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    if state.more_like_loading && state.more_like.is_empty() {
        return loading("Looking for similar games…", tokens);
    }
    if let Some(error) = &state.more_like_error {
        if state.more_like.is_empty() {
            return text(error.clone()).size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into();
        }
    }
    if state.more_like.is_empty() {
        return text("No similar games found.").size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into();
    }
    let cards: Vec<Element<'a, Message>> = state
        .more_like
        .iter()
        .map(|listing| listing_card(state, library, listing, tokens))
        .collect();
    listing_grid(cards)
}

pub(super) fn guides_block<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    if state.guides_loading && state.guides.is_empty() {
        return loading("Loading guides…", tokens);
    }
    if let Some(error) = &state.guides_error {
        if state.guides.is_empty() {
            return text(error.clone()).size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into();
        }
    }
    if state.guides.is_empty() {
        return text("No guides yet for this game.").size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into();
    }
    let cards: Vec<Element<'a, Message>> = state
        .guides
        .iter()
        .map(|guide| {
            let image_el: Element<'a, Message> = match state.images.get(&guide.image_url).map(|path| state.art.file(path)) {
                Some(handle) => image(handle)
                    .width(Length::Fill)
                    .height(Length::Fixed(100.0))
                    .content_fit(ContentFit::Cover)
                    .border_radius(10.0)
                    .into(),
                None => placeholder(Length::Fill, 100.0),
            };
            let content = column![
                image_el,
                text(guide.title.clone()).size(13).font(medium()).width(Length::Fill),
                text(format!("by {}", guide.author))
                    .size(11)
                    .style(text_color(theme::ON_SURFACE_VARIANT)),
            ]
            .spacing(6)
            .width(Length::Fill);
            AnimatedButton::new(content)
                .width(Length::Fill)
                .padding(10)
                .clip_radius(20.0)
                .on_press(Message::OpenUrl(guide.url.clone()))
                .style(theme::button_style::card)
                .into()
        })
        .collect();
    listing_grid(cards)
}

pub(super) fn news_block<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut body: Vec<Element<'a, Message>> = Vec::new();
    if state.news_loading && state.news.is_empty() {
        body.push(loading("Loading news…", tokens));
    } else if let Some(error) = &state.news_error {
        body.push(text(error.clone()).size(13).style(text_color(theme::ERROR)).width(Length::Fill).into());
    } else if state.news.is_empty() {
        body.push(text("No news yet.").size(13).style(text_color(theme::ON_SURFACE_VARIANT)).into());
    } else {
        for (index, item) in state.news.iter().enumerate() {
            if index > 0 {
                body.push(divider());
            }
            let mut post: Vec<Element<'a, Message>> = vec![
                text(item.title.clone()).size(14).font(medium()).width(Length::Fill).into(),
            ];
            let mut meta_parts: Vec<String> = Vec::new();
            if !item.author.trim().is_empty() {
                meta_parts.push(item.author.trim().to_string());
            }
            let date = format_date(item.date_unix);
            if !date.is_empty() {
                meta_parts.push(date);
            }
            if !meta_parts.is_empty() {
                post.push(
                    text(meta_parts.join(" · "))
                        .size(11)
                        .style(text_color(theme::ON_SURFACE_VARIANT))
                        .into(),
                );
            }
            let contents = shorten(&item.contents, 700);
            if !contents.is_empty() {
                post.push(text(contents).size(13).width(Length::Fill).into());
            }
            if !item.url.is_empty() {
                post.push(
                    AnimatedButton::new(text("Read more").size(13))
                        .padding(theme::padding4(4.0, 6.0, 4.0, 6.0))
                        .clip_radius(theme::PILL)
                        .on_press(Message::OpenUrl(item.url.clone()))
                        .style(theme::button_style::text(tokens))
                        .into(),
                );
            }
            body.push(column(post).spacing(5).width(Length::Fill).into());
        }
    }
    column(body).spacing(10).width(Length::Fill).into()
}

pub(super) fn reviews_block<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut body: Vec<Element<'a, Message>> = Vec::new();
    if state.reviews_loading && state.reviews.is_none() {
        body.push(loading("Loading reviews…", tokens));
    } else if let Some(error) = &state.reviews_error {
        body.push(text(error.clone()).size(13).style(text_color(theme::ERROR)).width(Length::Fill).into());
    } else if let Some(reviews) = &state.reviews {
        if let Some(summary) = &reviews.summary {
            body.push(summary_row(summary, tokens));
        }
        if reviews.reviews.is_empty() {
            body.push(
                text("This game has no written reviews yet.")
                    .size(13)
                    .style(text_color(theme::ON_SURFACE_VARIANT))
                    .into(),
            );
        }
        for (index, review) in reviews.reviews.iter().enumerate() {
            if index > 0 {
                body.push(divider());
            }
            body.push(review_item(review));
        }
    }
    column(body).spacing(10).width(Length::Fill).into()
}

pub(super) fn summary_row<'a>(summary: &StoreReviewSummary, tokens: Tokens) -> Element<'a, Message> {
    row![
        column![
            text(summary.score_desc.clone()).size(18).font(medium()),
            text(format!(
                "{} of {} reviews are positive",
                summary.total_positive, summary.total_reviews
            ))
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(2)
        .width(Length::Fill),
        chip(format!("{}% positive", summary.positive_percent()), theme::Role::Success, tokens),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

pub(super) fn review_item<'a>(review: &StoreReview) -> Element<'a, Message> {
    let (thumb, color, label) = if review.recommended {
        (icons::THUMB_UP, theme::SUCCESS, "Recommended")
    } else {
        (icons::THUMB_DOWN, theme::ERROR, "Not recommended")
    };
    let badge = container(icon(thumb, 18.0, move |_t| color))
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(36.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(theme::with_alpha(color, 0.14))),
            border: Border { radius: 18.0.into(), ..Border::default() },
            ..container::Style::default()
        });
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    lines.push(
        text(format!("{label} · {}", playtime_text(review.playtime_minutes)))
            .size(12)
            .font(medium())
            .style(text_color(color))
            .into(),
    );
    if !review.text.is_empty() {
        let review_text = shorten(&review.text, 900);
        lines.push(text(review_text).size(13).width(Length::Fill).into());
    }
    let mut footer: Vec<String> = Vec::new();
    if review.votes_up > 0 {
        footer.push(format!("{} people found this helpful", review.votes_up));
    }
    let date = format_date(review.timestamp);
    if !date.is_empty() {
        footer.push(date);
    }
    if !footer.is_empty() {
        lines.push(
            text(footer.join(" · "))
                .size(11)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }
    row![badge, column(lines).spacing(5).width(Length::Fill)]
        .spacing(12)
        .align_y(Alignment::Start)
        .width(Length::Fill)
        .into()
}

pub(super) fn capsule_img<'a>(state: &'a State, url: &str, tokens: Tokens) -> Element<'a, Message> {
    match state.images.get(url).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fixed(150.0))
            .content_fit(ContentFit::Cover)
            .border_radius(16.0)
            .into(),

        None if state.images_failed.contains(url) || url.trim().is_empty() => container(icon(
            icons::STORE,
            26.0,
            move |_t| theme::ON_SURFACE_VARIANT,
        ))
        .width(Length::Fill)
        .height(Length::Fixed(150.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border {
                radius: 16.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into(),
        None => loading_box(Length::Fill, 150.0, tokens),
    }
}

pub(super) fn loading_box<'a>(width: Length, height: f32, tokens: Tokens) -> Element<'a, Message> {
    container(Spinner::new(20.0, tokens.primary()).track_visible(false).thickness(2.0).view())
        .width(width)
        .height(Length::Fixed(height))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

pub(super) fn movie_viewer<'a>(
    state: &'a State,
    movie: &'a StoreMovie,
    app_id: u32,
    _tokens: Tokens,
    height: f32,
) -> Element<'a, Message> {
    let target = if movie.video_url.trim().is_empty() {
        page_url(app_id)
    } else {
        movie.video_url.clone()
    };
    let poster: Element<'a, Message> = match state.images.get(&movie.thumbnail).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Cover)
            .border_radius(24.0)
            .into(),
        None => container(theme::space(Length::Fill, Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(theme::SURFACE_HIGH)),
                border: Border { radius: 24.0.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into(),
    };
    let play = container(icon(icons::PLAY, 30.0, move |_t| Color::WHITE))
        .width(Length::Fixed(72.0))
        .height(Length::Fixed(72.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::with_alpha(Color::BLACK, 0.62))),
            border: Border { radius: 36.0.into(), ..Border::default() },
            ..container::Style::default()
        });
    let caption = if movie.name.trim().is_empty() {
        "Watch trailer".to_string()
    } else {
        movie.name.trim().to_string()
    };
    let overlay = container(
        column![
            play,
            container(
                text(caption)
                    .size(14)
                    .font(medium())
                    .style(move |_t: &Theme| iced::widget::text::Style { color: Some(Color::WHITE) }),
            )
            .padding(theme::padding4(4.0, 12.0, 4.0, 12.0))
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(theme::with_alpha(Color::BLACK, 0.55))),
                border: Border { radius: 10.0.into(), ..Border::default() },
                ..container::Style::default()
            }),
            text("Opens in your browser")
                .size(11)
                .style(move |_t: &Theme| iced::widget::text::Style {
                    color: Some(theme::with_alpha(Color::WHITE, 0.8)),
                }),
        ]
        .spacing(8)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center);
    let frame = container(stack(vec![poster, overlay.into()]))
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 24.0.into(), ..Border::default() },
            ..container::Style::default()
        });
    mouse_area(frame).on_press(Message::OpenUrl(target)).into()
}

pub(super) fn screenshot_viewer<'a>(state: &'a State, shot: &'a StoreScreenshot, tokens: Tokens, height: f32) -> Element<'a, Message> {
    match state.images.get(&shot.full).map(|path| state.art.file(path)) {
        Some(handle) => container(
            image(handle)
                .width(Length::Fill)
                .height(Length::Fixed(height))
                .content_fit(ContentFit::Cover)
                .border_radius(24.0),
        )
        .width(Length::Fill)
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 24.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into(),
        None => loading_box(Length::Fill, height, tokens),
    }
}

pub(super) fn media_thumb<'a>(
    state: &'a State,
    url: &str,
    index: usize,
    selected: bool,
    is_movie: bool,
    tokens: Tokens,
) -> Element<'a, Message> {
    let thumb: Element<'a, Message> = match state.images.get(url).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fixed(132.0))
            .height(Length::Fixed(74.0))
            .content_fit(ContentFit::Cover)
            .border_radius(10.0)
            .into(),
        None => container(theme::space(Length::Fixed(132.0), Length::Fixed(74.0)))
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(theme::SURFACE_HIGH)),
                border: Border { radius: 10.0.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into(),
    };
    let content: Element<'a, Message> = if is_movie {
        stack(vec![
            thumb,
            container(icon(icons::PLAY, 24.0, move |_t| Color::WHITE))
                .width(Length::Fixed(132.0))
                .height(Length::Fixed(74.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
        ])
        .into()
    } else {
        thumb
    };
    let border_color = if selected { tokens.primary() } else { Color::TRANSPARENT };
    container(mouse_area(content).on_press(Message::MediaSelect(index)))
        .padding(2)
        .style(move |_t: &Theme| container::Style {
            border: Border {
                color: border_color,
                width: 2.0,
                radius: 14.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

pub(super) fn description_view<'a>(description: &str) -> Element<'a, Message> {
    let mut blocks: Vec<Element<'a, Message>> = Vec::new();
    for raw_line in description.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line == "•" {
            continue;
        }
        if let Some(item) = line.strip_prefix('•') {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            blocks.push(
                row![
                    text("•").size(13).width(Length::Fixed(10.0)).style(text_color(theme::ON_SURFACE_VARIANT)),
                    text(item.to_string()).size(13).width(Length::Fill),
                ]
                .spacing(4)
                .align_y(Alignment::Start)
                .width(Length::Fill)
                .into(),
            );
        } else if line.ends_with(':') && line.chars().count() <= 64 {
            blocks.push(text(line.to_string()).size(14).font(medium()).into());
        } else {
            blocks.push(text(line.to_string()).size(13).width(Length::Fill).into());
        }
    }
    column(blocks).spacing(9).width(Length::Fill).into()
}

pub(super) fn requirements_view<'a>(requirements: &str) -> Element<'a, Message> {
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    for raw_line in requirements.lines() {
        let line = raw_line.trim().trim_start_matches('•').trim();
        if line.is_empty() {
            continue;
        }
        if let Some((label, value)) = line.split_once(':') {
            let label = label.trim();
            let value = value.trim();
            if !label.is_empty() && !value.is_empty() && label.chars().count() <= 26 {
                rows.push(
                    row![
                        text(label.to_string())
                            .size(12)
                            .style(text_color(theme::ON_SURFACE_VARIANT))
                            .width(Length::Fixed(140.0)),
                        text(value.to_string()).size(13).width(Length::Fill),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Start)
                    .width(Length::Fill)
                    .into(),
                );
                continue;
            }
        }
        rows.push(text(line.to_string()).size(13).width(Length::Fill).into());
    }
    column(rows).spacing(6).width(Length::Fill).into()
}

pub(super) fn activate_dialog<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let close = AnimatedButton::new(icon(icons::CLOSE, 18.0, theme::color::muted))
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(36.0))
        .padding(0)
        .clip_radius(theme::PILL)
        .on_press(Message::ActivateClose)
        .style(theme::button_style::icon);
    let title_row = row![
        column![
            text("Activate a Product on Steam").size(20).font(medium()),
            text("Enter your Steam product key (CD key).").size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(3)
        .width(Length::Fill),
        close,
    ]
    .spacing(10)
    .align_y(Alignment::Start);

    let input = text_input("XXXXX-XXXXX-XXXXX-XXXXX", &state.activate_key)
        .on_input(Message::ActivateInput)
        .on_submit(Message::ActivateSubmit)
        .padding(theme::padding4(13.0, 14.0, 13.0, 14.0))
        .size(14)
        .width(Length::Fill)
        .style(theme::input_style::normal(tokens));

    let mut children: Vec<Element<'a, Message>> = vec![title_row.into(), input.into()];
    if let Some((ok, message)) = &state.activate_feedback {
        let color = if *ok { theme::SUCCESS } else { theme::ERROR };
        children.push(
            container(
                text(message.clone())
                    .size(12)
                    .style(text_color(color))
                    .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(theme::with_alpha(color, 0.12))),
                border: Border { radius: 12.0.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into(),
        );
    }

    let can_submit = !state.activate_key.trim().is_empty() && !state.activate_busy;
    let activate_content: Element<'a, Message> = if state.activate_busy {
        row![
            Spinner::new(15.0, tokens.on_primary()).track_visible(false).thickness(2.0).view(),
            text("Activating…").size(14),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        text("Activate").size(14).font(medium()).into()
    };
    let activate_btn = AnimatedButton::new(activate_content)
        .padding(theme::padding4(10.0, 22.0, 10.0, 22.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if can_submit { Some(Message::ActivateSubmit) } else { None })
        .disabled(!can_submit)
        .style(theme::button_style::filled(tokens));
    let cancel_btn = AnimatedButton::new(text("Cancel").size(14))
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::ActivateClose)
        .style(theme::button_style::tonal(tokens));
    children.push(
        row![theme::space(Length::Fill, Length::Shrink), cancel_btn, activate_btn]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
    );
    column(children).spacing(14).width(Length::Fill).into()
}
