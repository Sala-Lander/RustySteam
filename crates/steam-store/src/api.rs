//! Public Steam Store JSON endpoints.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use crate::clean::{clean_text, decode_entities};
use crate::client;
use crate::model::{
    StoreBrowseBy, StoreFeatured, StoreGameDetails, StoreGuide, StoreListing, StoreMovie, StoreNewsItem, StorePlatforms,
    StorePrice, StoreReview, StoreReviewSummary, StoreReviews, StoreScreenshot, StoreSearch,
};

const STORE: &str = "https://store.steampowered.com";
const NEWS: &str = "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/";

/// Format a cent amount for a currency, e.g. 969 EUR -> "€ 9,69".
pub fn format_money(currency: &str, cents: u32) -> String {
    let amount = cents as f64 / 100.0;
    let code = currency.to_ascii_uppercase();
    if code.is_empty() {
        return format!("{:.2}", amount).replace('.', ",");
    }
    match code.as_str() {
        "EUR" => format!("€ {:.2}", amount).replace('.', ","),
        "USD" => format!("${:.2}", amount),
        "GBP" => format!("£{:.2}", amount),
        _ => format!("{} {:.2}", currency, amount).replace('.', ","),
    }
}

fn price_from_parts(currency: &str, initial: u32, final_price: u32, discount_percent: u32) -> StorePrice {
    StorePrice {
        currency: currency.to_string(),
        initial,
        final_price,
        discount_percent,
        initial_formatted: format_money(currency, initial),
        final_formatted: format_money(currency, final_price),
    }
}

async fn get_text(url: &str, query: &[(&str, &str)]) -> Result<String, String> {
    let mut request = client().get(url);
    if !query.is_empty() {
        request = request.query(query);
    }
    let response = request
        .send()
        .await
        .map_err(|_| "Could not reach Steam. Check your internet and try again.".to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Steam returned an error (HTTP {}).", status.as_u16()));
    }
    response
        .text()
        .await
        .map_err(|_| "Steam sent an answer that could not be read.".to_string())
}

// -- search ---------------------------------------------------------------

/// How many search results one Store request asks Steam for.
pub const SEARCH_PAGE_SIZE: usize = 50;

#[derive(Debug, Deserialize)]
struct RawSearchPage {
    #[serde(default)]
    total_count: u32,
    #[serde(default)]
    start: u32,
    #[serde(default)]
    results_html: String,
}

fn app_id_from_href(href: &str) -> Option<u32> {
    let rest = &href[href.find("/app/")? + "/app/".len()..];
    let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok().filter(|id| *id > 0)
}

fn attr_after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let start = text.find(marker)? + marker.len();
    let rest = &text[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn text_after<'a>(text: &'a str, marker: &str, close: &str) -> Option<&'a str> {
    let start = text.find(marker)? + marker.len();
    let rest = &text[start..];
    let open = rest.find('>')? + 1;
    let rest = &rest[open..];
    let end = rest.find(close)?;
    Some(rest[..end].trim())
}

/// Price of one search result row from the row's markup.
fn search_price(row: &str) -> Option<StorePrice> {
    let final_cents: u32 = attr_after(row, "data-price-final=\"")?.parse().ok()?;
    let final_text = text_after(row, "discount_final_price", "<")
        .map(clean_text)
        .filter(|text| !text.is_empty())?;
    let discount: u32 = attr_after(row, "data-discount=\"")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if final_cents == 0 {
        // A zero price with no "Free" text is an unreleased or unavailable item.
        if !final_text.eq_ignore_ascii_case("free") && discount == 0 {
            return None;
        }
        return Some(StorePrice {
            currency: "EUR".to_string(),
            initial: 0,
            final_price: 0,
            discount_percent: 0,
            initial_formatted: final_text.clone(),
            final_formatted: final_text,
        });
    }
    let mut price = StorePrice {
        currency: "EUR".to_string(),
        initial: final_cents,
        final_price: final_cents,
        discount_percent: 0,
        initial_formatted: final_text.clone(),
        final_formatted: final_text,
    };
    if discount > 0 && discount < 100 {
        // Steam does not always print the old price; work it back from the
        // discount percentage and the exact final price in cents.
        let initial = ((final_cents as u64 * 100 + (100 - discount) as u64 / 2) / (100 - discount) as u64) as u32;
        price.initial = initial;
        price.discount_percent = discount;
        price.initial_formatted = text_after(row, "discount_original_price", "<")
            .map(clean_text)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| format_money("EUR", initial));
    }
    Some(price)
}

