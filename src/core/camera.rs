use smithay::utils::Point;

pub struct Camera {
    pub position: smithay::utils::Point<f64, smithay::utils::Logical>,
    pub zoom: f64,
    // Add these two new fields:
    pub is_panning: bool,
    pub last_mouse_pos: Option<(f64, f64)>, 
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            // Start at 0,0
            position: Point::from((0.0, 0.0)),
            zoom: 1.0,
            is_panning: false,
            last_mouse_pos: None,
        }
    }
}

impl Camera {
    pub fn zoom_at(&mut self, cursor_screen_pos: smithay::utils::Point<f64, smithay::utils::Logical>, delta: f64) {
        let old_zoom = self.zoom;
        
        // Apply delta and clamp to prevent zooming into infinity or inverting
        self.zoom = (self.zoom + delta).clamp(0.1, 5.0); 
        
        if self.zoom != old_zoom {
            // Shift the camera position to keep the cursor over the same world coordinate
            self.position.x += cursor_screen_pos.x * (1.0 / old_zoom - 1.0 / self.zoom);
            self.position.y += cursor_screen_pos.y * (1.0 / old_zoom - 1.0 / self.zoom);
        }
    }
}