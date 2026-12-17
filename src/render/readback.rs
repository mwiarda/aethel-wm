use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTarget};
use smithay::backend::renderer::{ExportMem, TextureMapping};
use smithay::utils::{Buffer as BufferCoord, Rectangle, Size};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameFormat {
    /// Top-down rows of R, G, B, A bytes (memory order of `Fourcc::Abgr8888` on little-endian).
    Rgba8,
}

/// Owned, top-down CPU frame handed to the streaming encoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub format: FrameFormat,
    pub stride: u32,
    pub bytes: Vec<u8>,
}

pub fn readback_frame(
    renderer: &mut GlesRenderer,
    framebuffer: &GlesTarget<'_>,
    width: i32,
    height: i32,
) -> Result<Frame, String> {
    if width <= 0 || height <= 0 {
        return Err("invalid readback size".into());
    }
    let region = Rectangle::<i32, BufferCoord>::from_size(Size::from((width, height)));
    let mapping = renderer
        .copy_framebuffer(framebuffer, region, Fourcc::Abgr8888)
        .map_err(|err| format!("copy_framebuffer failed: {err:?}"))?;
    // Smithay's GlesMapping reports flipped() == true for its lower-left
    // origin, while our offscreen render target and readback path already
    // produce top-down rows in the mapping (verified with a windowed test
    // pattern); copy rows in mapping order without reversing.
    let _flipped = mapping.flipped();
    let row_bytes = (width as usize).saturating_mul(4);
    let height_u = height as usize;
    let needed = row_bytes.saturating_mul(height_u);
    let mut bytes = Vec::with_capacity(needed);
    {
        let slice = renderer
            .map_texture(&mapping)
            .map_err(|err| format!("map_texture failed: {err:?}"))?;
        if slice.len() < needed {
            return Err(format!(
                "readback mapping too small: {} < {}",
                slice.len(),
                needed
            ));
        }
        bytes.extend_from_slice(&slice[..needed]);
    }
    drop(mapping);
    Ok(Frame {
        width: width as u32,
        height: height as u32,
        format: FrameFormat::Rgba8,
        stride: row_bytes as u32,
        bytes,
    })
}