/// Parse one `search/results` answer (JSON with a `results_html` fragment).
pub fn parse_search_page(body: &str) -> Result<StoreSearch, String> {
    let raw: RawSearchPage =
        serde_json::from_str(body).map_err(|_| "Steam sent an unexpected search answer.".to_string())?;
    let mut items: Vec<StoreListing> = Vec::new();
    let mut rows: usize = 0;
    for chunk in raw.results_html.split("<a href=\"").skip(1) {
        let href = chunk.split('"').next().unwrap_or("");
        let row = chunk.split("</a>").next().unwrap_or(chunk);
        if !row.contains("search_result_row") {
            continue;
        }
        rows += 1;
        let Some(app_id) = app_id_from_href(href) else {
            // Bundles and packages have no Store app page.
            continue;
        };
        let name = text_after(row, "class=\"title\"", "</span")
            .map(clean_text)
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let capsule = row
            .find("class=\"search_capsule\"")
            .map(|pos| &row[pos..])
            .unwrap_or(row);
        let image_url = attr_after(capsule, "<img src=\"")
            .map(|url| decode_entities(url.trim()))
            .unwrap_or_default();
        let price = search_price(row);
        items.push(StoreListing {
            app_id,
            name,
            image_url,
            price,
        });
    }
    let total = raw.total_count;
    let next_start = if rows == 0 {
        total as usize
    } else {
        (raw.start as usize + rows).min(total as usize)
    };
    Ok(StoreSearch {
        total,
        items,
        next_start,
    })
}

/// Search one page of the Steam Store (English, Belgium region).
pub async fn fetch_search_page(term: &str, start: usize, count: usize) -> Result<StoreSearch, String> {
    let term = term.trim();
    if term.is_empty() {
        return Ok(StoreSearch::default());
    }
    let start = start.to_string();
    let count = count.max(1).to_string();
    let body = get_text(
        &format!("{STORE}/search/results/"),
        &[
            ("query", ""),
            ("start", start.as_str()),
            ("count", count.as_str()),
            ("term", term),
            ("infinite", "1"),
            ("cc", "BE"),
            ("l", "english"),
        ],
    )
    .await?;
    parse_search_page(&body)
}

/// Search the first page of the Steam Store.
pub async fn fetch_search(term: &str) -> Result<StoreSearch, String> {
    fetch_search_page(term, 0, SEARCH_PAGE_SIZE).await
}

/// Query parameters for one browse page (pure, so it can be tested).
pub fn browse_params(filter: &StoreBrowseBy, start: usize, count: usize) -> Vec<(&'static str, String)> {
    let (key, value) = filter.query_param();
    vec![
        ("query", String::new()),
        ("start", start.to_string()),
        ("count", count.max(1).to_string()),
        (key, value),
        ("infinite", "1".to_string()),
        ("cc", "BE".to_string()),
        ("l", "english".to_string()),
    ]
}

/// Browse one page of the Steam Store by genre, tag or category.
pub async fn fetch_browse_page(filter: &StoreBrowseBy, start: usize, count: usize) -> Result<StoreSearch, String> {
    let owned = browse_params(filter, start, count);
    let query: Vec<(&str, &str)> = owned.iter().map(|(key, value)| (*key, value.as_str())).collect();
    let body = get_text(&format!("{STORE}/search/results/"), &query).await?;
    parse_search_page(&body)
}

/// "More like this": Steam's similar-games page gives app ids; the ids are
/// turned into cards (name, image, price) with the normal listing call.
/// The game itself is left out.
pub fn parse_more_like_ids(app_id: u32, body: &str) -> Vec<u32> {
    let mut ids: Vec<u32> = Vec::new();
    let mut rest = body;
    while let Some(pos) = rest.find("data-ds-appid=\"") {
        rest = &rest[pos + "data-ds-appid=\"".len()..];
        let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        let Ok(id) = digits.parse::<u32>() else {
            continue;
        };
        if id == 0 || id == app_id || ids.contains(&id) {
            continue;
        }
        ids.push(id);
        if ids.len() >= 12 {
            break;
        }
    }
    ids
}

/// Load games like this one (the "More like this" row of a game page).
pub async fn fetch_more_like(app_id: u32) -> Result<Vec<StoreListing>, String> {
    let body = get_text(
        &format!("{STORE}/recommended/morelike/app/{app_id}"),
        &[("cc", "BE"), ("l", "english")],
    )
    .await?;
    let ids = parse_more_like_ids(app_id, &body);
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    fetch_listings(&ids).await
}

/// Parse the guide cards from a Steam Community guides page.
pub fn parse_guides(body: &str) -> Vec<StoreGuide> {
    let mut guides: Vec<StoreGuide> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for chunk in body.split("data-publishedfileid=\"").skip(1) {
        let digits: String = chunk.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if digits.is_empty() || seen.contains(&digits) {
            continue;
        }
        let row = chunk.split("</script>").next().unwrap_or(chunk);
        let Some(title) = text_after(row, "class=\"workshopItemTitle\"", "</div")
            .map(clean_text)
            .filter(|title| !title.is_empty())
        else {
            continue;
        };
        let author = text_after(row, "class=\"workshopItemAuthorName\"", "<")
            .map(clean_text)
            .unwrap_or_default();
        let image_url = attr_after(row, "class=\"workshopItemPreviewImage\" src=\"")
            .map(decode_entities)
            .unwrap_or_default();
        seen.push(digits.clone());
        guides.push(StoreGuide {
            title,
            url: format!("https://steamcommunity.com/sharedfiles/filedetails/?id={digits}"),
            author,
            image_url,
        });
        if guides.len() >= 6 {
            break;
        }
    }
    guides
}

