//! Per-session WebRTC + VP8 worker thread.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use str0m::change::{SdpAnswer, SdpOffer};
use str0m::format::Codec;
use str0m::media::{MediaKind, MediaTime};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc};
use tokio::sync::oneshot;

use crate::render::readback::Frame;
use crate::streaming::bridge::{FromWorker, ToWorker};
use crate::streaming::encode::{Vp8VideoEncoder, VideoEncoder};
use crate::streaming::protocol::parse_remote_input;

pub fn spawn_worker(
    offer: SdpOffer,
    host_ip: Ipv4Addr,
    reply: oneshot::Sender<Result<SdpAnswer, String>>,
    to_worker: Receiver<ToWorker>,
    from_worker: Sender<FromWorker>,
) -> std::io::Result<()> {
    let panic_sender = from_worker.clone();
    std::thread::Builder::new()
        .name("spatial-stream-session".into())
        .spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                run_worker(offer, host_ip, reply, to_worker, from_worker)
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(reason)) => {
                    tracing::warn!(%reason, "stream session ended");
                    let _ = panic_sender.send(FromWorker::SessionEnded { reason });
                }
                Err(_) => {
                    tracing::error!("stream session worker panicked; ending session");
                    let _ = panic_sender.send(FromWorker::SessionEnded {
                        reason: "worker panic".into(),
                    });
                }
            }
        })
        .map(|_handle| ())
}

