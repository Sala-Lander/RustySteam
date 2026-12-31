use super::*;
use iced::widget::column;

pub(super) fn browse_view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = vec![store_chips(state, tokens)];
    if let Some(query) = &state.submitted_query {
        children.push(search_results(state, library, query, tokens));
    } else if state.wishlist_only {
        children.push(wishlist_view(state, library, tokens));
    } else if state.browse_filter.is_some() {
        children.push(browse_results(state, library, tokens));
    } else {
        children.push(featured_view(state, library, tokens));
    }
    column(children).spacing(20).width(Length::Fill).into()
}

pub(super) fn search_field<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let input = text_input("Search the Steam Store…", &state.search)
        .on_input(Message::SearchChanged)
        .on_submit(Message::SearchSubmit)
        .padding(theme::padding4(12.0, 42.0, 12.0, 42.0))
        .size(14)
        .style(theme::input_style::search(tokens));
    let search_icon = container(icon(icons::SEARCH, 17.0, theme::color::muted))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::padding4(0.0, 0.0, 0.0, 15.0))
        .align_y(Alignment::Center)
        .align_x(Alignment::Start);
    let mut layers: Vec<Element<'a, Message>> = vec![input.into(), search_icon.into()];
    if !state.search.is_empty() {
        let clear = AnimatedButton::new(icon(icons::CLOSE, 15.0, theme::color::muted))
            .width(Length::Fixed(30.0))
            .height(Length::Fixed(30.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::SearchClear)
            .style(theme::button_style::icon);
        layers.push(
            container(container(clear).padding(theme::padding4(0.0, 6.0, 0.0, 0.0)))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::End)
                .align_y(Alignment::Center)
                .into(),
        );
    }
    stack(layers).width(Length::Fill).into()
}

pub(super) fn store_chips<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let home_selected = state.view == View::Browse
        && !state.wishlist_only
        && state.submitted_query.is_none()
        && state.browse_filter.is_none();
    let wishlist_selected = state.view == View::Browse
        && state.wishlist_only
        && state.submitted_query.is_none();
    let mut chips: Vec<Element<'a, Message>> = vec![
        store_chip("Featured", home_selected, Message::OpenBrowse, tokens),
        store_chip("Wishlist", wishlist_selected, Message::OpenWishlist, tokens),
    ];
    let filters: [(&str, StoreBrowseBy); 7] = [
        ("Strategy", StoreBrowseBy::genre("Strategy")),
        ("Action", StoreBrowseBy::genre("Action")),
        ("RPG", StoreBrowseBy::genre("RPG")),
        ("Indie", StoreBrowseBy::genre("Indie")),
        ("Co-op", StoreBrowseBy::category(9, "Co-op")),
        ("Single-player", StoreBrowseBy::category(2, "Single-player")),
        ("Free to Play", StoreBrowseBy::tag(113, "Free to Play")),
    ];
    for (label, filter) in filters {
        let selected = state.submitted_query.is_none() && state.browse_filter.as_ref() == Some(&filter);
        chips.push(store_chip(label, selected, Message::BrowseFilter(filter), tokens));
    }
    FlowRow::new(chips, 8.0).line_spacing(8.0).width(Length::Fill).into()
}

pub(super) fn store_chip<'a>(label: &'a str, selected: bool, on_press: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(text(label).size(13).font(medium()))
        .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
        .clip_radius(16.0)
        .on_press(on_press)
        .style(move |t: &Theme, status| store_chip_style(selected, tokens, t, status))
        .into()
}

pub(super) fn store_chip_style(
    selected: bool,
    tokens: Tokens,
    _theme: &Theme,
    _status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    use iced::widget::button;
    if selected {
        button::Style {
            background: Some(Background::Color(tokens.secondary_container())),
            text_color: tokens.on_secondary_container(),
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..button::Style::default()
        }
    } else {
        button::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            text_color: theme::ON_SURFACE_VARIANT,
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..button::Style::default()
        }
    }
}

