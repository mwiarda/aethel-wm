use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement};
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::input::pointer::CursorImageStatus;
use smithay::utils::{IsAlive, Logical, Point, Rectangle, Size, Transform};

use crate::core::ScreenPos;
use crate::render::geometry::OutputGeometry;
use crate::render::scene::SceneRenderElement;

/// Per-seat cursor snapshot captured from Smithay's `cursor_image` callback.
#[derive(Debug, Clone)]
pub struct CursorSnapshot {
    pub status: CursorImageStatus,
    pub hotspot: Point<i32, Logical>,
}

impl Default for CursorSnapshot {
    fn default() -> Self {
        Self {
            status: CursorImageStatus::default_named(),
            hotspot: Point::from((0, 0)),
        }
    }
}

pub const ARROW_SIZE: i32 = 24;
pub const ARROW_HOTSPOT: (i32, i32) = (2, 2);

/// Embedded default-arrow cursor image used for every `Named` cursor icon.
pub fn default_arrow_buffer() -> MemoryRenderBuffer {
    let mut buffer = MemoryRenderBuffer::new(
        Fourcc::Argb8888,
        (ARROW_SIZE, ARROW_SIZE),
        1,
        Transform::Normal,
        None,
    );
    let mut ctx = buffer.render();
    let _ = ctx.draw(|pixels| {
        let polygon = [
            (2.0, 2.0),
            (2.0, 18.0),
            (7.0, 14.0),
            (11.0, 22.0),
            (14.0, 20.5),
            (10.0, 13.0),
            (17.0, 13.0),
        ];
        for y in 0..ARROW_SIZE {
            for x in 0..ARROW_SIZE {
                let px = x as f64 + 0.5;
                let py = y as f64 + 0.5;
                let inside = point_in_polygon(px, py, &polygon);
                let edge = inside
                    && [(-1, 0), (1, 0), (0, -1), (0, 1)]
                        .iter()
                        .any(|(dx, dy)| !point_in_polygon(px + *dx as f64, py + *dy as f64, &polygon));
                let idx = ((y * ARROW_SIZE + x) * 4) as usize;
                if inside {
                    let value = if edge { 0 } else { 255 };
                    pixels[idx..idx + 4].copy_from_slice(&[value, value, value, 255]);
                }
            }
        }
        Ok::<_, ()>(vec![Rectangle::from_size(Size::from((ARROW_SIZE, ARROW_SIZE)))])
    });
    drop(ctx);
    buffer
}

fn point_in_polygon(px: f64, py: f64, polygon: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[j];
        if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn build_cursor_overlays(
    renderer: &mut GlesRenderer,
    geometry: &OutputGeometry,
    pointer: Option<ScreenPos>,
    cursor: &CursorSnapshot,
    arrow: &MemoryRenderBuffer,
) -> Vec<SceneRenderElement<GlesRenderer>> {
    let Some(pointer) = pointer else {
        return Vec::new();
    };
    if !pointer.is_finite() {
        return Vec::new();
    }
    let scale = geometry.scale_factor();
    let base = geometry.physical_point(pointer);
    match &cursor.status {
        CursorImageStatus::Hidden => Vec::new(),
        CursorImageStatus::Named(_) => {
            let location = Point::<f64, smithay::utils::Physical>::from((
                base.x - ARROW_HOTSPOT.0 as f64 * scale,
                base.y - ARROW_HOTSPOT.1 as f64 * scale,
            ));
            match MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                location,
                arrow,
                None,
                None,
                None,
                Kind::Cursor,
            ) {
                Ok(element) => vec![SceneRenderElement::Memory(element)],
                Err(err) => {
                    tracing::warn!(?err, "failed to create named cursor element");
                    Vec::new()
                }
            }
        }
        CursorImageStatus::Surface(surface) => {
            if !surface.alive() {
                return Vec::new();
            }
            let location = Point::<f64, smithay::utils::Physical>::from((
                base.x - cursor.hotspot.x as f64 * scale,
                base.y - cursor.hotspot.y as f64 * scale,
            ));
            let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
                    renderer,
                    surface,
                    location.to_i32_round(),
                    smithay::utils::Scale::from(scale),
                    1.0,
                    Kind::Cursor,
                );
            elements.into_iter().map(SceneRenderElement::Wayland).collect()
        }
    }
}