/// Load the most popular Steam Community guides of a game.
pub async fn fetch_guides(app_id: u32) -> Result<Vec<StoreGuide>, String> {
    let body = get_text(
        &format!("https://steamcommunity.com/app/{app_id}/guides/"),
        &[
            ("browsefilter", "trend"),
            ("p", "1"),
            ("numperpage", "6"),
            ("requiredtags[]", "-1"),
            ("l", "english"),
        ],
    )
    .await?;
    Ok(parse_guides(&body))
}

// -- featured categories --------------------------------------------------

#[derive(Debug, Deserialize)]
struct RawFeatured {
    #[serde(default)]
    specials: Option<RawCategory>,
    #[serde(default)]
    top_sellers: Option<RawCategory>,
    #[serde(default)]
    new_releases: Option<RawCategory>,
    #[serde(default)]
    coming_soon: Option<RawCategory>,
}

#[derive(Debug, Deserialize)]
struct RawCategory {
    #[serde(default)]
    items: Vec<RawFeaturedItem>,
}

#[derive(Debug, Deserialize)]
struct RawFeaturedItem {
    #[serde(default)]
    id: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    header_image: String,
    #[serde(default)]
    large_capsule_image: String,
    #[serde(default)]
    small_capsule_image: String,
    #[serde(default)]
    discount_percent: u32,
    #[serde(default)]
    original_price: Option<u32>,
    #[serde(default)]
    final_price: Option<u32>,
    #[serde(default)]
    currency: Option<String>,
}

impl RawFeaturedItem {
    fn listing(self) -> Option<StoreListing> {
        if self.id == 0 || self.name.trim().is_empty() {
            return None;
        }
        let image_url = if !self.header_image.is_empty() {
            self.header_image
        } else if !self.large_capsule_image.is_empty() {
            self.large_capsule_image
        } else {
            self.small_capsule_image
        };
        let price = self.final_price.map(|final_price| {
            let initial = self.original_price.unwrap_or(final_price);
            let discount = if final_price == 0 { 0 } else { self.discount_percent };
            price_from_parts(self.currency.as_deref().unwrap_or("EUR"), initial, final_price, discount)
        });
        Some(StoreListing {
            app_id: self.id,
            name: self.name.trim().to_string(),
            image_url,
            price,
        })
    }
}

fn category_items(category: Option<RawCategory>) -> Vec<StoreListing> {
    category
        .map(|category| category.items.into_iter().filter_map(RawFeaturedItem::listing).collect())
        .unwrap_or_default()
}

pub fn parse_featured(body: &str) -> Result<StoreFeatured, String> {
    let raw: RawFeatured =
        serde_json::from_str(body).map_err(|_| "Steam sent an unexpected Store home answer.".to_string())?;
    Ok(StoreFeatured {
        specials: category_items(raw.specials),
        top_sellers: category_items(raw.top_sellers),
        new_releases: category_items(raw.new_releases),
        coming_soon: category_items(raw.coming_soon),
    })
}

/// Load the featured Store categories (specials, top sellers, new releases, coming soon).
pub async fn fetch_featured() -> Result<StoreFeatured, String> {
    let body = get_text(&format!("{STORE}/api/featuredcategories/"), &[("cc", "BE"), ("l", "english")]).await?;
    parse_featured(&body)
}

// -- app details ----------------------------------------------------------

#[derive(Debug, Deserialize)]
struct RawDetailsEnvelope {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    data: Option<RawDetails>,
}

#[derive(Debug, Deserialize, Default)]
struct RawDetails {
    #[serde(default)]
    steam_appid: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    is_free: bool,
    #[serde(default)]
    short_description: String,
    #[serde(default)]
    detailed_description: String,
    #[serde(default)]
    about_the_game: String,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    publishers: Vec<String>,
    #[serde(default)]
    header_image: String,
    #[serde(default)]
    background_raw: String,
    #[serde(default)]
    background: String,
    #[serde(default)]
    screenshots: Vec<RawScreenshot>,
    #[serde(default)]
    movies: Vec<RawMovie>,
    #[serde(default)]
    platforms: RawPlatforms,
    #[serde(default)]
    pc_requirements: Option<Value>,
    #[serde(default)]
    price_overview: Option<RawPriceOverview>,
    #[serde(default)]
    dlc: Vec<u32>,
    #[serde(default)]
    release_date: Option<RawReleaseDate>,
    #[serde(default)]
    genres: Vec<RawGenre>,
}

