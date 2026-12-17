use crate::core::geom::{ScreenPos, Viewport, WorldPos, WorldRect, WorldSize};

pub const MIN_ZOOM: f64 = 0.1;
pub const MAX_ZOOM: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CameraError {
    NonFinite,
    InvalidZoom,
}

impl std::fmt::Display for CameraError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonFinite => write!(f, "camera input must be finite"),
            Self::InvalidZoom => write!(f, "camera zoom must be finite and positive"),
        }
    }
}

impl std::error::Error for CameraError {}

/// Pure per-seat view over the world plane: a center and multiplicative zoom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    center: WorldPos,
    zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: WorldPos::new(0.0, 0.0),
            zoom: 1.0,
        }
    }
}

impl Camera {
    pub fn new(center: WorldPos, zoom: f64) -> Result<Self, CameraError> {
        if !center.is_finite() {
            return Err(CameraError::NonFinite);
        }
        if !zoom.is_finite() || zoom <= 0.0 {
            return Err(CameraError::InvalidZoom);
        }
        Ok(Self {
            center,
            zoom: zoom.clamp(MIN_ZOOM, MAX_ZOOM),
        })
    }

    pub fn center(&self) -> WorldPos {
        self.center
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn set_center(&mut self, center: WorldPos) -> Result<(), CameraError> {
        if !center.is_finite() {
            return Err(CameraError::NonFinite);
        }
        self.center = center;
        Ok(())
    }

    pub fn set_zoom(&mut self, zoom: f64) -> Result<(), CameraError> {
        if !zoom.is_finite() || zoom <= 0.0 {
            return Err(CameraError::InvalidZoom);
        }
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        Ok(())
    }

    pub fn world_to_screen(&self, world: WorldPos, viewport: Viewport) -> Option<ScreenPos> {
        if !world.is_finite() {
            return None;
        }
        let center = viewport.center();
        Some(ScreenPos::new(
            (world.x - self.center.x) * self.zoom + center.x,
            (world.y - self.center.y) * self.zoom + center.y,
        ))
    }

    pub fn screen_to_world(&self, screen: ScreenPos, viewport: Viewport) -> Option<WorldPos> {
        if !screen.is_finite() {
            return None;
        }
        let center = viewport.center();
        Some(WorldPos::new(
            self.center.x + (screen.x - center.x) / self.zoom,
            self.center.y + (screen.y - center.y) / self.zoom,
        ))
    }

    /// Multiplicative zoom around a view-space point. Returns the invariant
    /// world point under the cursor, or `None` when inputs are invalid.
    pub fn zoom_at(
        &mut self,
        screen_pos: ScreenPos,
        factor: f64,
        viewport: Viewport,
    ) -> Option<WorldPos> {
        if !screen_pos.is_finite() || !factor.is_finite() || factor <= 0.0 {
            return None;
        }
        let anchor = self.screen_to_world(screen_pos, viewport)?;
        let new_zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if new_zoom == self.zoom {
            return Some(anchor);
        }
        let vc = viewport.center();
        let new_center = WorldPos::new(
            anchor.x - (screen_pos.x - vc.x) / new_zoom,
            anchor.y - (screen_pos.y - vc.y) / new_zoom,
        );
        if !new_center.is_finite() {
            return None;
        }
        self.zoom = new_zoom;
        self.center = new_center;
        Some(anchor)
    }

    /// Pan the camera by a view-space delta so the scene follows the pointer.
    pub fn pan_by_screen_delta(&mut self, dx: f64, dy: f64) -> Option<()> {
        if !dx.is_finite() || !dy.is_finite() {
            return None;
        }
        let next = WorldPos::new(self.center.x - dx / self.zoom, self.center.y - dy / self.zoom);
        if !next.is_finite() {
            return None;
        }
        self.center = next;
        Some(())
    }

    pub fn visible_world_rect(&self, viewport: Viewport) -> Option<WorldRect> {
        let width = viewport.width() / self.zoom;
        let height = viewport.height() / self.zoom;
        let origin = WorldPos::new(
            self.center.x - viewport.width() / 2.0 / self.zoom,
            self.center.y - viewport.height() / 2.0 / self.zoom,
        );
        WorldRect::new(origin, WorldSize::new(width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Viewport {
        Viewport::new(1280.0, 720.0).unwrap()
    }

    #[test]
    fn round_trip_center_and_off_center() {
        let vp = viewport();
        let cam = Camera::new(WorldPos::new(120.0, -80.0), 1.5).unwrap();
        for p in [WorldPos::new(120.0, -80.0), WorldPos::new(333.0, 444.0)] {
            let s = cam.world_to_screen(p, vp).unwrap();
            let back = cam.screen_to_world(s, vp).unwrap();
            assert!((back.x - p.x).abs() < 1e-9);
            assert!((back.y - p.y).abs() < 1e-9);
        }
    }

    #[test]
    fn zoom_at_keeps_world_point_fixed() {
        let vp = viewport();
        let mut cam = Camera::default();
        let cursor = ScreenPos::new(900.0, 180.0);
        let before = cam.screen_to_world(cursor, vp).unwrap();
        let anchor = cam.zoom_at(cursor, 1.7, vp).unwrap();
        let after = cam.screen_to_world(cursor, vp).unwrap();
        assert!((anchor.x - before.x).abs() < 1e-9);
        assert!((anchor.y - before.y).abs() < 1e-9);
        assert!((after.x - before.x).abs() < 1e-9);
        assert!((after.y - before.y).abs() < 1e-9);
    }

    #[test]
    fn zoom_clamps_and_rejects_invalid() {
        let vp = viewport();
        let mut cam = Camera::default();
        cam.zoom_at(ScreenPos::new(10.0, 10.0), 1e9, vp);
        assert_eq!(cam.zoom(), MAX_ZOOM);
        cam.zoom_at(ScreenPos::new(10.0, 10.0), 1e-9, vp);
        assert_eq!(cam.zoom(), MIN_ZOOM);
        let snapshot = cam;
        assert!(cam.zoom_at(ScreenPos::new(f64::NAN, 0.0), 2.0, vp).is_none());
        assert!(cam.zoom_at(ScreenPos::new(0.0, 0.0), f64::INFINITY, vp).is_none());
        assert_eq!(cam, snapshot);
        assert!(Camera::new(WorldPos::new(f64::NAN, 0.0), 1.0).is_err());
        assert!(Camera::new(WorldPos::new(0.0, 0.0), 0.0).is_err());
        assert!(Camera::new(WorldPos::new(0.0, 0.0), -1.0).is_err());
        assert!(cam.world_to_screen(WorldPos::new(f64::NAN, 0.0), vp).is_none());
    }

    #[test]
    fn resizing_viewport_keeps_center() {
        let small = Viewport::new(800.0, 600.0).unwrap();
        let wide = Viewport::new(1920.0, 1080.0).unwrap();
        let cam = Camera::new(WorldPos::new(5.0, -3.0), 2.0).unwrap();
        let a = cam.screen_to_world(ScreenPos::new(400.0, 300.0), small).unwrap();
        let b = cam.screen_to_world(ScreenPos::new(960.0, 540.0), wide).unwrap();
        assert!((a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9);
        assert!((a.x - 5.0).abs() < 1e-9 && (a.y + 3.0).abs() < 1e-9);
    }

    #[test]
    fn pan_math_moves_center_opposite_pointer() {
        let mut cam = Camera::new(WorldPos::new(0.0, 0.0), 2.0).unwrap();
        cam.pan_by_screen_delta(20.0, -10.0).unwrap();
        assert_eq!(cam.center(), WorldPos::new(-10.0, 5.0));
        assert!(cam.pan_by_screen_delta(f64::NAN, 0.0).is_none());
    }

    #[test]
    fn visible_world_rect_matches_corners() {
        let vp = viewport();
        let cam = Camera::new(WorldPos::new(10.0, 20.0), 2.0).unwrap();
        let rect = cam.visible_world_rect(vp).unwrap();
        assert!((rect.origin.x - (10.0 - 320.0)).abs() < 1e-9);
        assert!((rect.origin.y - (20.0 - 180.0)).abs() < 1e-9);
        assert!((rect.size.w - 640.0).abs() < 1e-9);
        assert!((rect.size.h - 360.0).abs() < 1e-9);
    }
}
