use std::time::{Duration, Instant};

use crate::screens::big_picture::UiAction;

const STICK_THRESHOLD: f32 = 0.55;
const REPEAT_DELAY: Duration = Duration::from_millis(450);
const REPEAT_EVERY: Duration = Duration::from_millis(120);

pub(super) fn button_action(button: gilrs::Button) -> Option<UiAction> {
    use gilrs::Button;
    match button {
        Button::South => Some(UiAction::Accept),
        Button::East => Some(UiAction::Back),
        Button::West => Some(UiAction::Secondary),
        Button::North => Some(UiAction::Tertiary),
        Button::LeftTrigger => Some(UiAction::PrevTab),
        Button::RightTrigger => Some(UiAction::NextTab),
        Button::Start => Some(UiAction::Menu),
        _ => None,
    }
}

pub(super) fn direction(gilrs: &gilrs::Gilrs) -> Option<UiAction> {
    use gilrs::{Axis, Button};
    for (_, gamepad) in gilrs.gamepads() {
        if gamepad.is_pressed(Button::DPadUp) {
            return Some(UiAction::Up);
        }
        if gamepad.is_pressed(Button::DPadDown) {
            return Some(UiAction::Down);
        }
        if gamepad.is_pressed(Button::DPadLeft) {
            return Some(UiAction::Left);
        }
        if gamepad.is_pressed(Button::DPadRight) {
            return Some(UiAction::Right);
        }
        let x = gamepad.value(Axis::LeftStickX);
        let y = gamepad.value(Axis::LeftStickY);
        if y >= STICK_THRESHOLD {
            return Some(UiAction::Up);
        }
        if y <= -STICK_THRESHOLD {
            return Some(UiAction::Down);
        }
        if x <= -STICK_THRESHOLD {
            return Some(UiAction::Left);
        }
        if x >= STICK_THRESHOLD {
            return Some(UiAction::Right);
        }
    }
    None
}

#[derive(Debug, Default)]
pub(super) struct NavRepeat {
    held: Option<UiAction>,
    next_at: Option<Instant>,
}

impl NavRepeat {
    pub(super) fn reset(&mut self) {
        self.held = None;
        self.next_at = None;
    }

    pub(super) fn step(&mut self, direction: Option<UiAction>, now: Instant) -> Option<UiAction> {
        if direction != self.held {
            self.held = direction;
            self.next_at = direction.map(|_| now + REPEAT_DELAY);
            return direction;
        }
        let held = direction?;
        if self.next_at.is_some_and(|at| now >= at) {
            self.next_at = Some(now + REPEAT_EVERY);
            Some(held)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_direction_repeats_after_a_short_delay() {
        let mut nav = NavRepeat::default();
        let t0 = Instant::now();
        assert_eq!(nav.step(Some(UiAction::Down), t0), Some(UiAction::Down));
        assert_eq!(nav.step(Some(UiAction::Down), t0 + Duration::from_millis(400)), None);
        assert_eq!(nav.step(Some(UiAction::Down), t0 + REPEAT_DELAY), Some(UiAction::Down));
        assert_eq!(
            nav.step(Some(UiAction::Down), t0 + REPEAT_DELAY + Duration::from_millis(119)),
            None
        );
        assert_eq!(
            nav.step(Some(UiAction::Down), t0 + REPEAT_DELAY + REPEAT_EVERY),
            Some(UiAction::Down)
        );
    }

    #[test]
    fn direction_changes_and_release_reset_the_timer() {
        let mut nav = NavRepeat::default();
        let t0 = Instant::now();
        assert_eq!(nav.step(Some(UiAction::Up), t0), Some(UiAction::Up));
        assert_eq!(
            nav.step(Some(UiAction::Right), t0 + Duration::from_millis(100)),
            Some(UiAction::Right)
        );
        assert_eq!(nav.step(Some(UiAction::Right), t0 + Duration::from_millis(500)), None);
        assert_eq!(
            nav.step(Some(UiAction::Right), t0 + Duration::from_millis(550)),
            Some(UiAction::Right)
        );
        assert_eq!(nav.step(None, t0 + Duration::from_millis(560)), None);
        assert_eq!(
            nav.step(Some(UiAction::Right), t0 + Duration::from_millis(600)),
            Some(UiAction::Right)
        );
        assert_eq!(nav.step(Some(UiAction::Right), t0 + Duration::from_millis(700)), None);
    }

    #[test]
    fn face_and_shoulder_buttons_map_to_actions() {
        use gilrs::Button;
        assert_eq!(button_action(Button::South), Some(UiAction::Accept));
        assert_eq!(button_action(Button::East), Some(UiAction::Back));
        assert_eq!(button_action(Button::West), Some(UiAction::Secondary));
        assert_eq!(button_action(Button::North), Some(UiAction::Tertiary));
        assert_eq!(button_action(Button::LeftTrigger), Some(UiAction::PrevTab));
        assert_eq!(button_action(Button::RightTrigger), Some(UiAction::NextTab));
        assert_eq!(button_action(Button::Start), Some(UiAction::Menu));
        assert_eq!(button_action(Button::DPadDown), None);
    }
}
