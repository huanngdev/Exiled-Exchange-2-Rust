//! Physical-pixel geometry shared by the host and the UI (plan 4.3: `PhysPoint`, `PhysRect`).
//! Everything outside the egui layer works in physical screen pixels.

/// A point in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysPoint {
    pub x: i32,
    pub y: i32,
}

/// A rectangle in physical screen pixels (origin + size).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PhysRect {
    /// Strict containment, like `isPointInsideRect` in `WidgetAreaTracker.ts`.
    pub fn contains_strict(&self, p: PhysPoint) -> bool {
        p.x > self.x && p.x < self.x + self.width && p.y > self.y && p.y < self.y + self.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_is_strict() {
        let r = PhysRect {
            x: 10,
            y: 10,
            width: 5,
            height: 5,
        };
        assert!(r.contains_strict(PhysPoint { x: 11, y: 11 }));
        assert!(!r.contains_strict(PhysPoint { x: 10, y: 11 }));
        assert!(!r.contains_strict(PhysPoint { x: 15, y: 11 }));
    }
}
