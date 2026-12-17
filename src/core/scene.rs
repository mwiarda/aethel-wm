use crate::core::camera::Camera;
use crate::core::geom::{Viewport, WorldPos, WorldRect, WorldSize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

impl WindowId {
    pub const fn new(id: u64) -> Self {
        Self(id)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowPlacement {
    pub origin: WorldPos,
    pub world_scale: f64,
}

impl WindowPlacement {
    pub fn new(origin: WorldPos, world_scale: f64) -> Result<Self, SceneError> {
        if !origin.is_finite() || !world_scale.is_finite() || world_scale <= 0.0 {
            return Err(SceneError::InvalidPlacement);
        }
        Ok(Self {
            origin,
            world_scale,
        })
    }

    pub fn world_rect(self, logical_size: WorldSize) -> Option<WorldRect> {
        if !self.origin.is_finite() || !self.world_scale.is_finite() || self.world_scale <= 0.0 {
            return None;
        }
        let size = logical_size.scale(self.world_scale)?;
        WorldRect::new(self.origin, size)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneEntry {
    pub id: WindowId,
    pub placement: WindowPlacement,
    pub logical_size: WorldSize,
}

impl SceneEntry {
    pub fn world_rect(&self) -> Option<WorldRect> {
        self.placement.world_rect(self.logical_size)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SceneError {
    DuplicateWindow(WindowId),
    UnknownWindow(WindowId),
    InvalidPlacement,
    InvalidSize,
}

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateWindow(id) => write!(f, "window {:?} already exists", id),
            Self::UnknownWindow(id) => write!(f, "unknown window {:?}", id),
            Self::InvalidPlacement => write!(f, "placement must be finite with positive scale"),
            Self::InvalidSize => write!(f, "logical size must be finite and non-negative"),
        }
    }
}

impl std::error::Error for SceneError {}

/// Shared, view-independent scene of mapped top-level windows.
#[derive(Debug, Clone, Default)]
pub struct CanvasScene {
    entries: Vec<SceneEntry>,
    revision: u64,
}

impl CanvasScene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Mark the scene visually dirty (e.g. after a client buffer commit).
    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn bump(&mut self) {
        self.touch();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter_z_order(&self) -> impl Iterator<Item = &SceneEntry> {
        self.entries.iter()
    }

    pub fn get(&self, id: WindowId) -> Option<&SceneEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.get(id).is_some()
    }

    pub fn insert(
        &mut self,
        id: WindowId,
        placement: WindowPlacement,
        logical_size: WorldSize,
    ) -> Result<(), SceneError> {
        if !placement.origin.is_finite()
            || !placement.world_scale.is_finite()
            || placement.world_scale <= 0.0
        {
            return Err(SceneError::InvalidPlacement);
        }
        if !logical_size.is_valid() {
            return Err(SceneError::InvalidSize);
        }
        if self.contains(id) {
            return Err(SceneError::DuplicateWindow(id));
        }
        self.entries.push(SceneEntry {
            id,
            placement,
            logical_size,
        });
        self.bump();
        Ok(())
    }

    pub fn remove(&mut self, id: WindowId) -> Option<SceneEntry> {
        let index = self.entries.iter().position(|entry| entry.id == id)?;
        let removed = self.entries.remove(index);
        self.bump();
        Some(removed)
    }

    pub fn raise(&mut self, id: WindowId) -> Result<(), SceneError> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.id == id)
            .ok_or(SceneError::UnknownWindow(id))?;
        if index != self.entries.len() - 1 {
            let entry = self.entries.remove(index);
            self.entries.push(entry);
            self.bump();
        }
        Ok(())
    }

    pub fn set_origin(&mut self, id: WindowId, origin: WorldPos) -> Result<(), SceneError> {
        if !origin.is_finite() {
            return Err(SceneError::InvalidPlacement);
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .ok_or(SceneError::UnknownWindow(id))?;
        if entry.placement.origin != origin {
            entry.placement.origin = origin;
            self.bump();
        }
        Ok(())
    }

    pub fn set_world_scale(&mut self, id: WindowId, world_scale: f64) -> Result<(), SceneError> {
        if !world_scale.is_finite() || world_scale <= 0.0 {
            return Err(SceneError::InvalidPlacement);
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .ok_or(SceneError::UnknownWindow(id))?;
        if entry.placement.world_scale != world_scale {
            entry.placement.world_scale = world_scale;
            self.bump();
        }
        Ok(())
    }

    pub fn set_logical_size(
        &mut self,
        id: WindowId,
        logical_size: WorldSize,
    ) -> Result<(), SceneError> {
        if !logical_size.is_valid() {
            return Err(SceneError::InvalidSize);
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .ok_or(SceneError::UnknownWindow(id))?;
        if entry.logical_size != logical_size {
            entry.logical_size = logical_size;
            self.bump();
        }
        Ok(())
    }

    /// Topmost window containing the world point, if any.
    pub fn hit_test(&self, world: WorldPos) -> Option<&SceneEntry> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.world_rect().is_some_and(|rect| rect.contains(world)))
    }

    /// Visible entries in back-to-front z-order.
    pub fn visible_entries(&self, camera: &Camera, viewport: Viewport) -> Vec<&SceneEntry> {
        let Some(visible) = camera.visible_world_rect(viewport) else {
            return Vec::new();
        };
        self.entries
            .iter()
            .filter(|entry| {
                entry
                    .world_rect()
                    .is_some_and(|rect| rect.intersects(&visible))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::ScreenPos;

    fn placement(x: f64, y: f64) -> WindowPlacement {
        WindowPlacement::new(WorldPos::new(x, y), 1.0).unwrap()
    }

    fn size(w: f64, h: f64) -> WorldSize {
        WorldSize::new(w, h)
    }

    #[test]
    fn insert_remove_raise_and_duplicate() {
        let mut scene = CanvasScene::new();
        let a = WindowId::new(1);
        let b = WindowId::new(2);
        scene.insert(a, placement(0.0, 0.0), size(100.0, 100.0)).unwrap();
        scene.insert(b, placement(10.0, 10.0), size(100.0, 100.0)).unwrap();
        assert!(matches!(
            scene.insert(a, placement(0.0, 0.0), size(10.0, 10.0)),
            Err(SceneError::DuplicateWindow(_))
        ));
        assert_eq!(scene.iter_z_order().map(|e| e.id).collect::<Vec<_>>(), vec![a, b]);
        scene.raise(a).unwrap();
        assert_eq!(scene.iter_z_order().map(|e| e.id).collect::<Vec<_>>(), vec![b, a]);
        assert_eq!(scene.hit_test(WorldPos::new(50.0, 50.0)).unwrap().id, a);
        let removed = scene.remove(a).unwrap();
        assert_eq!(removed.id, a);
        assert!(scene.remove(a).is_none());
        assert!(scene.raise(a).is_err());
    }

    #[test]
    fn culling_edges_and_invalid_viewport() {
        let mut scene = CanvasScene::new();
        let a = WindowId::new(1);
        let b = WindowId::new(2);
        let c = WindowId::new(3);
        // Viewport at center (0,0), zoom 1, 1280x720 covers x[-640,640], y[-360,360].
        scene.insert(a, placement(-800.0, 0.0), size(100.0, 100.0)).unwrap(); // outside
        scene.insert(b, placement(540.0, 260.0), size(100.0, 100.0)).unwrap(); // touching/inside
        scene.insert(c, placement(-100.0, -100.0), size(50.0, 50.0)).unwrap(); // inside
        let cam = Camera::default();
        let vp = Viewport::new(1280.0, 720.0).unwrap();
        let ids: Vec<_> = scene.visible_entries(&cam, vp).iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![b, c]);

        // Touching edge exactly counts.
        let mut edge = CanvasScene::new();
        let e = WindowId::new(9);
        edge.insert(e, placement(640.0, 0.0), size(10.0, 10.0)).unwrap();
        assert_eq!(edge.visible_entries(&cam, vp).len(), 1);

        // Invalid rectangles never panic.
        assert!(WorldRect::new(WorldPos::new(f64::NAN, 0.0), size(1.0, 1.0)).is_none());
        assert!(WorldSize::new(0.0, 10.0).scale(1.0).is_none());
        assert!(Viewport::new(0.0, 10.0).is_none());
        assert!(Viewport::new(f64::INFINITY, 10.0).is_none());
        let _ = ScreenPos::new(0.1, 0.2);
    }

    #[test]
    fn placement_scale_and_size_validation() {
        let mut scene = CanvasScene::new();
        let id = WindowId::new(7);
        scene
            .insert(id, WindowPlacement::new(WorldPos::new(10.0, 20.0), 2.0).unwrap(), size(100.0, 50.0))
            .unwrap();
        let rect = scene.get(id).unwrap().world_rect().unwrap();
        assert_eq!(rect.origin, WorldPos::new(10.0, 20.0));
        assert_eq!(rect.size, WorldSize::new(200.0, 100.0));
        assert!(scene.set_logical_size(id, size(-1.0, 10.0)).is_err());
        assert!(scene.set_origin(id, WorldPos::new(f64::NAN, 0.0)).is_err());
        assert!(WindowPlacement::new(WorldPos::new(0.0, 0.0), 0.0).is_err());
    }

    #[test]
    fn culling_preserves_z_order() {
        let mut scene = CanvasScene::new();
        for i in 0..4u64 {
            scene
                .insert(WindowId::new(i), placement(i as f64 * 10.0, 0.0), size(50.0, 50.0))
                .unwrap();
        }
        let cam = Camera::default();
        let vp = Viewport::new(1280.0, 720.0).unwrap();
        let ids: Vec<_> = scene.visible_entries(&cam, vp).iter().map(|e| e.id.0).collect();
        assert_eq!(ids, vec![0, 1, 2, 3]);
    }
}