pub(super) fn search_results<'a>(
    state: &'a State,
    library: &'a library::State,
    query: &str,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let shown = state.search_result.as_ref().map(|result| result.items.len()).unwrap_or(0);
    let total = state
        .search_result
        .as_ref()
        .map(|result| result.total)
        .unwrap_or(0)
        .max(shown as u32);
    let count_label = if state.search_loading {
        String::new()
    } else if total > shown as u32 {
        format!("Showing {shown} of {total} games")
    } else {
        format!("{shown} games")
    };
    let heading = row![
        text(format!("Results for “{query}”")).size(22).font(medium()),
        text(count_label)
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        AnimatedButton::new(text("Clear").size(13))
            .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::SearchClear)
            .style(theme::button_style::text(tokens)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    children.push(heading.into());

    if state.search_loading {
        children.push(loading("Searching the Store…", tokens));
    } else if let Some(error) = &state.search_error {
        children.push(error_box(error, "Try again", Message::SearchSubmit, tokens));
    } else if let Some(result) = &state.search_result {
        if result.items.is_empty() {
            children.push(empty_note("No games found. Try another name.", tokens));
        } else {
            let cards: Vec<Element<'a, Message>> = result
                .items
                .iter()
                .map(|listing| listing_card(state, library, listing, tokens))
                .collect();
            children.push(listing_grid(cards));
            if (shown as u32) < total {
                let note = text(format!("Showing {shown} of {total} games."))
                    .size(12)
                    .style(text_color(theme::ON_SURFACE_VARIANT));
                let more_content: Element<'a, Message> = if state.search_more_loading {
                    row![
                        Spinner::new(15.0, tokens.on_secondary_container())
                            .track_visible(false)
                            .thickness(2.0)
                            .view(),
                        text("Loading more…").size(13),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
                } else {
                    text("Show more").size(13).into()
                };
                let more = AnimatedButton::new(more_content)
                    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
                    .clip_radius(theme::PILL)
                    .on_press_maybe(if state.search_more_loading {
                        None
                    } else {
                        Some(Message::SearchShowMore)
                    })
                    .disabled(state.search_more_loading)
                    .style(theme::button_style::tonal(tokens));
                children.push(
                    row![note, theme::space(Length::Fill, Length::Shrink), more]
                        .spacing(10)
                        .align_y(Alignment::Center)
                        .into(),
                );
            }
        }
    }
    column(children).spacing(12).width(Length::Fill).into()
}

pub(super) fn wishlist_view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let refresh = AnimatedButton::new(
        row![
            icon(icons::SYNC, 16.0, move |_t| tokens.on_secondary_container()),
            text("Refresh").size(13),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if state.wishlist_loading {
        None
    } else {
        Some(Message::RetryWishlist)
    })
    .disabled(state.wishlist_loading)
    .style(theme::button_style::tonal(tokens));
    let heading = row![
        text("Wishlist").size(22).font(medium()),
        text(if state.wishlist_loaded {
            format!("{} games", state.wishlist.len())
        } else {
            String::new()
        })
        .size(12)
        .style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        refresh,
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    children.push(heading.into());

    if let Some(error) = &state.wishlist_error {
        children.push(error_box(error, "Try again", Message::RetryWishlist, tokens));
    } else if (state.wishlist_loading || state.wishlist_cards_loading) && state.wishlist_cards.is_empty() {
        children.push(loading("Loading your wishlist…", tokens));
    } else if state.wishlist_cards.is_empty() {
        let note = if state.wishlist.is_empty() {
            "Your wishlist is empty. Click the heart on a game to add it."
        } else {
            "The wishlist games could not be loaded. Press Refresh to try again."
        };
        children.push(empty_note(note, tokens));
    } else {
        let cards: Vec<Element<'a, Message>> = state
            .wishlist_cards
            .iter()
            .map(|listing| listing_card(state, library, listing, tokens))
            .collect();
        let shown = state.wishlist_cards.len();
        let total = state.wishlist_order.len().max(state.wishlist.len());
        children.push(listing_grid(cards));
        if shown < total {
            let note = text(format!("Showing {shown} of {total} games on your wishlist."))
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT));
            if state.wishlist_next_start < state.wishlist_order.len() {
                let more_content: Element<'a, Message> = if state.wishlist_cards_loading {
                    row![
                        Spinner::new(15.0, tokens.on_secondary_container())
                            .track_visible(false)
                            .thickness(2.0)
                            .view(),
                        text("Loading more…").size(13),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
                } else {
                    text("Show more").size(13).into()
                };
                let more = AnimatedButton::new(more_content)
                    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
                    .clip_radius(theme::PILL)
                    .on_press_maybe(if state.wishlist_cards_loading {
                        None
                    } else {
                        Some(Message::WishlistShowMore)
                    })
                    .disabled(state.wishlist_cards_loading)
                    .style(theme::button_style::tonal(tokens));
                children.push(
                    row![note, theme::space(Length::Fill, Length::Shrink), more]
                        .spacing(10)
                        .align_y(Alignment::Center)
                        .into(),
                );
            } else {
                children.push(note.into());
            }
        }
    }
    column(children).spacing(12).width(Length::Fill).into()
}