#[derive(Debug, Deserialize, Default)]
struct RawPlatforms {
    #[serde(default)]
    windows: bool,
    #[serde(default)]
    mac: bool,
    #[serde(default)]
    linux: bool,
}

#[derive(Debug, Deserialize, Default)]
struct RawScreenshot {
    #[serde(default)]
    path_thumbnail: String,
    #[serde(default)]
    path_full: String,
}

#[derive(Debug, Deserialize, Default)]
struct RawMovie {
    #[serde(default)]
    name: String,
    #[serde(default)]
    thumbnail: String,
    #[serde(default)]
    mp4: Option<RawMovieFormat>,
    #[serde(default)]
    webm: Option<RawMovieFormat>,
}

#[derive(Debug, Deserialize, Default)]
struct RawMovieFormat {
    #[serde(default)]
    max: String,
    #[serde(default, rename = "480")]
    low: String,
}

impl RawMovieFormat {
    fn best(&self) -> &str {
        if !self.max.trim().is_empty() {
            &self.max
        } else {
            &self.low
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct RawPriceOverview {
    #[serde(default)]
    currency: String,
    #[serde(default)]
    initial: u32,
    #[serde(rename = "final", default)]
    final_price: u32,
    #[serde(default)]
    discount_percent: u32,
}

#[derive(Debug, Deserialize, Default)]
struct RawReleaseDate {
    #[serde(default)]
    coming_soon: bool,
    #[serde(default)]
    date: String,
}

#[derive(Debug, Deserialize, Default)]
struct RawGenre {
    #[serde(default)]
    description: String,
}

fn requirement(value: &Option<Value>, key: &str) -> String {
    let text = value
        .as_ref()
        .and_then(|value| value.get(key))
        .and_then(|value| value.as_str())
        .map(clean_text)
        .unwrap_or_default();
    strip_requirement_heading(&text, key)
}

/// The game page shows its own "Minimum" and "Recommended" headings, so drop
/// the same heading when Steam's HTML starts with it.
fn strip_requirement_heading(text: &str, key: &str) -> String {
    let heading = match key {
        "minimum" => "minimum",
        "recommended" => "recommended",
        _ => return text.to_string(),
    };
    let mut lines = text.lines().skip_while(|line| {
        let trimmed = line.trim();
        trimmed.is_empty() || trimmed.trim_end_matches(':').eq_ignore_ascii_case(heading)
    });
    let mut out = lines.next().map(str::to_string).unwrap_or_default();
    for line in lines {
        out.push('\n');
        out.push_str(line);
    }
    out
}

fn details_from_raw(app_id: u32, raw: RawDetails) -> StoreGameDetails {
    // The wide background image gives a sharp game page header. The small
    // header image (460 x 215) is only the fallback.
    let hero_image = if !raw.background_raw.trim().is_empty() {
        raw.background_raw.clone()
    } else if !raw.background.trim().is_empty() {
        raw.background.clone()
    } else {
        raw.header_image.clone()
    };
    let description_raw = if !raw.detailed_description.trim().is_empty() {
        raw.detailed_description
    } else {
        raw.about_the_game
    };
    let price = raw.price_overview.map(|price| {
        // Use our own money format ("€ 9,69") for a consistent look in the app.
        price_from_parts(&price.currency, price.initial, price.final_price, price.discount_percent)
    });
    let release_date = raw.release_date.unwrap_or_default();
    let screenshots = raw
        .screenshots
        .into_iter()
        .filter(|shot| !shot.path_full.is_empty())
        .map(|shot| StoreScreenshot {
            thumbnail: if shot.path_thumbnail.is_empty() { shot.path_full.clone() } else { shot.path_thumbnail },
            full: shot.path_full,
        })
        .collect();
    // Trailers come first in the media bar. Steam no longer sends mp4/webm
    // for every trailer; when there is no playable file, the app opens the
    // Store page in the browser instead.
    let movies = raw
        .movies
        .into_iter()
        .filter(|movie| !movie.thumbnail.trim().is_empty())
        .map(|movie| {
            let video_url = movie
                .mp4
                .as_ref()
                .map(RawMovieFormat::best)
                .filter(|url| !url.trim().is_empty())
                .or_else(|| movie.webm.as_ref().map(RawMovieFormat::best).filter(|url| !url.trim().is_empty()))
                .unwrap_or_default()
                .to_string();
            StoreMovie {
                name: movie.name.trim().to_string(),
                thumbnail: movie.thumbnail,
                video_url,
            }
        })
        .collect();
    StoreGameDetails {
        app_id: if raw.steam_appid > 0 { raw.steam_appid } else { app_id },
        name: raw.name.trim().to_string(),
        is_free: raw.is_free,
        short_description: clean_text(&raw.short_description),
        description: clean_text(&description_raw),
        developers: raw.developers.into_iter().map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect(),
        publishers: raw.publishers.into_iter().map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect(),
        header_image: raw.header_image,
        hero_image,
        screenshots,
        movies,
        platforms: StorePlatforms {
            windows: raw.platforms.windows,
            mac: raw.platforms.mac,
            linux: raw.platforms.linux,
        },
        requirements_minimum: requirement(&raw.pc_requirements, "minimum"),
        requirements_recommended: requirement(&raw.pc_requirements, "recommended"),
        price,
        dlc: raw.dlc.into_iter().filter(|id| *id > 0).collect(),
        release_date: release_date.date,
        coming_soon: release_date.coming_soon,
        genres: raw
            .genres
            .into_iter()
            .map(|genre| genre.description.trim().to_string())
            .filter(|genre| !genre.is_empty())
            .collect(),
    }
}

/// Parse an `appdetails` answer for one app.
pub fn parse_details(app_id: u32, body: &str) -> Result<StoreGameDetails, String> {
    let mut map: HashMap<String, RawDetailsEnvelope> =
        serde_json::from_str(body).map_err(|_| "Steam sent an unexpected game page answer.".to_string())?;
    let envelope = map
        .remove(&app_id.to_string())
        .ok_or_else(|| "Steam has no Store page for this app.".to_string())?;
    if !envelope.success {
        return Err("Steam has no Store page for this app.".to_string());
    }
    let raw = envelope.data.ok_or_else(|| "Steam has no Store page for this app.".to_string())?;
    if raw.name.trim().is_empty() {
        return Err("Steam has no Store page for this app.".to_string());
    }
    Ok(details_from_raw(app_id, raw))
}

/// Load the detailed native Store page of one app (English, Belgium region).
pub async fn fetch_details(app_id: u32) -> Result<StoreGameDetails, String> {
    let body = get_text(
        &format!("{STORE}/api/appdetails"),
        &[("appids", &app_id.to_string()), ("cc", "BE"), ("l", "english")],
    )
    .await?;
    parse_details(app_id, &body)
}

/// Load the basic Store page of one app (name, header image, price) for a
/// wishlist card. `Ok(None)` means Steam has no Store page for this app.
async fn fetch_listing(app_id: u32) -> Result<Option<StoreListing>, String> {
    let body = get_text(
        &format!("{STORE}/api/appdetails"),
        &[
            ("appids", &app_id.to_string()),
            ("filters", "basic,price_overview"),
            ("cc", "BE"),
            ("l", "english"),
        ],
    )
    .await?;
    Ok(parse_details(app_id, &body).ok().map(|details| details.listing()))
}

/// How many app requests run at the same time for wishlist cards.
const LISTING_CONCURRENCY: usize = 6;

/// Load cards (name, image, price) for a list of apps, in the order given.
///
/// Steam answers an `appdetails` request with more than one app id with
/// HTTP 400, so every app gets its own request. A few requests run at the
/// same time. An app without a Store page is skipped; the other cards stay.
pub async fn fetch_listings(app_ids: &[u32]) -> Result<Vec<StoreListing>, String> {
    if app_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut slots: Vec<Option<StoreListing>> = vec![None; app_ids.len()];
    let mut first_error: Option<String> = None;
    let mut answered = false;
    for (chunk_index, chunk) in app_ids.chunks(LISTING_CONCURRENCY).enumerate() {
        let mut set = tokio::task::JoinSet::new();
        for (offset, &app_id) in chunk.iter().enumerate() {
            set.spawn(async move { (offset, fetch_listing(app_id).await) });
        }
        while let Some(joined) = set.join_next().await {
            let Ok((offset, result)) = joined else {
                continue;
            };
            let index = chunk_index * LISTING_CONCURRENCY + offset;
            match result {
                Ok(listing) => {
                    answered = true;
                    slots[index] = listing;
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
    }
    if !answered {
        return Err(first_error.unwrap_or_else(|| "Steam did not send the wishlist games.".to_string()));
    }
    Ok(slots.into_iter().flatten().collect())
}

// -- news -----------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct RawNewsEnvelope {
    #[serde(default)]
    appnews: Option<RawNews>,
}

#[derive(Debug, Deserialize)]
struct RawNews {
    #[serde(default)]
    newsitems: Vec<RawNewsItem>,
}

#[derive(Debug, Deserialize)]
struct RawNewsItem {
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    date: u64,
    #[serde(default)]
    contents: String,
}

pub fn parse_news(body: &str) -> Result<Vec<StoreNewsItem>, String> {
    let raw: RawNewsEnvelope =
        serde_json::from_str(body).map_err(|_| "Steam sent unexpected news.".to_string())?;
    let news = raw.appnews.ok_or_else(|| "Steam sent unexpected news.".to_string())?;
    Ok(news
        .newsitems
        .into_iter()
        .filter(|item| !item.title.trim().is_empty())
        .map(|item| StoreNewsItem {
            title: clean_text(&item.title),
            url: item.url,
            author: item.author.unwrap_or_default(),
            date_unix: item.date,
            contents: clean_text(&item.contents),
        })
        .collect())
}

/// Load the latest 5 news and patch-notes posts of a game.
pub async fn fetch_news(app_id: u32) -> Result<Vec<StoreNewsItem>, String> {
    let appid = app_id.to_string();
    let body = get_text(NEWS, &[("appid", appid.as_str()), ("count", "5")]).await?;
    parse_news(&body)
}

// -- reviews --------------------------------------------------------------

/// The current Steam Web API method for user reviews. The old
/// `store.steampowered.com/appreviews/<appid>?json=1` route now redirects
/// to the store home page, so it only returns HTML.
const REVIEWS: &str = "https://api.steampowered.com/IUserReviewsService/GetAppReviews/v1/";

#[derive(Debug, Deserialize)]
struct RawReviewsEnvelope {
    #[serde(default)]
    response: Option<RawReviewsResponse>,
}

#[derive(Debug, Deserialize, Default)]
struct RawReviewsResponse {
    #[serde(default)]
    query_summary: Option<RawSummary>,
    #[serde(default)]
    reviews: Vec<RawReview>,
}

#[derive(Debug, Deserialize, Default)]
struct RawSummary {
    #[serde(default)]
    review_score: u32,
    #[serde(default)]
    review_score_desc: String,
    #[serde(default)]
    total_positive: u32,
    #[serde(default)]
    total_negative: u32,
    #[serde(default)]
    total_reviews: u32,
}

#[derive(Debug, Deserialize, Default)]
struct RawReviewAuthor {
    #[serde(default)]
    playtime_forever: u32,
}

#[derive(Debug, Deserialize, Default)]
struct RawReview {
    #[serde(default)]
    voted_up: bool,
    #[serde(default)]
    review: String,
    #[serde(default)]
    timestamp_created: u64,
    #[serde(default)]
    author: RawReviewAuthor,
    #[serde(default)]
    votes_up: u32,
    #[serde(default)]
    votes_down: u32,
}

pub fn parse_reviews(body: &str) -> Result<StoreReviews, String> {
    let envelope: RawReviewsEnvelope =
        serde_json::from_str(body).map_err(|_| "Steam sent unexpected reviews.".to_string())?;
    let raw = envelope
        .response
        .ok_or_else(|| "Steam sent unexpected reviews.".to_string())?;
    if raw.query_summary.is_none() && raw.reviews.is_empty() {
        return Err("This game has no reviews yet.".to_string());
    }
    let summary = raw.query_summary.map(|summary| StoreReviewSummary {
        score_desc: summary.review_score_desc,
        total_positive: summary.total_positive,
        total_negative: summary.total_negative,
        total_reviews: summary.total_reviews,
        review_score: summary.review_score,
    });
    let reviews = raw
        .reviews
        .into_iter()
        .map(|review| StoreReview {
            recommended: review.voted_up,
            playtime_minutes: review.author.playtime_forever,
            text: clean_text(&review.review),
            timestamp: review.timestamp_created,
            votes_up: review.votes_up,
            votes_down: review.votes_down,
        })
        .collect();
    Ok(StoreReviews { summary, reviews })
}

/// Load the review score and the top 10 reviews of a game.
pub async fn fetch_reviews(app_id: u32) -> Result<StoreReviews, String> {
    // All filters go in one JSON object in `input_json`. The values are
    // enums now: filter 0 = helpful, review_type 0 = all, purchase_type
    // 1 = all purchases. `cursor = "*"` asks for the first page.
    let input = serde_json::json!({
        "appid": app_id,
        "filter": 0,
        "languages": ["english"],
        "review_type": 0,
        "purchase_type": 1,
        "num_per_page": 10,
        "cursor": "*",
        "get_query_summary": true,
    });
    let input_text = input.to_string();
    let body = get_text(REVIEWS, &[("input_json", input_text.as_str())]).await?;
    parse_reviews(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_page_rows_and_paging() {
        let body = r#"{"success":1,"total_count":30,"start":10,"results_html":"<a href=\"https://store.steampowered.com/app/620/Portal_2/?snr=1\" data-ds-appid=\"620\" class=\"search_result_row ds_collapse_flag \"><div class=\"search_capsule\"><img src=\"https://cdn.example/p2.jpg?t=1&amp;x=2\" ></div><div class=\"responsive_search_name_combined\"><div class=\"search_name ellipsis\"><span class=\"title\">Portal 2 &amp; Co</span></div><div class=\"search_price_discount_combined\" data-price-final=\"193\"><div class=\"discount_block search_discount_block\" data-price-final=\"193\" data-discount=\"80\"><div class=\"discount_prices\"><div class=\"discount_original_price\">9,69€</div><div class=\"discount_final_price\">1,93€</div></div></div></div></div></a><a href=\"https://store.steampowered.com/bundle/42/x/\" data-ds-bundleid=\"42\" class=\"search_result_row\"><span class=\"title\">Portal Bundle</span></a><a href=\"https://store.steampowered.com/app/440/Team_Fortress_2/\" data-ds-appid=\"440\" class=\"search_result_row\"><div class=\"search_capsule\"><img src=\"https://cdn.example/tf2.jpg\" ></div><span class=\"title\">Team Fortress 2</span><div class=\"search_price_discount_combined\" data-price-final=\"0\"><div class=\"discount_block no_discount\"><div class=\"discount_prices\"><div class=\"discount_final_price free\">Free</div></div></div></div></a>"}"#;
        let page = parse_search_page(body).unwrap();
        assert_eq!(page.total, 30);
        assert_eq!(page.next_start, 13);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].app_id, 620);
        assert_eq!(page.items[0].name, "Portal 2 & Co");
        assert_eq!(page.items[0].image_url, "https://cdn.example/p2.jpg?t=1&x=2");
        let price = page.items[0].price.as_ref().unwrap();
        assert_eq!(price.discount_percent, 80);
        assert_eq!(price.final_price, 193);
        assert_eq!(price.initial_formatted, "9,69€");
        assert_eq!(price.final_formatted, "1,93€");
        assert!(page.items[1].is_free());
    }

    #[test]
    fn browse_params_follow_the_chosen_filter() {
        let genre = browse_params(&StoreBrowseBy::genre("Strategy"), 0, 50);
        assert!(genre.contains(&("genre", "Strategy".to_string())));
        let tag = browse_params(&StoreBrowseBy::tag(492, "Indie"), 50, 50);
        assert!(tag.contains(&("tags", "492".to_string())));
        let category = browse_params(&StoreBrowseBy::category(9, "Co-op"), 0, 50);
        assert!(category.contains(&("category2", "9".to_string())));
        assert!(category.contains(&("start", "0".to_string())));
    }

    #[test]
    fn more_like_ids_skip_the_game_itself_and_duplicates() {
        let body = r#"<div data-ds-appid="620"></div><div data-ds-appid="400"></div><div data-ds-appid="400"></div><div data-ds-appid="2001120"></div>"#;
        assert_eq!(parse_more_like_ids(620, body), vec![400, 2001120]);
    }

    #[test]
    fn guides_come_from_the_community_cards() {
        let body = r#"<a class="workshopItemCollection" href="x" data-appid="620" data-publishedfileid="111"><img class="workshopItemPreviewImage" src="https://cdn.example/g1.jpg?imw=200&amp;x=1"><div class="workshopItemTitle">
            First &amp; Best Guide        </div><div class="workshopItemAuthorLine">by&nbsp;<span class="workshopItemAuthorName">Alice</span></div></a><script>SharedFileBindMouseHover()</script><a class="workshopItemCollection" href="x" data-appid="620" data-publishedfileid="222"><img class="workshopItemPreviewImage" src="https://cdn.example/g2.jpg"><div class="workshopItemTitle">Second</div><span class="workshopItemAuthorName">Bob</span></a>"#;
        let guides = parse_guides(body);
        assert_eq!(guides.len(), 2);
        assert_eq!(guides[0].title, "First & Best Guide");
        assert_eq!(guides[0].author, "Alice");
        assert_eq!(guides[0].image_url, "https://cdn.example/g1.jpg?imw=200&x=1");
        assert_eq!(guides[0].url, "https://steamcommunity.com/sharedfiles/filedetails/?id=111");
        assert_eq!(guides[1].title, "Second");
    }

    #[test]
    fn parses_search_page_without_more_results() {
        let body = r#"{"success":1,"total_count":2,"start":0,"results_html":""}"#;
        let page = parse_search_page(body).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.next_start, 2);
        assert!(page.items.is_empty());
    }

    #[test]
    fn parses_featured_categories() {
        let body = r#"{"specials":{"items":[
            {"id":1086940,"name":"Baldur's Gate 3","discounted":true,"discount_percent":35,
             "original_price":5999,"final_price":3899,"currency":"EUR",
             "header_image":"https://cdn.example/bg3.jpg","large_capsule_image":"","small_capsule_image":""}
        ]},"top_sellers":{"items":[]}}"#;
        let featured = parse_featured(body).unwrap();
        assert_eq!(featured.specials.len(), 1);
        assert_eq!(featured.specials[0].price.as_ref().unwrap().final_price, 3899);
        assert_eq!(featured.specials[0].image_url, "https://cdn.example/bg3.jpg");
        assert!(featured.top_sellers.is_empty());
    }

