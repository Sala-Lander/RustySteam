//! System tray icon for Windows: the icon sits in the notification area
//! with a small menu ("Open RustySteam", "Quit RustySteam"). A click on the
//! icon opens the window.
//!
//! On other systems the tray is not available and every function here is a
//! safe no-op. The icon lives in a thread-local on the thread that runs the
//! window event loop, because tray-icon requires the Win32 message loop on
//! that same thread.

/// What the user picked in the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    Quit,
}

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;

    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    use super::TrayAction;

    const OPEN_ID: &str = "rustysteam-open";
    const QUIT_ID: &str = "rustysteam-quit";

    thread_local! {
        static ICON: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
    }

    /// Create the tray icon. Must be called on the thread that runs the
    /// window event loop.
    pub fn install() -> bool {
        let already = ICON.with(|slot| slot.borrow().is_some());
        if already {
            return true;
        }
        let ok = ICON.with(|slot| {
            let Ok(icon) = Icon::from_rgba(include_bytes!("../assets/tray.rgba").to_vec(), 64, 64) else {
                return false;
            };
            let menu = Menu::new();
            let open = MenuItem::with_id(OPEN_ID, "Open RustySteam", true, None);
            let quit = MenuItem::with_id(QUIT_ID, "Quit RustySteam", true, None);
            if menu.append_items(&[&open, &quit]).is_err() {
                return false;
            }
            match TrayIconBuilder::new()
                .with_tooltip("RustySteam")
                .with_icon(icon)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
            {
                Ok(tray) => {
                    *slot.borrow_mut() = Some(tray);
                    true
                }
                Err(_) => false,
            }
        });
        ok
    }

    pub fn is_installed() -> bool {
        ICON.with(|slot| slot.borrow().is_some())
    }

    /// Check for clicks and menu picks since the last call.
    pub fn poll() -> Option<TrayAction> {
        if !is_installed() {
            return None;
        }
        let mut action = None;
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == MenuId::new(OPEN_ID) {
                action = Some(TrayAction::Open);
            } else if event.id == MenuId::new(QUIT_ID) {
                action = Some(TrayAction::Quit);
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => action = Some(TrayAction::Open),
                _ => {}
            }
        }
        action
    }
}

#[cfg(not(windows))]
mod imp {
    use super::TrayAction;

    pub fn install() -> bool {
        false
    }

    pub fn is_installed() -> bool {
        false
    }

    pub fn poll() -> Option<TrayAction> {
        None
    }
}

pub use imp::{install, poll};