pub(super) fn featured_view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    if state.featured_loading && state.featured.is_none() {
        return loading("Loading the Store…", tokens);
    }
    if let Some(error) = &state.featured_error {
        if state.featured.is_none() {
            return error_box(error, "Try again", Message::RetryFeatured, tokens);
        }
    }
    let Some(featured) = &state.featured else {
        return loading("Loading the Store…", tokens);
    };
    let mut children: Vec<Element<'a, Message>> = Vec::new();

    let hero = featured
        .specials
        .first()
        .or_else(|| featured.top_sellers.first())
        .or_else(|| featured.new_releases.first())
        .or_else(|| featured.coming_soon.first());
    if let Some(listing) = hero {
        children.push(
            responsive(move |size| hero_card(state, library, listing, tokens, size.width))
                .width(Length::Fill)
                .into(),
        );
    }

    let sections: [(&str, &Vec<StoreListing>, &str); 4] = [
        ("Discounts & Events", &featured.specials, "https://store.steampowered.com/specials/"),
        ("Top sellers", &featured.top_sellers, "https://store.steampowered.com/search/?filter=topsellers"),
        ("New releases", &featured.new_releases, "https://store.steampowered.com/explore/new/"),
        ("Coming soon", &featured.coming_soon, "https://store.steampowered.com/explore/upcoming/"),
    ];
    for (title, items, url) in sections {
        if items.is_empty() {
            continue;
        }
        let cards: Vec<Element<'a, Message>> = items
            .iter()
            .take(8)
            .map(|listing| listing_card(state, library, listing, tokens))
            .collect();
        children.push(
            column![
                section_header(title, Some(("See all", Message::OpenUrl(url.to_string()))), tokens),
                listing_grid(cards),
            ]
            .spacing(12)
            .width(Length::Fill)
            .into(),
        );
    }
    if !state.wishlist_cards.is_empty() {
        let cards: Vec<Element<'a, Message>> = state
            .wishlist_cards
            .iter()
            .take(8)
            .map(|listing| listing_card(state, library, listing, tokens))
            .collect();
        children.push(
            column![
                section_header("Your wishlist", Some(("See all", Message::OpenWishlist)), tokens),
                listing_grid(cards),
            ]
            .spacing(12)
            .width(Length::Fill)
            .into(),
        );
    }
    if children.is_empty() {
        children.push(empty_note("Nothing to show right now.", tokens));
    }
    children.push(browse_chips(state, tokens));
    column(children).spacing(28).width(Length::Fill).into()
}

