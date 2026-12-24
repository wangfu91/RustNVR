//! `/api/v1/cameras/{id}/live`: live video as fragmented MP4 over WebSocket,
//! for Media Source Extensions in the browser. No decoding, no re-encoding:
//! each received frame becomes one `moof` + `mdat` fragment.
//!
//! Protocol (server → client):
//! 1. text `{"type":"init","codec":"avc1.42C01F","width":1920,"height":1080}`;
//! 2. binary initialization segment (`ftyp` + `moov`);
//! 3. one binary fragment per frame, starting at a key frame.
//!
//! Query parameters:
//! * `stream=main|sub` — which camera stream (default: `sub` when configured,
//!   lighter to decode, otherwise `main`);
//! * `transcode=h264` — receive an H.264 conversion made by FFmpeg (see
//!   [`crate::transcode`]), for browsers that cannot decode the camera codec.
//!
//! The server closes the socket when the stream changes (reconnection,
//! new parameters) or when the client cannot keep up; the client reconnects.
//! It also closes it within [`crate::auth::RIGHTS_PERIOD`] when the account
//! may no longer see the camera (the reconnection then gets a 404).
//! A close reason starting with `transcode:` reports a conversion failure.

use crate::auth::Principal;
use crate::routes::ApiError;
use crate::state::ApiState;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse as _, Response};
use bytes::Bytes;
use rustnvr_core::{VideoCodec, VideoFrame};
use rustnvr_recorder::live_mux::{LiveMuxer, Push};
use rustnvr_stream::LiveTap;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::sync::{oneshot, watch};

/// Viewers per camera; each costs one copy of the stream on the network.
pub(crate) const MAX_VIEWERS_PER_CAMERA: usize = 8;

/// Reserve one slot per external viewer before starting any conversion.
/// WebSocket and WHEP share the same camera budget, including both streams.
#[derive(Default)]
pub(crate) struct ViewerLimits {
    cameras: Mutex<HashMap<String, Weak<Semaphore>>>,
    replacements: Mutex<HashMap<String, Replacement>>,
}

const REPLACE_HEADER: &str = "x-rustnvr-replace";
type Handoff = oneshot::Sender<OwnedSemaphorePermit>;

struct Replacement {
    camera: String,
    stream: &'static str,
    username: Option<String>,
    request: oneshot::Sender<Handoff>,
}

enum Admission<'a> {
    New(OwnedSemaphorePermit),
    Replace(&'a str),
}