    #[test]
    fn parses_app_details() {
        let body = r#"{"620":{"success":true,"data":{
            "type":"game","name":"Portal 2","steam_appid":620,"is_free":false,
            "short_description":"A &quot;test&quot;.","detailed_description":"<strong>Hello</strong><br>World &amp; more",
            "developers":["Valve"],"publishers":["Valve"],"header_image":"https://cdn.example/header.jpg",
            "background_raw":"https://cdn.example/hero.jpg",
            "screenshots":[{"id":0,"path_thumbnail":"https://cdn.example/thumb.jpg","path_full":"https://cdn.example/full.jpg"}],
            "movies":[{"name":"Trailer","thumbnail":"https://cdn.example/movie.jpg","mp4":{"480":"https://cdn.example/movie.mp4"}},{"name":"Stream only","thumbnail":"https://cdn.example/stream.jpg"}],
            "platforms":{"windows":true,"mac":false,"linux":true},
            "pc_requirements":{"minimum":"<strong>Minimum:</strong><br><ul><li>OS: Windows 7</li><li>Memory: 2 GB</li></ul>"},
            "price_overview":{"currency":"EUR","initial":969,"final":193,"discount_percent":80,"initial_formatted":"9,69€","final_formatted":"1,93€"},
            "dlc":[323180],"release_date":{"coming_soon":false,"date":"18 Apr, 2011"},
            "genres":[{"id":"1","description":"Action"}]
        }}}"#;
        let details = parse_details(620, body).unwrap();
        assert_eq!(details.name, "Portal 2");
        assert_eq!(details.short_description, "A \"test\".");
        assert_eq!(details.description, "Hello\nWorld & more");
        assert_eq!(details.price.as_ref().unwrap().final_formatted, "€ 1,93");
        assert_eq!(details.hero_image, "https://cdn.example/hero.jpg");
        assert_eq!(details.movies.len(), 2);
        assert_eq!(details.movies[0].name, "Trailer");
        assert_eq!(details.movies[0].video_url, "https://cdn.example/movie.mp4");
        assert_eq!(details.movies[1].video_url, "");
        assert_eq!(details.dlc, vec![323180]);
        assert!(details.platforms.linux);
        // The game page adds its own "Minimum" heading.
        assert_eq!(details.requirements_minimum, "• OS: Windows 7\n• Memory: 2 GB");
    }

    #[test]
    fn parses_news_with_clean_text() {
        let body = r#"{"appnews":{"appid":620,"newsitems":[
            {"gid":"1","title":"Patch [b]notes[/b]","url":"https://example.com/news","author":"Valve","date":1700000000,
             "contents":"<img src=\"x\"/><br>Fixed [url=https://example.com]this[/url] &amp; that"}
        ]}}"#;
        let news = parse_news(body).unwrap();
        assert_eq!(news.len(), 1);
        assert_eq!(news[0].title, "Patch notes");
        assert_eq!(news[0].contents, "Fixed this & that");
        assert_eq!(news[0].date_unix, 1700000000);
    }

    #[test]
    fn parses_reviews() {
        // Shape of IUserReviewsService/GetAppReviews: the answer is wrapped
        // in `response` and playtime is inside `author` now.
        let body = r#"{"response":{"query_summary":{"num_reviews":10,"review_score":9,"review_score_desc":"Overwhelmingly Positive",
            "total_positive":900,"total_negative":100,"total_reviews":1000},
            "reviews":[{"voted_up":true,"review":"[b]Great[/b] game","timestamp_created":1700000000,
            "author":{"steamid":"76561198000000000","playtime_forever":120},"votes_up":5,"weighted_vote_score":0.5}],
            "cursor":"abc","total_matching":1000}}"#;
        let reviews = parse_reviews(body).unwrap();
        let summary = reviews.summary.unwrap();
        assert_eq!(summary.score_desc, "Overwhelmingly Positive");
        assert_eq!(summary.positive_percent(), 90);
        assert_eq!(reviews.reviews[0].text, "Great game");
        assert!(reviews.reviews[0].recommended);
        assert_eq!(reviews.reviews[0].playtime_minutes, 120);
        assert_eq!(reviews.reviews[0].votes_up, 5);
        assert_eq!(reviews.reviews[0].votes_down, 0);
    }

    #[test]
    fn reviews_without_summary_or_reviews_are_empty() {
        let body = r#"{"response":{"cursor":"abc","total_matching":0}}"#;
        assert_eq!(parse_reviews(body).unwrap_err(), "This game has no reviews yet.");
        // The old store page HTML is not a valid answer.
        assert_eq!(parse_reviews("<html></html>").unwrap_err(), "Steam sent unexpected reviews.");
    }
}
