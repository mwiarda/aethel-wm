//! Pure geometry types for the canvas model.
//!
//! World space is floating point and unbounded. View space is logical pixels
//! with a top-left origin. Physical pixels are derived only at output
//! boundaries and never appear in this module.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WorldPos {
    pub x: f64,
    pub y: f64,
}

impl WorldPos {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WorldSize {
    pub w: f64,
    pub h: f64,
}

impl WorldSize {
    pub const fn new(w: f64, h: f64) -> Self {
        Self { w, h }
    }

    pub fn is_valid(self) -> bool {
        self.w.is_finite() && self.h.is_finite() && self.w >= 0.0 && self.h >= 0.0
    }

    pub fn is_positive(self) -> bool {
        self.is_valid() && self.w > 0.0 && self.h > 0.0
    }

    pub fn scale(self, factor: f64) -> Option<Self> {
        if !factor.is_finite() || factor <= 0.0 || !self.is_valid() {
            return None;
        }
        let result = Self {
            w: self.w * factor,
            h: self.h * factor,
        };
        result.is_positive().then_some(result)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldRect {
    pub origin: WorldPos,
    pub size: WorldSize,
}

impl WorldRect {
    pub fn new(origin: WorldPos, size: WorldSize) -> Option<Self> {
        if origin.is_finite() && size.is_positive() {
            let rect = Self { origin, size };
            rect.is_valid().then_some(rect)
        } else {
            None
        }
    }

    pub fn is_valid(&self) -> bool {
        self.origin.is_finite()
            && self.size.is_valid()
            && self.origin.x + self.size.w <= f64::MAX
            && self.origin.y + self.size.h <= f64::MAX
    }

    /// Inclusive intersection: touching edges count as intersecting.
    pub fn intersects(&self, other: &Self) -> bool {
        if !self.is_valid() || !other.is_valid() {
            return false;
        }
        self.origin.x <= other.origin.x + other.size.w
            && other.origin.x <= self.origin.x + self.size.w
            && self.origin.y <= other.origin.y + other.size.h
            && other.origin.y <= self.origin.y + self.size.h
    }

    pub fn contains(&self, point: WorldPos) -> bool {
        if !self.is_valid() || !point.is_finite() {
            return false;
        }
        point.x >= self.origin.x
            && point.x <= self.origin.x + self.size.w
            && point.y >= self.origin.y
            && point.y <= self.origin.y + self.size.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPos {
    pub x: f64,
    pub y: f64,
}

impl ScreenPos {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Logical-pixel rectangle of an output used for camera math.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    width: f64,
    height: f64,
}

impl Viewport {
    pub fn new(width: f64, height: f64) -> Option<Self> {
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            Some(Self { width, height })
        } else {
            None
        }
    }

    pub const fn width(self) -> f64 {
        self.width
    }

    pub const fn height(self) -> f64 {
        self.height
    }

    pub const fn center(self) -> ScreenPos {
        ScreenPos::new(self.width / 2.0, self.height / 2.0)
    }

    pub fn contains(self, point: ScreenPos) -> bool {
        point.is_finite()
            && point.x >= 0.0
            && point.x <= self.width
            && point.y >= 0.0
            && point.y <= self.height
    }
}
