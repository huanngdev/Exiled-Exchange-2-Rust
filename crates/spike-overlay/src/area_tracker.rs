// Port of main/src/windowing/WidgetAreaTracker.ts
//! Pure decision logic of the widget area tracker (no I/O), so it is unit-testable on any OS.
//! All coordinates are physical screen pixels, which removes the `dipToScreen` conversions of
//! the TS version.

use ee2_ipc::{PhysPoint, PhysRect};

/// Modifier that keeps a widget open while the cursor is far away (`holdKey`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldKey {
    Ctrl,
    Alt,
}

/// What the host must do after a mouse event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackerAction {
    /// Nothing to do.
    None,
    /// `MAIN->OVERLAY::hide-exclusive-widget`; the tracker stops.
    CloseWidget,
    /// `overlay.assertOverlayActive()` (tracker keeps running unless `stop` on the outcome).
    ActivateOverlay,
    /// `overlay.assertGameActive()`; the tracker stops.
    ActivateGame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub action: TrackerAction,
    /// Remove the mouse listeners (stop tracking).
    pub stop: bool,
}

const NOTHING: Outcome = Outcome {
    action: TrackerAction::None,
    stop: false,
};

/// `OVERLAY->MAIN::track-area` payload plus the handlers.
#[derive(Debug, Clone, Copy)]
pub struct AreaTracker {
    pub hold_key: Option<HoldKey>,
    pub from: PhysPoint,
    pub area: PhysRect,
    /// Physical pixels.
    pub close_threshold: f64,
}

impl AreaTracker {
    /// `handleMouseMove`. `ctrl`/`alt` are the modifier keys currently held.
    pub fn on_mouse_move(
        &self,
        pos: PhysPoint,
        ctrl: bool,
        alt: bool,
        overlay_interactive: bool,
    ) -> Outcome {
        let modifier = if ctrl {
            Some(HoldKey::Ctrl)
        } else if alt {
            Some(HoldKey::Alt)
        } else {
            None
        };
        if !overlay_interactive && modifier != self.hold_key {
            let distance = f64::from(pos.x - self.from.x).hypot(f64::from(pos.y - self.from.y));
            if distance > self.close_threshold {
                return Outcome {
                    action: TrackerAction::CloseWidget,
                    stop: true,
                };
            }
            NOTHING
        } else if self.area.contains_strict(pos) {
            Outcome {
                action: TrackerAction::ActivateOverlay,
                stop: false,
            }
        } else if overlay_interactive {
            Outcome {
                action: TrackerAction::ActivateGame,
                stop: true,
            }
        } else {
            NOTHING
        }
    }

    /// `handleMouseDown`.
    pub fn on_mouse_down(&self, pos: PhysPoint) -> Outcome {
        if self.area.contains_strict(pos) {
            Outcome {
                action: TrackerAction::ActivateOverlay,
                stop: true,
            }
        } else {
            NOTHING
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracker() -> AreaTracker {
        AreaTracker {
            hold_key: Some(HoldKey::Ctrl),
            from: PhysPoint { x: 100, y: 100 },
            area: PhysRect {
                x: 110,
                y: 110,
                width: 200,
                height: 100,
            },
            close_threshold: 40.0,
        }
    }
    const fn p(x: i32, y: i32) -> PhysPoint {
        PhysPoint { x, y }
    }

    #[test]
    fn far_away_without_hold_key_closes() {
        let o = tracker().on_mouse_move(p(500, 500), false, false, false);
        assert_eq!(o.action, TrackerAction::CloseWidget);
        assert!(o.stop);
    }

    #[test]
    fn far_away_with_hold_key_keeps_open() {
        let o = tracker().on_mouse_move(p(500, 500), true, false, false);
        assert_eq!(o, NOTHING);
    }

    #[test]
    fn other_modifier_does_not_hold() {
        let o = tracker().on_mouse_move(p(500, 500), false, true, false);
        assert_eq!(o.action, TrackerAction::CloseWidget);
    }

    #[test]
    fn near_cursor_does_nothing() {
        assert_eq!(
            tracker().on_mouse_move(p(105, 95), false, false, false),
            NOTHING
        );
    }

    #[test]
    fn entering_area_activates_overlay() {
        // Holding the hold key inside the area.
        let o = tracker().on_mouse_move(p(150, 150), true, false, false);
        assert_eq!(o.action, TrackerAction::ActivateOverlay);
        assert!(!o.stop);
        // Once interactive, moving inside keeps asserting the overlay.
        let o = tracker().on_mouse_move(p(150, 150), false, false, true);
        assert_eq!(o.action, TrackerAction::ActivateOverlay);
    }

    #[test]
    fn leaving_area_while_interactive_returns_to_game() {
        let o = tracker().on_mouse_move(p(900, 900), false, false, true);
        assert_eq!(o.action, TrackerAction::ActivateGame);
        assert!(o.stop);
    }

    #[test]
    fn mouse_down_inside_activates_and_stops() {
        let o = tracker().on_mouse_down(p(150, 150));
        assert_eq!(o.action, TrackerAction::ActivateOverlay);
        assert!(o.stop);
        assert_eq!(tracker().on_mouse_down(p(0, 0)), NOTHING);
    }
}
