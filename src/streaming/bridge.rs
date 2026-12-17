//! Typed bridge messages between calloop and a stream session worker.

use crate::input::RemoteInput;
use crate::render::readback::Frame;

#[derive(Debug)]
pub enum ToWorker {
    /// Owned top-down CPU frame; sent only when the one-slot credit is free.
    Frame(Frame),
    Shutdown,
}

#[derive(Debug)]
pub enum FromWorker {
    /// Encoder has consumed/dropped the previous frame; calloop may send the next.
    FrameSlotFree,
    /// Ask calloop to render a fresh full frame (initial connection or keyframe demand).
    RenderRequest,
    /// Validated remote input to inject into the owning seat.
    Input(RemoteInput),
    /// Session terminated; calloop tears down its seat/output.
    SessionEnded { reason: String },
}
