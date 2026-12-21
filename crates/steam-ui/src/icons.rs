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

/// An icon in one fixed color (not theme-dependent).
pub fn icon_colored<'a>(bytes: &'static [u8], size: f32, color: Color) -> Svg<'a, Theme> {
    icon(bytes, size, move |_| color)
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
