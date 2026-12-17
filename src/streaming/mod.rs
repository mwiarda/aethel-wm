//! Feature-gated streaming service: signaling HTTP(S) server, tokio runtime,
//! and per-session worker handoff. Only this module owns tokio/network state.

pub mod bridge;
pub mod encode;
pub mod protocol;
pub mod session;

use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use str0m::change::{SdpAnswer, SdpOffer};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt;

use crate::streaming::bridge::{FromWorker, ToWorker};

pub const PAGE_HTML: &str = include_str!("page.html");
pub const MAX_OFFER_BYTES: usize = 64 * 1024;

pub struct StreamingService {
    _runtime: tokio::runtime::Runtime,
    events_rx: Receiver<ServiceEvent>,
    host_ip: Ipv4Addr,
    listen_url: String,
}

pub enum ServiceEvent {
    Offer {
        offer: SdpOffer,
        reply: oneshot::Sender<Result<SdpAnswer, String>>,
    },
}

#[derive(Clone)]
struct AppState {
    events_tx: mpsc::Sender<ServiceEvent>,
}

impl StreamingService {
    /// Start the minimal signaling server. Loopback uses plain HTTP; LAN mode
    /// serves self-signed HTTPS and requires a non-loopback host IPv4.
    pub fn start(lan: bool, port: u16, host_ip: Option<Ipv4Addr>) -> Result<Self, String> {
        let host_ip = host_ip
            .or_else(detect_host_ipv4)
            .unwrap_or(Ipv4Addr::LOCALHOST);
        if lan && host_ip.is_loopback() {
            tracing::warn!(
                host = %host_ip,
                "LAN mode selected a loopback host IP; specify --host-ip explicitly"
            );
        }
        let bind_addr = if lan {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)
        } else {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
        };

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|err| format!("failed to create streaming tokio runtime: {err}"))?;

        let (events_tx, events_rx) = mpsc::channel();
        let state = AppState { events_tx };

        let app = Router::new()
            .route("/", get(index))
            .route("/offer", post(offer))
            .layer(DefaultBodyLimit::max(MAX_OFFER_BYTES))
            .with_state(state);

        let listener = runtime
            .block_on(TcpListener::bind(bind_addr))
            .map_err(|err| format!("failed to bind signaling server on {bind_addr}: {err}"))?;
        let actual_port = listener
            .local_addr()
            .map_err(|err| format!("failed to read signaling listen address: {err}"))?
            .port();

        let tls = if lan {
            Some(build_tls_acceptor(host_ip)?)
        } else {
            None
        };
        let scheme = if lan { "https" } else { "http" };
        let display_host = if lan {
            host_ip.to_string()
        } else {
            "127.0.0.1".to_string()
        };
        let listen_url = format!("{scheme}://{display_host}:{actual_port}/");

        spawn_server(&runtime, listener, app, tls);

        Ok(Self {
            _runtime: runtime,
            events_rx,
            host_ip,
            listen_url,
        })
    }

    pub fn listen_url(&self) -> &str {
        &self.listen_url
    }

    pub fn host_ip(&self) -> Ipv4Addr {
        self.host_ip
    }

    pub fn try_recv_event(&self) -> Option<ServiceEvent> {
        self.events_rx.try_recv().ok()
    }

    /// Spawn the dedicated per-session worker thread for an accepted offer.
    pub fn spawn_worker(
        &self,
        offer: SdpOffer,
        reply: oneshot::Sender<Result<SdpAnswer, String>>,
        to_worker_rx: Receiver<ToWorker>,
        from_worker_tx: mpsc::Sender<FromWorker>,
    ) -> Result<(), String> {
        session::spawn_worker(offer, self.host_ip, reply, to_worker_rx, from_worker_tx)
            .map_err(|err| format!("failed to spawn stream session worker: {err}"))
    }

}


async fn index() -> impl IntoResponse {
    Html(PAGE_HTML)
}

async fn offer(State(state): State<AppState>, body: Bytes) -> Response {
    if body.len() > MAX_OFFER_BYTES {
        return (StatusCode::PAYLOAD_TOO_LARGE, "offer body too large").into_response();
    }
    let parsed: SdpOffer = match serde_json::from_slice(&body) {
        Ok(offer) => offer,
        Err(err) => {
            return (StatusCode::BAD_REQUEST, format!("invalid offer JSON: {err}")).into_response();
        }
    };
    let (reply_tx, reply_rx) = oneshot::channel();
    if state
        .events_tx
        .send(ServiceEvent::Offer {
            offer: parsed,
            reply: reply_tx,
        })
        .is_err()
    {
        return (StatusCode::SERVICE_UNAVAILABLE, "compositor is shutting down").into_response();
    }
    match tokio::time::timeout(Duration::from_secs(15), reply_rx).await {
        Ok(Ok(Ok(answer))) => Json(answer).into_response(),
        Ok(Ok(Err(err))) => (StatusCode::BAD_REQUEST, err).into_response(),
        Ok(Err(_)) => (StatusCode::SERVICE_UNAVAILABLE, "session setup cancelled").into_response(),
        Err(_) => (StatusCode::GATEWAY_TIMEOUT, "session setup timed out").into_response(),
    }
}

fn detect_host_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // UDP connect performs route selection without sending packets.
    socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

fn build_tls_acceptor(host_ip: Ipv4Addr) -> Result<TlsAcceptor, String> {
    let subject_names = vec![
        host_ip.to_string(),
        "localhost".to_string(),
        "127.0.0.1".to_string(),
    ];
    let rcgen::CertifiedKey { cert, key_pair } = rcgen::generate_simple_self_signed(subject_names)
        .map_err(|err| format!("failed to generate self-signed certificate: {err}"))?;
    let cert_der = cert.der().clone();
    let key_der = key_pair.serialize_der();
    let certs = vec![cert_der];
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(
        rustls::pki_types::PrivatePkcs8KeyDer::from(key_der),
    );
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|err| format!("failed to build rustls server config: {err}"))?;
    Ok(TlsAcceptor::from(std::sync::Arc::new(config)))
}

fn spawn_server(
    runtime: &tokio::runtime::Runtime,
    listener: TcpListener,
    app: Router,
    tls: Option<TlsAcceptor>,
) {
    runtime.spawn(async move {
        loop {
            let (stream, _peer) = match listener.accept().await {
                Ok(pair) => pair,
                Err(err) => {
                    tracing::warn!(?err, "signaling accept failed");
                    continue;
                }
            };
            let app = app.clone();
            let tls = tls.clone();
            tokio::spawn(async move {
                match tls {
                    Some(acceptor) => match acceptor.accept(stream).await {
                        Ok(tls_stream) => serve_connection(tls_stream, app).await,
                        Err(err) => tracing::debug!(?err, "TLS accept failed"),
                    },
                    None => serve_connection(stream, app).await,
                }
            });
        }
    });
}

async fn serve_connection<I>(io: I, app: Router)
where
    I: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let service = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
        let app = app.clone();
        async move {
            let req = req.map(axum::body::Body::new);
            app.oneshot(req)
                .await
                .map_err(|err: Infallible| match err {})
        }
    });
    let io = hyper_util::rt::TokioIo::new(io);
    if let Err(err) = hyper::server::conn::http1::Builder::new()
        .serve_connection(io, service)
        .await
    {
        tracing::debug!(?err, "signaling HTTP connection ended");
    }
}