pub(super) fn hero_card<'a>(
    state: &'a State,
    library: &'a library::State,
    listing: &'a StoreListing,
    tokens: Tokens,
    avail_width: f32,
) -> Element<'a, Message> {
    const PANEL_WIDTH: f32 = 360.0;
    const GAP: f32 = 14.0;
    const CAPSULE_ASPECT: f32 = 616.0 / 353.0;
    const RADIUS: f32 = 28.0;

    let art_width = (avail_width - PANEL_WIDTH - GAP).max(300.0);
    let height = (art_width / CAPSULE_ASPECT).clamp(200.0, 560.0);
    let art: Element<'a, Message> = match state.images.get(&listing.image_url).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(RADIUS)
            .into(),
        None => container(Spinner::new(20.0, tokens.primary()).track_visible(false).thickness(2.0).view())
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(theme::SURFACE_HIGH)),
                border: Border { radius: RADIUS.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into(),
    };
    let art_card = container(art)
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .clip(true)
        .style(surface_style(RADIUS));
    let owned = library.game(AppId(listing.app_id)).is_some();
    let mut details: Vec<Element<'a, Message>> = Vec::new();
    details.push(chip("FEATURED & RECOMMENDED", theme::Role::Accent, tokens));
    details.push(text(listing.name.clone()).size(24).font(medium()).width(Length::Fill).into());
    if owned {
        details.push(chip("In Library", theme::Role::Success, tokens));
    }
    details.push(theme::space(Length::Shrink, Length::Fill).into());
    details.push(price_block(listing.price.as_ref(), listing.is_free(), 24.0, tokens));

    let wishlisted = state.wishlist.contains(&listing.app_id);
    let busy = state.wishlist_busy == Some(listing.app_id);
    let heart_color = if wishlisted { theme::hex(0xff8fa3) } else { tokens.on_secondary_container() };
    let view_btn = AnimatedButton::new(
        container(
            row![
                text("View page").size(14).font(medium()),
                icon(icons::CHEVRON_RIGHT, 17.0, move |_t| tokens.on_primary()),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 16.0, 11.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenGame(listing.app_id))
    .style(theme::button_style::filled(tokens));
    let wish_btn = AnimatedButton::new(
        container(
            row![
                icon(
                    if wishlisted { icons::HEART_FILLED } else { icons::HEART },
                    17.0,
                    move |_t| heart_color,
                ),
                text(if wishlisted { "On Wishlist" } else { "Wishlist" }).size(14),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 16.0, 11.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy { None } else { Some(Message::WishlistToggle(listing.app_id)) })
    .disabled(busy)
    .style(theme::button_style::tonal(tokens));
    details.push(row![view_btn, wish_btn].spacing(10).width(Length::Fill).into());

    let panel = container(column(details).spacing(12).width(Length::Fill))
        .width(Length::Fixed(PANEL_WIDTH))
        .height(Length::Fixed(height))
        .padding(24)
        .style(surface_style(RADIUS));
    row![art_card, panel]
        .spacing(GAP)
        .width(Length::Fill)
        .align_y(Alignment::Start)
        .into()
}

pub(super) fn listing_card<'a>(
    state: &'a State,
    library: &'a library::State,
    listing: &'a StoreListing,
    tokens: Tokens,
) -> Element<'a, Message> {
    let art_height = 170.0;
    let art_radius = iced::border::Radius {
        top_left: 20.0,
        top_right: 20.0,
        ..iced::border::Radius::default()
    };
    let art: Element<'a, Message> = match state.images.get(&listing.image_url).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fixed(art_height))
            .content_fit(ContentFit::Cover)
            .border_radius(art_radius)
            .into(),
        None => art_placeholder(art_height, art_radius),
    };
    let owned = library.game(AppId(listing.app_id)).is_some();
    let mut art_layers: Vec<Element<'a, Message>> = vec![art];
    if owned {
        art_layers.push(
            container(chip("In Library", theme::Role::Success, tokens))
                .width(Length::Fill)
                .height(Length::Fixed(art_height))
                .align_x(Alignment::Start)
                .align_y(Alignment::Start)
                .padding(8)
                .into(),
        );
    }
    let art_stack: Element<'a, Message> = mouse_area(
        stack(art_layers)
            .width(Length::Fill)
            .height(Length::Fixed(art_height)),
    )
    .on_press(Message::OpenGame(listing.app_id))
    .into();

    let wishlisted = state.wishlist.contains(&listing.app_id);
    let heart_color = if wishlisted { theme::hex(0xff8fa3) } else { theme::ON_SURFACE_VARIANT };
    let busy = state.wishlist_busy == Some(listing.app_id);
    let heart = AnimatedButton::new(icon(
        if wishlisted { icons::HEART_FILLED } else { icons::HEART },
        17.0,
        move |_t| heart_color,
    ))
    .width(Length::Fixed(32.0))
    .height(Length::Fixed(32.0))
    .padding(0)
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy { None } else { Some(Message::WishlistToggle(listing.app_id)) })
    .disabled(busy)
    .style(theme::button_style::icon);

    let title = mouse_area(
        text(listing.name.clone())
            .size(14)
            .font(medium())
            .width(Length::Fill),
    )
    .on_press(Message::OpenGame(listing.app_id));
    let info = container(
        column![
            row![
                price_block(listing.price.as_ref(), listing.is_free(), 14.0, tokens),
                theme::space(Length::Fill, Length::Shrink),
                heart,
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::Fill),
            title,
        ]
        .spacing(8)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(12.0, 14.0, 16.0, 14.0));

    container(column![art_stack, info].width(Length::Fill))
        .width(Length::Fill)
        .clip(true)
        .style(surface_style(20.0))
        .into()
}

