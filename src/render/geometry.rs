use smithay::utils::{Logical, Physical, Point, Size, Transform};

use crate::core::{ScreenPos, Viewport};

/// Smithay-aware geometry of one render destination.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputGeometry {
    physical_size: (i32, i32),
    scale_factor: f64,
    transform: Transform,
    viewport: Viewport,
}

impl OutputGeometry {
    pub fn new(
        physical_size: (i32, i32),
        scale_factor: f64,
        transform: Transform,
    ) -> Option<Self> {
        if physical_size.0 <= 0
            || physical_size.1 <= 0
            || !scale_factor.is_finite()
            || scale_factor <= 0.0
        {
            return None;
        }
        let (w, h) = match transform {
            Transform::_90
            | Transform::_270
            | Transform::Flipped90
            | Transform::Flipped270 => (physical_size.1, physical_size.0),
            _ => physical_size,
        };
        let viewport = Viewport::new(w as f64 / scale_factor, h as f64 / scale_factor)?;
        Some(Self {
            physical_size,
            scale_factor,
            transform,
            viewport,
        })
    }

    pub const fn physical_size(&self) -> (i32, i32) {
        self.physical_size
    }

    pub const fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    pub const fn transform(&self) -> Transform {
        self.transform
    }

    pub fn logical_size(&self) -> (f64, f64) {
        let (w, h) = match self.transform {
            Transform::_90
            | Transform::_270
            | Transform::Flipped90
            | Transform::Flipped270 => (self.physical_size.1, self.physical_size.0),
            _ => self.physical_size,
        };
        (w as f64 / self.scale_factor, h as f64 / self.scale_factor)
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    /// Convert a physical framebuffer/logical size into Smithay's logical
    /// window size (used by winit input transformations).
    pub fn logical_input_size(&self) -> Size<i32, Logical> {
        let (w, h) = self.logical_size();
        Size::from((w.round() as i32, h.round() as i32))
    }

    pub fn physical_point(&self, logical: ScreenPos) -> Point<f64, Physical> {
        Point::from((
            (logical.x * self.scale_factor).round(),
            (logical.y * self.scale_factor).round(),
        ))
    }
}