impl ViewerLimits {
    // Check scope now, but consume the ticket only after successful negotiation.
    // No mutex is held across SDP negotiation or the handoff.
    fn admit<'a>(
        &self,
        token: Option<&'a str>,
        camera: &str,
        stream: &str,
        username: Option<&str>,
    ) -> Result<Admission<'a>, ApiError> {
        if let Some(token) = token {
            let map = self.replacements.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = map.get(token)
                && old.camera == camera
                && old.stream == stream
                && old.username.as_deref() == username
            {
                return Ok(Admission::Replace(token));
            }
        }
        self.reserve(camera).map(Admission::New)
    }

    fn reserve(&self, id: &str) -> Result<OwnedSemaphorePermit, ApiError> {
        let mut limits = self.cameras.lock().unwrap_or_else(|e| e.into_inner());
        limits.retain(|_, s| s.strong_count() > 0);
        let slots = limits.get(id).and_then(Weak::upgrade).unwrap_or_else(|| {
            let slots = Arc::new(Semaphore::new(MAX_VIEWERS_PER_CAMERA));
            limits.insert(id.to_owned(), Arc::downgrade(&slots));
            slots
        });
        slots.try_acquire_owned().map_err(|_| {
            ApiError::unavailable(format!(
                "at most {MAX_VIEWERS_PER_CAMERA} live viewers per camera"
            ))
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct LiveQuery {
    stream: Option<String>,
    transcode: Option<String>,
    /// `1`: include the sound of the camera, when it is recorded.
    audio: Option<String>,
}

pub(crate) async fn handler(
    State(state): State<Arc<ApiState>>,
    principal: Option<axum::Extension<Principal>>,
    Path(id): Path<String>,
    Query(q): Query<LiveQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let camera = state
        .camera(&id)
        .ok_or_else(|| ApiError::not_found(format!("no camera {id:?}")))?;
    let (source, stream) = match q.stream.as_deref() {
        None | Some("sub") if camera.live_sub.is_some() => (camera.live_sub.clone(), "sub"),
        // Without a sub stream, `sub` falls back to the main stream.
        None | Some("sub") | Some("main") => (camera.live.clone(), "main"),
        Some(other) => return Err(ApiError::bad_request(format!("unknown stream {other:?}"))),
    };
    let source =
        source.ok_or_else(|| ApiError::not_found(format!("camera {id:?} is not streaming")))?;
    let slot = state.viewers.reserve(&id)?;
    let (tap, failure) = match q.transcode.as_deref() {
        None => (source, None),
        Some("h264") => {
            if !state.live_settings().transcode {
                return Err(ApiError::unavailable(
                    "live H.264 conversion is disabled (live.transcode = false)",
                ));
            }
            let handle = state.transcoders.get_or_start(
                format!("{id}/{stream}"),
                source,
                state.live_settings(),
                state.shutdown.clone(),
            );
            (handle.tap, Some(handle.failure))
        }
        Some(other) => {
            return Err(ApiError::bad_request(format!(
                "unsupported transcode target {other:?}"
            )));
        }
    };
    // The converted stream keeps the sound (passed around FFmpeg); a camera
    // whose sound is not recorded is not heard live either.
    let audio = q.audio.as_deref() == Some("1") && camera.record_audio;
    let viewer = Viewer {
        who: principal.map(|p| p.0),
        camera: id,
    };
    Ok(ws.on_upgrade(move |socket| async move {
        let _slot = slot;
        client(state, tap, failure, socket, audio, viewer).await
    }))
}

/// Who watches which camera, to stop when the account loses it.
struct Viewer {
    who: Option<Principal>,
    camera: String,
}

impl Viewer {
    /// Resolves once the account may no longer see the camera.
    async fn withdrawn(&self, state: &ApiState, every: &mut tokio::time::Interval) {
        let Some(who) = &self.who else {
            return std::future::pending().await;
        };
        loop {
            every.tick().await;
            if !crate::auth::still_sees(state, who, &self.camera).await {
                return;
            }
        }
    }
}

async fn close(mut socket: WebSocket, reason: &str) {
    // WebSocket close reasons are limited to 123 bytes.
    let mut end = reason.len().min(120);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    let frame = CloseFrame {
        code: 1000,
        reason: reason[..end].to_owned().into(),
    };
    let _ = socket.send(Message::Close(Some(frame))).await;
}

/// Resolves with the error message once the conversion feeding this viewer failed.
async fn conversion_failure(failure: &mut Option<watch::Receiver<Option<String>>>) -> String {
    let Some(rx) = failure else {
        return std::future::pending().await;
    };
    loop {
        if let Some(reason) = rx.borrow_and_update().clone() {
            return reason;
        }
        if rx.changed().await.is_err() {
            return std::future::pending().await;
        }
    }
}

/// Sends `frame`, creating the muxer (and sending the init messages) at the first key frame.
/// Returns `Err(reason)` when the connection must end.
async fn forward(
    socket: &mut WebSocket,
    muxer: &mut Option<LiveMuxer>,
    frame: VideoFrame,
    audio: bool,
) -> Result<(), String> {
    let m = match muxer {
        Some(m) => m,
        None => {
            if !frame.is_key {
                return Ok(()); // wait for a decodable starting point
            }
            let m = if audio {
                LiveMuxer::with_audio(&frame)
            } else {
                LiveMuxer::new(&frame)
            };
            let p = &frame.params;
            // `codec` is the video codec (labels, conversion decision);
            // `codecs` is what the media source must accept.
            let init = serde_json::json!({
                "type": "init",
                "codec": p.rfc6381_codec,
                "codecs": m.codecs(),
                "audio": m.audio_codec(),
                "width": p.width,
                "height": p.height,
            });
            socket
                .send(Message::Text(init.to_string().into()))
                .await
                .map_err(|_| "send failed".to_owned())?;
            socket
                .send(Message::Binary(Bytes::from(m.init_segment())))
                .await
                .map_err(|_| "send failed".to_owned())?;
            muxer.insert(m)
        }
    };
    match m.push(frame) {
        Push::Nothing => Ok(()),
        Push::Fragment(bytes) => socket
            .send(Message::Binary(bytes))
            .await
            .map_err(|_| "send failed".to_owned()),
        Push::Reset(reason) => Err(reason.to_owned()),
    }
}

async fn client(
    state: Arc<ApiState>,
    tap: LiveTap,
    mut failure: Option<watch::Receiver<Option<String>>>,
    mut socket: WebSocket,
    audio: bool,
    viewer: Viewer,
) {
    let mut rights = tokio::time::interval(crate::auth::RIGHTS_PERIOD);
    rights.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first tick is now: the rights were just checked.
    rights.tick().await;
    let (backlog, mut rx) = tap.subscribe();
    let mut muxer = None;
    for frame in backlog {
        if let Err(reason) = forward(&mut socket, &mut muxer, frame, audio).await {
            return close(socket, &reason).await;
        }
    }
    loop {
        let outcome = tokio::select! {
            _ = state.shutdown.cancelled() => Err("server shutting down".to_owned()),
            reason = conversion_failure(&mut failure) => Err(reason),
            () = viewer.withdrawn(&state, &mut rights) => {
                tracing::info!(camera = %viewer.camera, "live view closed: access withdrawn");
                Err("access to this camera withdrawn".to_owned())
            }
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => Ok(()),
            },
            frame = rx.recv() => match frame {
                Ok(frame) => forward(&mut socket, &mut muxer, frame, audio).await,
                // The client fell behind: restart it from a key frame.
                Err(RecvError::Lagged(_)) => Err("viewer too slow".to_owned()),
                Err(RecvError::Closed) => Err("stream stopped".to_owned()),
            },
        };
        if let Err(reason) = outcome {
            tracing::debug!(reason, "closing live viewer");
            return close(socket, &reason).await;
        }
    }
}

/// Addresses of this machine a viewer at `client` can reach (ICE host
/// candidates): the interface routing to the client, and the one routing to
/// the outside (local network address), without sending anything.
fn host_ips(client: std::net::IpAddr) -> Vec<std::net::IpAddr> {
    let route = |to: std::net::IpAddr| -> Option<std::net::IpAddr> {
        let bind: std::net::IpAddr = if to.is_ipv6() {
            std::net::Ipv6Addr::UNSPECIFIED.into()
        } else {
            std::net::Ipv4Addr::UNSPECIFIED.into()
        };
        let s = std::net::UdpSocket::bind((bind, 0)).ok()?;
        s.connect((to, 9)).ok()?;
        Some(s.local_addr().ok()?.ip())
    };
    let mut ips = Vec::new();
    for target in [client, std::net::IpAddr::from([192, 0, 2, 1])] {
        if let Some(ip) = route(target)
            && !ip.is_unspecified()
            && !ips.contains(&ip)
        {
            ips.push(ip);
        }
    }
    ips
}

/// `POST /cameras/{id}/live/webrtc?stream=main|sub` (WHEP): SDP offer in the
/// body, SDP answer in the response. H.264 cameras are sent as is; H.265
/// cameras pass through for compatible receivers, otherwise convert to H.264.
pub(crate) async fn webrtc(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(q): Query<LiveQuery>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    principal: Option<axum::Extension<Principal>>,
    headers: axum::http::HeaderMap,
    offer: String,
) -> Result<Response, ApiError> {
    let camera = state
        .camera(&id)
        .ok_or_else(|| ApiError::not_found(format!("no camera {id:?}")))?;
    let (source, stream) = match q.stream.as_deref() {
        None | Some("sub") if camera.live_sub.is_some() => (camera.live_sub.clone(), "sub"),
        None | Some("sub") | Some("main") => (camera.live.clone(), "main"),
        Some(other) => return Err(ApiError::bad_request(format!("unknown stream {other:?}"))),
    };
    let source =
        source.ok_or_else(|| ApiError::not_found(format!("camera {id:?} is not streaming")))?;
    let username = principal.as_ref().and_then(|p| p.0.username.as_deref());
    let replace = if q.transcode.as_deref() == Some("h264") {
        headers.get(REPLACE_HEADER).and_then(|v| v.to_str().ok())
    } else {
        None
    };
    let admission = state.viewers.admit(replace, &id, stream, username)?;
    let params = source
        .latest_params()
        .ok_or_else(|| ApiError::unavailable("no recent picture from the camera"))?;
    let direct = (params.codec == VideoCodec::H265 && q.transcode.as_deref() != Some("h264"))
        .then_some(params.sample_entry.as_ref());
    let prepared = rustnvr_webrtc::prepare(&offer, direct, &host_ips(peer.ip()))
        .await
        .map_err(ApiError::bad_request)?;
    let codec = prepared.codec();
    if params.codec != codec && !state.live_settings().transcode {
        return Err(ApiError::unavailable(
            "This receiver needs H.264: enable live.transcode for this H.265 camera",
        ));
    }
    // Retire the old session only once the replacement is ready. If the
    // previous viewer already left, use the normal admission limit.
    let slot = match admission {
        Admission::New(slot) => slot,
        Admission::Replace(token) => {
            let old = state
                .viewers
                .replacements
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(token);
            let (send, receive) = oneshot::channel();
            if let Some(old) = old
                && old.request.send(send).is_ok()
                && let Ok(slot) = receive.await
            {
                slot
            } else {
                state.viewers.reserve(&id)?
            }
        }
    };
    let tap = if params.codec == codec {
        source
    } else {
        state
            .transcoders
            .get_or_start(
                format!("{id}/{stream}"),
                source,
                state.live_settings(),
                state.shutdown.clone(),
            )
            .tap
    };
    let session = state.shutdown.child_token();
    let (answer, run) = prepared.into_session(tap, session.clone());
    let mut response = (
        axum::http::StatusCode::CREATED,
        [(axum::http::header::CONTENT_TYPE, "application/sdp")],
        answer,
    )
        .into_response();
    if codec == VideoCodec::H265 {
        let (token, _) = crate::auth::new_token().map_err(ApiError::internal)?;
        response.headers_mut().insert(
            REPLACE_HEADER,
            token
                .parse()
                .map_err(|_| ApiError::internal("invalid replacement header".to_owned()))?,
        );
        let (request, receive) = oneshot::channel();
        let replacement = Replacement {
            camera: id.clone(),
            stream,
            username: username.map(str::to_owned),
            request,
        };
        state
            .viewers
            .replacements
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(token.clone(), replacement);
        let state = state.clone();
        let ended = session.clone();
        tokio::spawn(async move {
            // select drops the old sender before we transfer its permit. There
            // is no release/reacquire race with a ninth viewer.
            let handoff = tokio::select! {
                ()=run=>None,
                Ok(request)=receive=>Some(request),
            };
            ended.cancel();
            state
                .viewers
                .replacements
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&token);
            if let Some(send) = handoff {
                let _ = send.send(slot);
            }
        });
    } else {
        tokio::spawn(async move {
            let _slot = slot;
            run.await;
        });
    }
    // Ended within a few seconds when the account loses the camera; the
    // watch stops with the session (its token is cancelled when it ends).
    if principal.is_some() {
        let viewer = Viewer {
            who: principal.map(|p| p.0),
            camera: id,
        };
        let state = state.clone();
        tokio::spawn(async move {
            let mut rights = tokio::time::interval(crate::auth::RIGHTS_PERIOD);
            rights.tick().await;
            tokio::select! {
                () = session.cancelled() => {}
                () = viewer.withdrawn(&state, &mut rights) => {
                    tracing::info!(camera = %viewer.camera, "WebRTC view closed: access withdrawn");
                    session.cancel();
                }
            }
        });
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_is_scoped_and_preflight_does_not_consume_it() {
        let limits = ViewerLimits::default();
        let slots: Vec<_> = (0..MAX_VIEWERS_PER_CAMERA)
            .map(|_| limits.reserve("cam").ok().expect("slot"))
            .collect();
        let (request, _rx) = oneshot::channel();
        limits.replacements.lock().expect("lock").insert(
            "ticket".into(),
            Replacement {
                camera: "cam".into(),
                stream: "main",
                username: Some("alice".into()),
                request,
            },
        );
        let admit = |cam: &str, stream: &str, user: &str| {
            limits.admit(Some("ticket"), cam, stream, Some(user))
        };
        assert!(matches!(
            admit("other", "main", "alice"),
            Ok(Admission::New(_))
        ));
        assert!(admit("cam", "sub", "alice").is_err());
        assert!(admit("cam", "main", "bob").is_err());
        // An unsuccessful SDP attempt must leave the ticket available.
        for _ in 0..2 {
            assert!(matches!(
                admit("cam", "main", "alice"),
                Ok(Admission::Replace("ticket"))
            ));
        }
        drop(slots);
    }
}
