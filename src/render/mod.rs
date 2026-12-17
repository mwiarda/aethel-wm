pub mod cursor;
pub mod geometry;
pub mod readback;
pub mod scene;

pub use cursor::{build_cursor_overlays, default_arrow_buffer, CursorSnapshot};
pub use geometry::OutputGeometry;
pub use readback::{readback_frame, Frame, FrameFormat};
pub use scene::{render_scene, RenderOutcome, RenderSceneError, SceneRenderElement, SceneSurfaceSource};
