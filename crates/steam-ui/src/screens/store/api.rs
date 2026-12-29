use steam_backend::Command;

use crate::data::model::StoreBrowseBy;

use super::*;

pub fn page_url(app_id: u32) -> String {
    format!("https://store.steampowered.com/app/{app_id}/")
}

impl State {

    pub fn ensure_loaded(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        if self.featured.is_none() && !self.featured_loading && self.featured_error.is_none() {
            self.featured_loading = true;
            commands.push(Command::StoreFeatured);
        }
        if !self.wishlist_loaded && !self.wishlist_loading {
            self.wishlist_loading = true;
            commands.push(Command::StoreWishlistLoad);
        }
        commands
    }

    pub fn reset_for_region(&mut self) -> Vec<Command> {
        let view = self.view;
        let detail_app = self.detail_app;
        let wishlist_only = self.wishlist_only;
        let submitted_query = self.submitted_query.clone();
        let browse_filter = self.browse_filter.clone();
        let refresh_wishlist = self.wishlist_loaded || self.wishlist_loading || wishlist_only;
        if refresh_wishlist {
            self.wishlist_cards.clear();
            self.wishlist_next_start = 0;
            self.wishlist_pending = None;
            self.wishlist_cards_loading = false;
            self.wishlist_loaded = false;
            self.wishlist_loading = true;
            self.wishlist_error = None;
        }
        let wishlist_command = refresh_wishlist.then_some(Command::StoreWishlistLoad);
        if view == View::Detail {
            if let Some(app_id) = detail_app {
                let mut commands = self.open_game(app_id);
                commands.extend(wishlist_command);
                return commands;
            }
        }
        self.featured = None;
        self.featured_loading = false;
        self.featured_error = None;
        self.search_result = None;
        self.search_error = None;
        self.search_loading = false;
        self.search_more_loading = false;
        self.search_next_start = 0;
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = false;
        self.browse_more_loading = false;
        self.browse_next_start = 0;
        self.detail = None;
        self.detail_loading = false;
        self.detail_error = None;
        self.dlc_cards.clear();
        self.news.clear();
        self.news_loading = false;
        self.news_error = None;
        self.reviews = None;
        self.reviews_loading = false;
        self.reviews_error = None;
        self.more_like.clear();
        self.more_like_loading = false;
        self.more_like_error = None;
        self.guides.clear();
        self.guides_loading = false;
        self.guides_error = None;
        let mut commands: Vec<Command> = wishlist_command.into_iter().collect();
        if wishlist_only {
            return commands;
        }
        if let Some(query) = submitted_query {
            self.search_loading = true;
            commands.push(Command::StoreSearch { query });
            return commands;
        }
        if let Some(filter) = browse_filter {
            self.browse_loading = true;
            commands.push(Command::StoreBrowse { filter, start: 0 });
            return commands;
        }
        self.featured_loading = true;
        commands.push(Command::StoreFeatured);
        commands
    }

    pub fn search_changed(&mut self, value: String) {
        self.search = value;
    }

    pub fn clear_search(&mut self) {
        self.search.clear();
        self.submitted_query = None;
        self.search_result = None;
        self.search_error = None;
        self.search_next_start = 0;
        self.search_more_loading = false;
        self.search_loading = false;
        self.browse_filter = None;
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = false;
        self.view = View::Browse;
    }

    pub fn begin_search(&mut self) -> Option<Command> {
        let query = self.search.trim().to_string();
        if query.is_empty() {
            self.clear_search();
            return None;
        }
        self.submitted_query = Some(query.clone());
        self.search_loading = true;
        self.search_error = None;
        self.search_result = None;
        self.search_next_start = 0;
        self.search_more_loading = false;

        self.browse_filter = None;
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = false;
        self.browse_more_loading = false;
        self.wishlist_only = false;
        self.view = View::Browse;
        Some(Command::StoreSearch { query })
    }

    pub fn show_more_search(&mut self) -> Option<Command> {
        let query = self.submitted_query.clone()?;
        if self.search_loading || self.search_more_loading {
            return None;
        }
        let result = self.search_result.as_ref()?;
        if self.search_next_start >= result.total as usize {
            return None;
        }
        let start = self.search_next_start;
        self.search_more_loading = true;
        Some(Command::StoreSearchMore { query, start })
    }

    pub fn open_browse(&mut self) {
        self.view = View::Browse;
        self.wishlist_only = false;
        self.submitted_query = None;

        self.search_result = None;
        self.search_error = None;
        self.search_loading = false;
        self.search_more_loading = false;
        self.search_next_start = 0;
        self.browse_filter = None;
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = false;
        self.browse_more_loading = false;
    }

    pub fn select_browse_filter(&mut self, filter: StoreBrowseBy) -> Option<Command> {
        self.view = View::Browse;
        self.wishlist_only = false;
        self.submitted_query = None;
        self.search.clear();
        self.browse_filter = Some(filter.clone());
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = true;
        self.browse_next_start = 0;
        self.browse_more_loading = false;
        Some(Command::StoreBrowse { filter, start: 0 })
    }

    pub fn show_more_browse(&mut self) -> Option<Command> {
        let filter = self.browse_filter.clone()?;
        if self.browse_loading || self.browse_more_loading {
            return None;
        }
        let result = self.browse_result.as_ref()?;
        if self.browse_next_start >= result.total as usize {
            return None;
        }
        let start = self.browse_next_start;
        self.browse_more_loading = true;
        Some(Command::StoreBrowse { filter, start })
    }

