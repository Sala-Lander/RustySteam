//! A small set of original, hand-drawn pictograms (24x24 viewBox, rounded
//! shapes - M3's "rounded" icon style) used throughout the UI.
//!
//! Each is rendered through [`icon`], which applies iced's `svg::Style.color`
//! filter so one monochrome vector can be tinted to whatever the current
//! theme/state calls for.

use iced::widget::{svg, Svg};
use iced::{Color, Length, Theme};

fn handle(bytes: &'static [u8]) -> svg::Handle {
    svg::Handle::from_memory(bytes)
}

/// Wrap a raw SVG icon so it renders at `size` and is tinted by `color`.
pub fn icon<'a>(bytes: &'static [u8], size: f32, color: impl Fn(&Theme) -> Color + 'a) -> Svg<'a, Theme> {
    svg(handle(bytes))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |theme, _status| svg::Style { color: Some(color(theme)) })
}

macro_rules! svg_icon {
    ($name:ident, $body:expr) => {
        #[allow(dead_code)]
        pub const $name: &[u8] = concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">"#,
            $body,
            "</svg>"
        )
        .as_bytes();
    };
}

// Title bar: thin 1.8 px strokes, same proportions as the reference. --------

svg_icon!(
    CLOSE,
    r#"<path d="M6 6l12 12M18 6 6 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#
);
svg_icon!(MINIMIZE, r#"<path d="M5 12h14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
svg_icon!(
    MAXIMIZE,
    r#"<rect x="5.5" y="5.5" width="13" height="13" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.8"/>"#
);
svg_icon!(
    RESTORE,
    r#"<rect x="4.5" y="8" width="11.5" height="11.5" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.8"/>
       <path d="M8 8V6a1.5 1.5 0 0 1 1.5-1.5H18A1.5 1.5 0 0 1 19.5 6v8.5A1.5 1.5 0 0 1 18 16h-2" fill="none" stroke="currentColor" stroke-width="1.8"/>"#
);

svg_icon!(
    ARROW_UP,
    r#"<path d="M6 14.5l6-6 6 6" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    ARROW_DOWN,
    r#"<path d="M6 9.5l6 6 6-6" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>"#
);

// Navigation rail -------------------------------------------------------------

svg_icon!(
    LIBRARY,
    r#"<rect x="3.5" y="5" width="4" height="15" rx="1.6"/>
       <rect x="10" y="3" width="4" height="17" rx="1.6"/>
       <rect x="16.5" y="7" width="4" height="13" rx="1.6"/>"#
);
svg_icon!(
    DOWNLOADS,
    r#"<path d="M12 3v11.5" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" fill="none"/>
       <path d="M7 11l5 5 5-5" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>
       <rect x="4" y="19" width="16" height="2.2" rx="1.1"/>"#
);
svg_icon!(
    GAMEPAD,
    r#"<rect x="2.5" y="8" width="19" height="10" rx="5" fill="none" stroke="currentColor" stroke-width="1.8"/>
       <path d="M7 10.8v4.4M4.8 13h4.4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>
       <circle cx="16" cy="11.5" r="1.1"/>
       <circle cx="18.5" cy="14" r="1.1"/>"#
);
svg_icon!(
    FRIENDS,
    r#"<circle cx="9" cy="8.5" r="3.2"/>
       <path d="M2.8 19.5c0-3.8 2.8-6 6.2-6s6.2 2.2 6.2 6z"/>
       <circle cx="17" cy="9.5" r="2.4" fill="none" stroke="currentColor" stroke-width="2"/>
       <path d="M15.5 14.2c2.9.2 5.2 2 5.2 5.3h-4.2" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#
);
svg_icon!(
    CLOUD,
    r#"<path d="M7.2 18.5h9.6a4 4 0 0 0 .7-7.9 5.6 5.6 0 0 0-10.8-1.2A4.6 4.6 0 0 0 7.2 18.5z" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linejoin="round"/>
       <path d="M12 15.5V9.5m0 0l-2.4 2.4M12 9.5l2.4 2.4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    SYNC,
    r#"<path d="M19.5 12a7.5 7.5 0 0 1-13 5.1M4.5 12a7.5 7.5 0 0 1 13-5.1" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/>
       <path d="M17.8 3.2v4h-4M6.2 20.8v-4h4" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    SEND,
    r#"<path d="M4 11.5L20 4l-6.5 16-2.9-6.6z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>
       <path d="M10.6 13.4L20 4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#
);
svg_icon!(
    STORE,
    r#"<path d="M5 8.5h14l-1.1 10.6a1.6 1.6 0 0 1-1.6 1.4H7.7a1.6 1.6 0 0 1-1.6-1.4z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>
       <path d="M8.5 8.5V7a3.5 3.5 0 0 1 7 0v1.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#
);
svg_icon!(
    HEART,
    r#"<path d="M12 20.2S4 15.3 4 9.4A4.3 4.3 0 0 1 12 7a4.3 4.3 0 0 1 8 2.4c0 5.9-8 10.8-8 10.8z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"#
);
svg_icon!(
    HEART_FILLED,
    r#"<path d="M12 20.2S4 15.3 4 9.4A4.3 4.3 0 0 1 12 7a4.3 4.3 0 0 1 8 2.4c0 5.9-8 10.8-8 10.8z"/>"#
);
svg_icon!(
    THUMB_UP,
    r#"<path d="M7 10.5v9H4.5v-9z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>
       <path d="M7 10.5l4-6.2a1.4 1.4 0 0 1 2.5 1.2l-1 4.2h5.2a1.8 1.8 0 0 1 1.7 2.3l-1.7 6.1a2 2 0 0 1-1.9 1.4H7z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"#
);
svg_icon!(
    THUMB_DOWN,
    r#"<path d="M7 13.5v-9H4.5v9z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>
       <path d="M7 13.5l4 6.2a1.4 1.4 0 0 0 2.5-1.2l-1-4.2h5.2a1.8 1.8 0 0 0 1.7-2.3L17.7 5.9A2 2 0 0 0 15.8 4.5H7z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"#
);
svg_icon!(
    WORKSHOP,
    r#"<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>
       <path d="M4.5 7.8L12 12l7.5-4.2M12 12v8.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"#
);
svg_icon!(
    SETTINGS,
    r#"<rect x="3.5" y="5.6" width="17" height="1.8" rx="0.9"/>
       <circle cx="15" cy="6.5" r="2.6"/>
       <rect x="3.5" y="11.1" width="17" height="1.8" rx="0.9"/>
       <circle cx="9" cy="12" r="2.6"/>
       <rect x="3.5" y="16.6" width="17" height="1.8" rx="0.9"/>
       <circle cx="16" cy="17.5" r="2.6"/>"#
);

// General ---------------------------------------------------------------------

svg_icon!(
    SEARCH,
    r#"<circle cx="10.5" cy="10.5" r="6" fill="none" stroke="currentColor" stroke-width="2.2"/>
       <path d="M15.2 15.2L20 20" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>"#
);
svg_icon!(PLAY, r#"<path d="M7 4.5v15l13-7.5z"/>"#);
svg_icon!(PLUS, r#"<path d="M12 5v14M5 12h14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
svg_icon!(
    USERS,
    r#"<circle cx="9" cy="8" r="3.2" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M3.5 19c.6-3 2.8-4.6 5.5-4.6s4.9 1.6 5.5 4.6M16 5.4a3 3 0 0 1 0 5.6M17.2 14.6c1.8.5 2.9 1.9 3.3 4.4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#
);
svg_icon!(
    QR,
    r#"<rect x="4" y="4" width="6" height="6" rx="1" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="14" y="4" width="6" height="6" rx="1" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="4" y="14" width="6" height="6" rx="1" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M14 14h2v2h-2zM18 14h2v2h-2zM14 18h2v2h-2zM18 18h2v2h-2z" fill="currentColor"/>"#
);
svg_icon!(
    CHECK,
    r#"<path d="M4.5 12.5l5 5 10-11" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    CHEVRON_RIGHT,
    r#"<path d="M9 5l7 7-7 7" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    LOGOUT,
    r#"<path d="M13 4H6.5A1.5 1.5 0 0 0 5 5.5v13A1.5 1.5 0 0 0 6.5 20H13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>
       <path d="M11 12h9m0 0l-3.5-3.5M20 12l-3.5 3.5" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    USER,
    r#"<circle cx="12" cy="8" r="3.6"/>
       <path d="M4.5 20c0-4.2 3.4-6.5 7.5-6.5s7.5 2.3 7.5 6.5"/>"#
);
svg_icon!(
    WARNING,
    r#"<path d="M12 3.5L21 19.5H3z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>
       <rect x="11" y="9" width="2" height="5" rx="1"/>
       <circle cx="12" cy="16.5" r="1.15"/>"#
);
svg_icon!(
    FOLDER,
    r#"<path d="M3.5 7a1.5 1.5 0 0 1 1.5-1.5h4.4l1.7 2H19a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 18z"/>"#
);
svg_icon!(
    PAUSE,
    r#"<rect x="6" y="4.5" width="4.2" height="15" rx="1.6"/>
       <rect x="13.8" y="4.5" width="4.2" height="15" rx="1.6"/>"#
);
svg_icon!(
    DISK,
    r#"<rect x="3.5" y="5.5" width="17" height="13" rx="2.5" fill="none" stroke="currentColor" stroke-width="2"/>
       <path d="M4.5 12h15" stroke="currentColor" stroke-width="2"/>
       <circle cx="16" cy="15" r="1.1"/>"#
);
svg_icon!(
    INFO,
    r#"<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/>
       <path d="M12 11v5" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>
       <circle cx="12" cy="7.8" r="1.3"/>"#
);
svg_icon!(
    SHIELD,
    r#"<path d="M12 3l7.5 3v5.6c0 4.5-3.1 7.9-7.5 9.9-4.4-2-7.5-5.4-7.5-9.9V6z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>
       <path d="M8.8 12l2.3 2.3 4.2-4.6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    TRASH,
    r#"<path d="M5 7h14" stroke="currentColor" stroke-width="2" stroke-linecap="round" fill="none"/>
       <path d="M9.5 7V5.2A1.2 1.2 0 0 1 10.7 4h2.6a1.2 1.2 0 0 1 1.2 1.2V7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
       <path d="M6.8 7l.8 11.3A1.8 1.8 0 0 0 9.4 20h5.2a1.8 1.8 0 0 0 1.8-1.7L17.2 7" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"#
);
svg_icon!(
    TROPHY,
    r#"<path d="M7.5 4.5h9v4.2a4.5 4.5 0 0 1-9 0z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>
       <path d="M7.5 6.5H5a2 2 0 0 0 0 4h1.6M16.5 6.5H19a2 2 0 0 1 0 4h-1.6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
       <path d="M12 13.2v3.3M8.5 19.5h7M10 19.5v-1.5a2 2 0 0 1 4 0v1.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    CLOCK,
    r#"<circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="2"/>
       <path d="M12 7.5V12l3.2 2" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(STOP, r#"<rect x="6" y="6" width="12" height="12" rx="3"/>"#);
svg_icon!(
    ARROW_RIGHT,
    r#"<path d="M4.5 12h14.5m0 0l-5.5-5.5M19 12l-5.5 5.5" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"#
);
svg_icon!(
    BACK,
    r#"<path d="M19 12H5m0 0l5.5-5.5M5 12l5.5 5.5" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"#
);
// Open in another program: opens the official Steam client.
svg_icon!(
    BELL,
    r#"<path d="M12 4a5 5 0 0 0-5 5v3.2L5 15.5h14l-2-3.3V9a5 5 0 0 0-5-5Z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><path d="M10 18.2a2 2 0 0 0 4 0" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#
);

svg_icon!(
    SCREENSHOT,
    r#"<rect x="3" y="6" width="18" height="13" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.8"/><circle cx="12" cy="12.5" r="3.2" fill="none" stroke="currentColor" stroke-width="1.8"/>"#
);

svg_icon!(
    EXTERNAL,
    r#"<path d="M13.5 4.5h6v6" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
       <path d="M19.5 4.5L11 13" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/>
       <path d="M18 14v4.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6h4.5" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>"#
);