fn run_worker(
    offer: SdpOffer,
    host_ip: Ipv4Addr,
    reply: oneshot::Sender<Result<SdpAnswer, String>>,
    to_worker: Receiver<ToWorker>,
    from_worker: Sender<FromWorker>,
) -> Result<(), String> {
    let socket = UdpSocket::bind((host_ip, 0))
        .or_else(|_| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)))
        .map_err(|err| format!("failed to bind session UDP socket: {err}"))?;
    let local_port = socket
        .local_addr()
        .map_err(|err| format!("failed to read UDP local address: {err}"))?
        .port();
    let candidate_addr = SocketAddr::new(std::net::IpAddr::V4(host_ip), local_port);
    let candidate = Candidate::host(candidate_addr, "udp")
        .map_err(|err| format!("invalid host candidate {candidate_addr}: {err:?}"))?;

    let mut rtc = Rtc::builder().build(Instant::now());
    if rtc.add_local_candidate(candidate).is_none() {
        let message = "str0m rejected host candidate".to_string();
        let _ = reply.send(Err(message.clone()));
        return Err(message);
    }
    let answer = match rtc.sdp_api().accept_offer(offer) {
        Ok(answer) => answer,
        Err(err) => {
            let message = format!("offer rejected: {err:?}");
            let _ = reply.send(Err(message.clone()));
            return Err(message);
        }
    };
    if reply.send(Ok(answer)).is_err() {
        tracing::warn!("signaling receiver dropped before SDP answer was delivered");
        return Ok(());
    }

    let mut video_mid = None;
    let mut connected = false;
    let mut force_keyframe = true;
    let mut encoder: Option<Vp8VideoEncoder> = None;
    let mut rtp_tick: u64 = 0;
    let mut socket_buf = vec![0u8; 65_536];

    loop {
        let rtc_timeout = loop {
            match rtc
                .poll_output()
                .map_err(|err| format!("str0m poll_output failed: {err:?}"))?
            {
                Output::Transmit(transmit) => {
                    if let Err(err) = socket.send_to(&transmit.contents, transmit.destination) {
                        tracing::warn!(?err, "UDP transmit failed");
                    }
                }
                Output::Timeout(timeout) => break timeout,
                Output::Event(event) => match event {
                    Event::MediaAdded(added) if added.kind == MediaKind::Video => {
                        video_mid = Some(added.mid);
                        tracing::info!("negotiated video media");
                    }
                    Event::IceConnectionStateChange(state) => {
                        tracing::info!(?state, "ICE state changed");
                        if state.is_connected() && !connected {
                            connected = true;
                            force_keyframe = true;
                            let _ = from_worker.send(FromWorker::RenderRequest);
                        } else if state.is_disconnected() {
                            return Err(format!("ICE connection {state:?}"));
                        }
                    }
                    Event::KeyframeRequest(req) => {
                        tracing::debug!(?req, "browser requested keyframe");
                        force_keyframe = true;
                        let _ = from_worker.send(FromWorker::RenderRequest);
                    }
                    Event::ChannelData(data) => {
                        if data.binary {
                            continue;
                        }
                        if let Some(input) = parse_remote_input(&data.data) {
                            let _ = from_worker.send(FromWorker::Input(input));
                        } else {
                            tracing::debug!(len = data.data.len(), "dropped invalid remote input");
                        }
                    }
                    Event::ChannelOpen(_id, label) => {
                        tracing::info!(%label, "browser data channel opened");
                    }
                    Event::Closed => return Err("RTC closed".into()),
                    _ => {}
                },
            }
        };

        if !rtc.is_alive() {
            return Ok(());
        }

        // Process at most one calloop frame per outer iteration so every RTC
        // mutation is followed by draining poll_output to Timeout.
        match to_worker.try_recv() {
            Ok(ToWorker::Shutdown) => return Ok(()),
            Ok(ToWorker::Frame(frame)) => {
                handle_frame(
                    &mut rtc,
                    &mut encoder,
                    &mut connected,
                    &mut force_keyframe,
                    &mut rtp_tick,
                    video_mid,
                    frame,
                    &from_worker,
                )?;
                continue;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return Ok(()),
        }

        let now = Instant::now();
        if now >= rtc_timeout {
            rtc.handle_input(Input::Timeout(now))
                .map_err(|err| format!("str0m timeout handle failed: {err:?}"))?;
            continue;
        }
        let wait = (rtc_timeout - now)
            .min(Duration::from_millis(5))
            .max(Duration::from_millis(1));
        socket
            .set_read_timeout(Some(wait))
            .map_err(|err| format!("failed to set UDP read timeout: {err}"))?;
        let input = match socket.recv_from(&mut socket_buf) {
            Ok((n, source)) => {
                let destination = socket
                    .local_addr()
                    .map_err(|err| format!("failed to read UDP local address: {err}"))?;
                let contents = socket_buf[..n]
                    .try_into()
                    .map_err(|err| format!("failed to parse UDP datagram: {err:?}"))?;
                Input::Receive(
                    Instant::now(),
                    Receive {
                        proto: Protocol::Udp,
                        source,
                        destination,
                        contents,
                    },
                )
            }
            Err(err) => match err.kind() {
                ErrorKind::WouldBlock | ErrorKind::TimedOut => Input::Timeout(Instant::now()),
                _ => return Err(format!("UDP receive failed: {err}")),
            },
        };
        rtc.handle_input(input)
            .map_err(|err| format!("str0m handle_input failed: {err:?}"))?;
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_frame(
    rtc: &mut Rtc,
    encoder: &mut Option<Vp8VideoEncoder>,
    connected: &mut bool,
    force_keyframe: &mut bool,
    rtp_tick: &mut u64,
    video_mid: Option<str0m::media::Mid>,
    frame: Frame,
    from_worker: &Sender<FromWorker>,
) -> Result<(), String> {
    if !*connected {
        let _ = from_worker.send(FromWorker::FrameSlotFree);
        return Ok(());
    }
    let Some(mid) = video_mid else {
        let _ = from_worker.send(FromWorker::FrameSlotFree);
        return Ok(());
    };

    if encoder.is_none() {
        *encoder = Some(Vp8VideoEncoder::new(frame.width, frame.height)?);
    }
    let Some(enc) = encoder.as_mut() else {
        return Err("encoder unexpectedly missing".into());
    };
    let encoded = enc.encode(&frame, *force_keyframe)?;
    let Some(encoded) = encoded else {
        let _ = from_worker.send(FromWorker::FrameSlotFree);
        return Ok(());
    };

    let wrote = (|| -> Result<(), String> {
        let Some(writer) = rtc.writer(mid) else {
            return Ok(());
        };
        let params: Vec<_> = writer
            .payload_params()
            .map(|p| (p.pt(), p.resend(), p.spec().codec))
            .collect();
        tracing::debug!(?params, "negotiated writer payload params");
        let Some(pt) = writer
            .payload_params()
            .find(|params| params.spec().codec == Codec::Vp8 && params.resend().is_none())
            .or_else(|| {
                writer
                    .payload_params()
                    .find(|params| params.spec().codec == Codec::Vp8)
            })
            .map(|params| params.pt())
        else {
            tracing::warn!("no negotiated VP8 payload type for video m-line");
            return Ok(());
        };
        let wallclock = Instant::now();
        let media_time = MediaTime::from_90khz(*rtp_tick);
        let frame_bytes = encoded.data.len();
        let keyframe = encoded.keyframe;
        writer
            .write(pt, wallclock, media_time, encoded.data)
            .map_err(|err| format!("str0m write failed: {err:?}"))?;
        if keyframe {
            tracing::info!(frame_bytes, "sent VP8 keyframe");
        } else {
            tracing::debug!(frame_bytes, "sent VP8 delta frame");
        }
        *rtp_tick = rtp_tick.wrapping_add(3000);
        if encoded.keyframe {
            *force_keyframe = false;
        }
        Ok(())
    })();
    let _ = from_worker.send(FromWorker::FrameSlotFree);
    wrote
}