pub(super) fn listing_grid<'a>(cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    grid(cards)
        .fluid(340.0)
        .spacing(16)
        .height(Length::Shrink)
        .into()
}

pub(super) fn section_header<'a>(
    title: impl Into<String>,
    action: Option<(&'static str, Message)>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut items: Vec<Element<'a, Message>> = vec![
        text(title.into()).size(22).font(medium()).into(),
        theme::space(Length::Fill, Length::Shrink).into(),
    ];
    if let Some((label, on_press)) = action {
        items.push(
            AnimatedButton::new(
                row![
                    text(label).size(13).font(medium()),
                    icon(icons::CHEVRON_RIGHT, 16.0, move |_t| tokens.primary()),
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(6.0, 8.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(on_press)
            .style(theme::button_style::text(tokens))
            .into(),
        );
    }
    row(items).spacing(8).align_y(Alignment::Center).width(Length::Fill).into()
}

pub(super) fn surface_style(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(theme::SURFACE_CONTAINER)),
        text_color: Some(theme::ON_SURFACE),
        border: Border { radius: radius.into(), ..Border::default() },
        ..container::Style::default()
    }
}

pub(super) fn price_block<'a>(price: Option<&StorePrice>, is_free: bool, size: f32, tokens: Tokens) -> Element<'a, Message> {
    if is_free || price.map(StorePrice::is_free).unwrap_or(false) {
        return text("Free")
            .size(size)
            .font(medium())
            .style(text_color(tokens.primary()))
            .into();
    }
    let Some(price) = price else {
        return theme::space(Length::Shrink, Length::Shrink).into();
    };
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    if price.discount_percent > 0 {
        parts.push(discount_badge(price.discount_percent));
    }
    parts.push(text(price.final_formatted.clone()).size(size).font(medium()).into());
    if price.discount_percent > 0 && price.initial_formatted != price.final_formatted {
        parts.push(
            text(price.initial_formatted.clone())
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }
    row(parts).spacing(8).align_y(Alignment::Center).into()
}

pub(super) fn discount_badge<'a>(percent: u32) -> Element<'a, Message> {
    container(
        text(format!("-{percent}%"))
            .size(12)
            .font(medium())
            .style(text_color(theme::SUCCESS)),
    )
    .padding(theme::padding4(3.0, 8.0, 3.0, 8.0))
    .style(|_t: &Theme| container::Style {
        background: Some(Background::Color(theme::with_alpha(theme::SUCCESS, 0.16))),
        border: Border { radius: 8.0.into(), ..Border::default() },
        ..container::Style::default()
    })
    .into()
}

pub(super) fn art_placeholder<'a>(height: f32, radius: iced::border::Radius) -> Element<'a, Message> {
    container(theme::space(Length::Fill, Length::Fixed(height)))
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius, ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

pub(super) fn browse_chips<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut groups: Vec<Element<'a, Message>> = Vec::new();
    let mut make = |title: &'static str, chips: Vec<(&'static str, StoreBrowseBy)>| {
        let mut items: Vec<Element<'a, Message>> = Vec::new();
        for (label, filter) in chips {
            let selected = state.browse_filter.as_ref() == Some(&filter);
            items.push(
                AnimatedButton::new(
                    text(label)
                        .size(12)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                )
                .padding(theme::padding4(6.0, 11.0, 6.0, 11.0))
                .clip_radius(theme::PILL)
                .on_press(Message::BrowseFilter(filter.clone()))
                .style(theme::button_style::filter_chip(selected, tokens))
                .into(),
            );
        }
        groups.push(
            column![
                text(title).size(13).font(medium()),
                FlowRow::new(items, 6.0).line_spacing(6.0).width(Length::Fill),
            ]
            .spacing(7)
            .width(Length::Fill)
            .into(),
        );
    };
    make(
        "Genres",
        STORE_GENRES.iter().map(|name| (*name, StoreBrowseBy::genre(name))).collect(),
    );
    make(
        "Popular tags",
        STORE_TAGS.iter().map(|(id, name)| (*name, StoreBrowseBy::tag(*id, name))).collect(),
    );
    make(
        "Features",
        STORE_CATEGORIES
            .iter()
            .map(|(id, name)| (*name, StoreBrowseBy::category(*id, name)))
            .collect(),
    );
    section_card("Browse by genre, tag or feature", column(groups).spacing(12).width(Length::Fill).into())
}

pub(super) fn browse_results<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let label = state
        .browse_filter
        .as_ref()
        .map(|filter| filter.label())
        .unwrap_or_default();
    let shown = state.browse_result.as_ref().map(|result| result.items.len()).unwrap_or(0);
    let total = state
        .browse_result
        .as_ref()
        .map(|result| result.total)
        .unwrap_or(0)
        .max(shown as u32);
    let count_label = if state.browse_loading {
        String::new()
    } else if total > shown as u32 {
        format!("Showing {shown} of {total} games")
    } else {
        format!("{shown} games")
    };
    let heading = row![
        text(label).size(22).font(medium()),
        text(count_label).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        AnimatedButton::new(text("Clear filter").size(13))
            .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::OpenBrowse)
            .style(theme::button_style::text(tokens)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    children.push(heading.into());
    if state.browse_loading {
        children.push(loading("Loading games…", tokens));
    } else if let Some(error) = &state.browse_error {
        children.push(error_box(error, "Try again", Message::BrowseRetry, tokens));
    } else if let Some(result) = &state.browse_result {
        if result.items.is_empty() {
            children.push(empty_note("No games found for this filter.", tokens));
        } else {
            let cards: Vec<Element<'a, Message>> = result
                .items
                .iter()
                .map(|listing| listing_card(state, library, listing, tokens))
                .collect();
            children.push(listing_grid(cards));
            if (shown as u32) < total {
                let more_content: Element<'a, Message> = if state.browse_more_loading {
                    row![
                        Spinner::new(15.0, tokens.on_secondary_container())
                            .track_visible(false)
                            .thickness(2.0)
                            .view(),
                        text("Loading more…").size(13),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
                } else {
                    text("Show more").size(13).into()
                };
                let more = AnimatedButton::new(more_content)
                    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
                    .clip_radius(theme::PILL)
                    .on_press_maybe(if state.browse_more_loading {
                        None
                    } else {
                        Some(Message::BrowseShowMore)
                    })
                    .disabled(state.browse_more_loading)
                    .style(theme::button_style::tonal(tokens));
                children.push(
                    row![
                        text(format!("Showing {shown} of {total} games."))
                            .size(12)
                            .style(text_color(theme::ON_SURFACE_VARIANT)),
                        theme::space(Length::Fill, Length::Shrink),
                        more,
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into(),
                );
            }
        }
    }
    column(children).spacing(12).width(Length::Fill).into()
}
