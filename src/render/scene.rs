use std::collections::HashMap;

use smithay::backend::renderer::damage::{OutputDamageTracker, RenderOutputResult};
use smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement;
use smithay::backend::renderer::element::surface::{
    render_elements_from_surface_tree, WaylandSurfaceRenderElement,
};
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTarget};
use smithay::backend::renderer::sync::SyncPoint;
use smithay::backend::renderer::{Color32F, ImportAll, ImportMem};
use smithay::desktop::Window;
use smithay::wayland::seat::WaylandFocus;
use smithay::utils::{Physical, Point, Scale};

use crate::core::{Camera, CanvasScene, ScreenPos, WindowId};
use crate::render::geometry::OutputGeometry;

smithay::backend::renderer::element::render_elements! {
    pub SceneRenderElement<R> where R: ImportAll + ImportMem;
    Wayland = WaylandSurfaceRenderElement<R>,
    Memory = MemoryRenderBufferRenderElement<R>,
}

/// Handler/render-layer source mapping visible scene windows to client elements.
pub trait SceneSurfaceSource {
    fn render_elements(
        &self,
        id: WindowId,
        renderer: &mut GlesRenderer,
        location: Point<i32, Physical>,
        scale: Scale<f64>,
        alpha: f32,
        kind: Kind,
    ) -> Vec<WaylandSurfaceRenderElement<GlesRenderer>>;
}

impl SceneSurfaceSource for HashMap<WindowId, Window> {
    fn render_elements(
        &self,
        id: WindowId,
        renderer: &mut GlesRenderer,
        location: Point<i32, Physical>,
        scale: Scale<f64>,
        alpha: f32,
        kind: Kind,
    ) -> Vec<WaylandSurfaceRenderElement<GlesRenderer>> {
        let Some(window) = self.get(&id) else {
            return Vec::new();
        };
        let Some(surface) = window.wl_surface() else {
            return Vec::new();
        };
        render_elements_from_surface_tree(renderer, &surface, location, scale, alpha, kind)
    }
}

pub struct RenderOutcome {
    pub damaged: bool,
    pub sync: SyncPoint,
}

#[derive(Debug)]
pub struct RenderSceneError {
    pub message: String,
}

impl std::fmt::Display for RenderSceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RenderSceneError {}

/// Shared scene render entry point for every output/seat.
#[allow(clippy::too_many_arguments)]
pub fn render_scene<S: SceneSurfaceSource>(
    renderer: &mut GlesRenderer,
    framebuffer: &mut GlesTarget<'_>,
    scene: &CanvasScene,
    camera: &Camera,
    geometry: &OutputGeometry,
    tracker: &mut OutputDamageTracker,
    surfaces: &S,
    overlays: Vec<SceneRenderElement<GlesRenderer>>,
    clear_color: Color32F,
    age: usize,
) -> Result<RenderOutcome, RenderSceneError> {
    let viewport = geometry.viewport();
    let output_scale = geometry.scale_factor();

    // `OutputDamageTracker::render_output` draws elements in reverse slice order.
    // Keep overlays first (so they draw last/on top) and windows front-to-back.
    let mut elements = overlays;
    let visible = scene.visible_entries(camera, viewport);
    for entry in visible.into_iter().rev() {
        let Some(origin_screen) = camera.world_to_screen(entry.placement.origin, viewport) else {
            continue;
        };
        let physical_origin = geometry.physical_point(origin_screen);
        let location = Point::<i32, Physical>::from((
            physical_origin.x.round() as i32,
            physical_origin.y.round() as i32,
        ));
        let scale = entry.placement.world_scale * camera.zoom() * output_scale;
        if !scale.is_finite() || scale <= 0.0 {
            continue;
        }
        let window_elements = surfaces.render_elements(
            entry.id,
            renderer,
            location,
            Scale::from(scale),
            1.0,
            Kind::Unspecified,
        );
        elements.extend(window_elements.into_iter().map(SceneRenderElement::Wayland));
    }

    let result = tracker
        .render_output(renderer, framebuffer, age, &elements, clear_color)
        .map_err(|err| RenderSceneError {
            message: format!("render_output failed: {err}"),
        })?;
    let damaged = result.damage.is_some();
    let RenderOutputResult { sync, .. } = result;
    Ok(RenderOutcome { damaged, sync })
}

/// Convenience helper used by overlays/tests: screen logical point from a world point.
pub fn world_to_screen_checked(
    camera: &Camera,
    world: crate::core::WorldPos,
    geometry: &OutputGeometry,
) -> Option<ScreenPos> {
    camera.world_to_screen(world, geometry.viewport())
}