    pub fn retry_browse(&mut self) -> Option<Command> {
        let filter = self.browse_filter.clone()?;
        self.browse_loading = true;
        self.browse_error = None;
        self.browse_result = None;
        self.browse_next_start = 0;
        Some(Command::StoreBrowse { filter, start: 0 })
    }

    pub fn open_wishlist(&mut self) -> Vec<Command> {
        self.view = View::Browse;
        self.wishlist_only = true;
        self.submitted_query = None;

        self.search_result = None;
        self.search_error = None;
        self.search_loading = false;
        self.search_more_loading = false;
        self.search_next_start = 0;

        self.browse_filter = None;
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = false;
        self.browse_more_loading = false;
        let mut commands = Vec::new();
        if !self.wishlist_loaded && !self.wishlist_loading {
            self.wishlist_loading = true;
            self.wishlist_error = None;
            commands.push(Command::StoreWishlistLoad);
        }
        commands
    }

    pub fn open_game(&mut self, app_id: u32) -> Vec<Command> {
        self.view = View::Detail;
        self.detail_app = Some(app_id);
        self.detail = None;
        self.detail_loading = true;
        self.detail_error = None;
        self.media = 0;
        self.dlc_cards.clear();
        self.news.clear();
        self.news_loading = true;
        self.news_error = None;
        self.reviews = None;
        self.reviews_loading = true;
        self.reviews_error = None;
        self.more_like.clear();
        self.more_like_loading = true;
        self.more_like_error = None;
        self.guides.clear();
        self.guides_loading = true;
        self.guides_error = None;
        self.activate_open = false;
        vec![
            Command::StoreDetails { app_id },
            Command::StoreNews { app_id },
            Command::StoreReviews { app_id },
            Command::StoreMoreLike { app_id },
            Command::StoreGuides { app_id },
        ]
    }

    pub fn retry_detail(&mut self) -> Vec<Command> {
        let Some(app_id) = self.detail_app else {
            return Vec::new();
        };
        let mut commands = vec![
            Command::StoreDetails { app_id },
            Command::StoreNews { app_id },
            Command::StoreReviews { app_id },
        ];
        self.detail_loading = true;
        self.detail_error = None;
        self.news_loading = true;
        self.news_error = None;
        self.reviews_loading = true;
        self.reviews_error = None;

        if self.more_like_error.is_some() {
            self.more_like_loading = true;
            self.more_like_error = None;
            commands.push(Command::StoreMoreLike { app_id });
        }
        if self.guides_error.is_some() {
            self.guides_loading = true;
            self.guides_error = None;
            commands.push(Command::StoreGuides { app_id });
        }
        commands
    }

    pub fn back(&mut self) {
        self.view = View::Browse;
        self.detail_app = None;
        self.media = 0;
    }

    pub fn toggle_wishlist(&mut self, app_id: u32) -> Option<Command> {
        if self.wishlist_busy == Some(app_id) {
            return None;
        }
        self.wishlist_busy = Some(app_id);
        if self.wishlist.contains(&app_id) {
            Some(Command::StoreWishlistRemove { app_id })
        } else {
            Some(Command::StoreWishlistAdd { app_id })
        }
    }

    pub fn claim_free(&mut self, app_id: u32) -> Option<Command> {
        if self.claiming.is_some() {
            return None;
        }
        self.claiming = Some(app_id);
        Some(Command::StoreClaimFree { app_id })
    }

    pub fn activate_open(&mut self) {
        self.activate_open = true;
        self.activate_key.clear();
        self.activate_busy = false;
        self.activate_feedback = None;
    }

    pub fn activate_close(&mut self) {
        self.activate_open = false;
        self.activate_key.clear();
        self.activate_busy = false;
        self.activate_feedback = None;
    }

    pub fn activate_input(&mut self, value: String) {
        self.activate_key = value;
        if self.activate_feedback.is_some() && !self.activate_busy {
            self.activate_feedback = None;
        }
    }

    pub fn activate_submit(&mut self) -> Option<Command> {
        let key = self.activate_key.trim().to_string();
        if key.is_empty() || self.activate_busy {
            return None;
        }
        self.activate_busy = true;
        self.activate_feedback = None;
        Some(Command::StoreRegisterKey { key })
    }

    pub fn retry_featured(&mut self) -> Option<Command> {
        if self.featured_loading {
            return None;
        }
        self.featured_loading = true;
        self.featured_error = None;
        Some(Command::StoreFeatured)
    }

    pub fn retry_wishlist(&mut self) -> Option<Command> {
        if self.wishlist_loading {
            return None;
        }
        self.wishlist_loading = true;
        self.wishlist_error = None;
        Some(Command::StoreWishlistLoad)
    }

    pub fn show_more_wishlist(&mut self) -> Option<Command> {
        if self.wishlist_cards_loading || self.wishlist_next_start >= self.wishlist_order.len() {
            return None;
        }
        let start = self.wishlist_next_start;
        let end = (start + WISHLIST_PAGE).min(self.wishlist_order.len());
        let app_ids: Vec<u32> = self.wishlist_order[start..end].to_vec();
        if app_ids.is_empty() {
            return None;
        }
        self.wishlist_pending = Some((start, end));
        self.wishlist_cards_loading = true;
        Some(Command::StoreWishlistMore { app_ids })
    }
}
