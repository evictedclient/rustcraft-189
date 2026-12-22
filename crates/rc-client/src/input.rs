//! Keyboard/mouse mapping for gameplay input.
//!
//! [`KeyAction`] and [`InputState`] are independent of the window backend; the
//! application maps `winit` key codes to [`KeyAction`] with [`map_key`].

use rc_physics::MoveInput;
use winit::keyboard::KeyCode;

/// A gameplay key binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Sneak,
    Sprint,
    /// Hotbar slot 0..=8.
    Slot(u8),
}

/// Map a physical key to a gameplay action.
pub fn map_key(code: KeyCode) -> Option<KeyAction> {
    Some(match code {
        KeyCode::KeyW => KeyAction::Forward,
        KeyCode::KeyS => KeyAction::Back,
        KeyCode::KeyA => KeyAction::Left,
        KeyCode::KeyD => KeyAction::Right,
        KeyCode::Space => KeyAction::Jump,
        KeyCode::ShiftLeft | KeyCode::ShiftRight => KeyAction::Sneak,
        KeyCode::ControlLeft | KeyCode::ControlRight => KeyAction::Sprint,
        KeyCode::Digit1 => KeyAction::Slot(0),
        KeyCode::Digit2 => KeyAction::Slot(1),
        KeyCode::Digit3 => KeyAction::Slot(2),
        KeyCode::Digit4 => KeyAction::Slot(3),
        KeyCode::Digit5 => KeyAction::Slot(4),
        KeyCode::Digit6 => KeyAction::Slot(5),
        KeyCode::Digit7 => KeyAction::Slot(6),
        KeyCode::Digit8 => KeyAction::Slot(7),
        KeyCode::Digit9 => KeyAction::Slot(8),
        _ => return None,
    })
}

/// Held movement keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputState {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
}

impl InputState {
    /// Update one movement binding. Hotbar `Slot` actions return `Some(slot)`
    /// so the caller can select it; all other actions return `None`.
    pub fn apply(&mut self, action: KeyAction, pressed: bool) -> Option<u8> {
        match action {
            KeyAction::Forward => self.forward = pressed,
            KeyAction::Back => self.back = pressed,
            KeyAction::Left => self.left = pressed,
            KeyAction::Right => self.right = pressed,
            KeyAction::Jump => self.jump = pressed,
            KeyAction::Sneak => self.sneak = pressed,
            KeyAction::Sprint => self.sprint = pressed,
            KeyAction::Slot(slot) if pressed && slot < 9 => return Some(slot),
            KeyAction::Slot(_) => {}
        }
        None
    }

    /// Clear all held keys (focus lost, menu opened, respawn).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Build physics input. When `active` is false all keys read as released.
    pub fn move_input(&self, active: bool) -> MoveInput {
        if !active {
            return MoveInput::default();
        }
        MoveInput::keyboard(
            self.forward,
            self.back,
            self.left,
            self.right,
            self.jump,
            self.sneak,
            self.sprint,
        )
    }
}

/// Vanilla mouse-look sensitivity: `f = sens * 0.6 + 0.2; f = f^3 * 8;
/// degrees = pixels * f * 0.15`.
pub fn look_sensitivity_scale(sensitivity: f32) -> f32 {
    let f = sensitivity.clamp(0.0, 1.0) * 0.6 + 0.2;
    f * f * f * 8.0 * 0.15
}

/// Convert a mouse pixel delta into a (yaw, pitch) delta in degrees.
pub fn mouse_look_delta(dx: f64, dy: f64, sensitivity: f32) -> (f32, f32) {
    let scale = look_sensitivity_scale(sensitivity) as f64;
    ((dx * scale) as f32, (dy * scale) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_vanilla_movement_keys() {
        assert_eq!(map_key(KeyCode::KeyW), Some(KeyAction::Forward));
        assert_eq!(map_key(KeyCode::KeyS), Some(KeyAction::Back));
        assert_eq!(map_key(KeyCode::KeyA), Some(KeyAction::Left));
        assert_eq!(map_key(KeyCode::KeyD), Some(KeyAction::Right));
        assert_eq!(map_key(KeyCode::Space), Some(KeyAction::Jump));
        assert_eq!(map_key(KeyCode::ShiftLeft), Some(KeyAction::Sneak));
        assert_eq!(map_key(KeyCode::ControlLeft), Some(KeyAction::Sprint));
        assert_eq!(map_key(KeyCode::Digit1), Some(KeyAction::Slot(0)));
        assert_eq!(map_key(KeyCode::Digit9), Some(KeyAction::Slot(8)));
        assert_eq!(map_key(KeyCode::KeyQ), None);
    }

    #[test]
    fn input_state_builds_move_input() {
        let mut input = InputState::default();
        assert_eq!(input.apply(KeyAction::Forward, true), None);
        assert_eq!(input.apply(KeyAction::Slot(4), true), Some(4));
        assert_eq!(input.apply(KeyAction::Slot(9), true), None);
        assert_eq!(input.apply(KeyAction::Jump, true), None);
        assert_eq!(input.apply(KeyAction::Sneak, true), None);
        assert_eq!(input.apply(KeyAction::Sprint, true), None);
        let mv = input.move_input(true);
        assert_eq!(mv.forward, 1.0);
        assert_eq!(mv.strafe, 0.0);
        assert!(mv.jump && mv.sneak && mv.sprint);
        // Inactive input is zeroed.
        assert_eq!(input.move_input(false), MoveInput::default());

        input.apply(KeyAction::Forward, false);
        input.apply(KeyAction::Back, true);
        input.apply(KeyAction::Left, true);
        let mv = input.move_input(true);
        assert_eq!(mv.forward, -1.0);
        assert_eq!(mv.strafe, 1.0);
        input.clear();
        assert_eq!(input.move_input(true), MoveInput::default());
    }

    #[test]
    fn mouse_look_matches_vanilla_formula() {
        // sensitivity 0.5 -> f = 0.5 -> 0.5^3 * 8 * 0.15 = 0.15 deg/px
        assert!((look_sensitivity_scale(0.5) - 0.15).abs() < 1e-6);
        let (yaw, pitch) = mouse_look_delta(100.0, -40.0, 0.5);
        assert!((yaw - 15.0).abs() < 1e-4);
        assert!((pitch + 6.0).abs() < 1e-4);
        // Sensitivity 1.0 -> f = 0.8 -> 0.8^3 * 8 * 0.15 = 0.6144 deg/px.
        assert!((look_sensitivity_scale(1.0) - 0.6144).abs() < 1e-5);
        assert_eq!(mouse_look_delta(0.0, 0.0, 0.5), (0.0, 0.0));
    }
}
