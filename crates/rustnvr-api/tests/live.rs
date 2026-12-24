//! Live WebSocket over a real TCP connection.
#![allow(clippy::unwrap_used, missing_docs)]

use bytes::Bytes;
use futures::StreamExt as _;
use rustnvr_api::{ApiServer, ApiState, CameraSource, LiveSettings};
use rustnvr_core::events::event_bus;
use rustnvr_core::{CameraId, VideoCodec, VideoFrame, VideoParams};
use rustnvr_stream::FrameFanout;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

fn params() -> Arc<VideoParams> {
    let mut entry = vec![0, 0, 0, 16];
    entry.extend_from_slice(b"avc1");
    entry.extend_from_slice(&[0; 8]);
    Arc::new(VideoParams {
        codec: VideoCodec::H264,
        rfc6381_codec: "avc1.42C01E".into(),
        width: 320,
        height: 240,
        clock_rate: 90_000,
        sample_entry: Bytes::from(entry),
    })
}

fn frame(session: u64, seq: u64, params: &Arc<VideoParams>) -> VideoFrame {
    VideoFrame {
        session,
        seq,
        params: params.clone(),
        pts: seq as i64 * 9000,
        is_key: seq.is_multiple_of(10),
        wall_time: SystemTime::now(),
        loss: 0,
        audio: None,
        data: Bytes::from(vec![0xab; 50]),
    }
}

async fn start(live: bool) -> (ApiServer, FrameFanout) {
    let mut fanout = FrameFanout::new();
    let tap = fanout.live_tap();
    let cameras = vec![CameraSource {
        id: CameraId::new("cam").unwrap(),
        name: None,
        enabled: true,
        paused: false,
        night: None,
        recording_enabled: false,
        has_sub_stream: false,
        endpoint: "rtsp://x:554".into(),
        stream: None,
        recorders: Vec::new(),
        record_destinations: Vec::new(),
        live: live.then_some(tap),
        sub_stream: None,
        live_sub: None,
        edit: None,
        motion_enabled: false,
        record_audio: true,
        privacy_masks: Vec::new(),
        ptz: false,
        record_mode: Default::default(),
        retention: Default::default(),
        motion: None,
        motion_off_schedule: false,
    }];
    let state = ApiState::new(
        cameras,
        std::env::temp_dir(),
        event_bus(8),
        None,
        LiveSettings::default(),
    );
    let server = ApiServer::start("127.0.0.1:0".parse().unwrap(), state, "/nonexistent".into())
        .await
        .unwrap();
    (server, fanout)
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn next(ws: &mut Ws) -> Message {
    timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

fn fourcc(m: &Message) -> [u8; 4] {
    let Message::Binary(b) = m else {
        panic!("expected binary, got {m:?}");
    };
    b[4..8].try_into().unwrap()
}

#[tokio::test]
async fn streams_fmp4_from_the_last_key_frame() {
    let (server, mut fanout) = start(true).await;
    let p = params();
    // Frames published before the viewer joins: it must start at key frame 10.
    for seq in 0..15 {
        fanout.send(&frame(1, seq, &p));
    }
    let url = format!("ws://{}/api/v1/cameras/cam/live", server.local_addr());
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();

    let Message::Text(init) = next(&mut ws).await else {
        panic!("expected init message");
    };
    let init: serde_json::Value = serde_json::from_str(&init).unwrap();
    assert_eq!(init["type"], "init");
    assert_eq!(init["codec"], "avc1.42C01E");
    assert_eq!(fourcc(&next(&mut ws).await), *b"ftyp");
    // Frames 10..=13 are sent immediately (14 waits for its successor).
    for _ in 10..14 {
        assert_eq!(fourcc(&next(&mut ws).await), *b"moof");
    }
    fanout.send(&frame(1, 15, &p));
    assert_eq!(fourcc(&next(&mut ws).await), *b"moof");

    // A new session (camera reconnected) closes the socket for a fresh start.
    fanout.send(&frame(2, 0, &p));
    let Message::Close(Some(close)) = next(&mut ws).await else {
        panic!("expected close");
    };
    assert_eq!(close.reason.as_str(), "new session");
    server.shutdown().await;
}

#[tokio::test]
async fn rejects_cameras_without_live_frames() {
    let (server, _fanout) = start(false).await;
    for path in ["cam", "unknown"] {
        let url = format!("ws://{}/api/v1/cameras/{path}/live", server.local_addr());
        let err = tokio_tungstenite::connect_async(url).await.unwrap_err();
        assert!(err.to_string().contains("404"), "{err}");
    }
    server.shutdown().await;
}

fn ffmpeg_available() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Serves a real H.265 stream (mock RTSP camera) through a live tap.
async fn h265_source(settings: LiveSettings) -> (ApiServer, tokio::task::JoinHandle<()>) {
    use rustnvr_stream::{RtspSession, SessionOptions};
    use rustnvr_testkit::{Fixture, MockRtspServer, MockServerConfig};
    let mut cfg = MockServerConfig::new(Fixture::h265());
    cfg.frame_interval = Duration::from_millis(100); // real time, 10 fps
    let camera = MockRtspServer::start(cfg).await.unwrap();
    let mut fanout = FrameFanout::new();
    let tap = fanout.live_tap();
    let target = rustnvr_core::RtspTarget::parse(&camera.url(), None, None).unwrap();
    let feeder = tokio::spawn(async move {
        let _camera = camera;
        let mut session = RtspSession::connect(&target, &SessionOptions::default(), 1)
            .await
            .unwrap();
        while let Ok(frame) = session.next_frame().await {
            fanout.send(&frame);
        }
    });
    let cameras = vec![CameraSource {
        id: CameraId::new("cam").unwrap(),
        name: None,
        enabled: true,
        paused: false,
        night: None,
        recording_enabled: false,
        has_sub_stream: false,
        endpoint: "rtsp://x:554".into(),
        stream: None,
        recorders: Vec::new(),
        record_destinations: Vec::new(),
        live: Some(tap),
        sub_stream: None,
        live_sub: None,
        edit: None,
        motion_enabled: false,
        record_audio: true,
        privacy_masks: Vec::new(),
        ptz: false,
        record_mode: Default::default(),
        retention: Default::default(),
        motion: None,
        motion_off_schedule: false,
    }];
    let state = ApiState::new(cameras, std::env::temp_dir(), event_bus(8), None, settings);
    let server = ApiServer::start("127.0.0.1:0".parse().unwrap(), state, "/nonexistent".into())
        .await
        .unwrap();
    (server, feeder)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn converts_h265_to_h264_on_request() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg not found: skipping conversion test");
        return;
    }
    let (server, feeder) = h265_source(LiveSettings::default()).await;
    // Let the source start so that the conversion has a key frame to begin with.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let url = format!(
        "ws://{}/api/v1/cameras/cam/live?transcode=h264",
        server.local_addr()
    );
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let started = std::time::Instant::now();
    let Message::Text(init) = next(&mut ws).await else {
        panic!("expected init message");
    };
    let first_frame_ms = started.elapsed().as_millis();
    let init: serde_json::Value = serde_json::from_str(&init).unwrap();
    assert!(
        init["codec"].as_str().unwrap().starts_with("avc1."),
        "{init}"
    );
    assert_eq!(
        (init["width"].as_u64(), init["height"].as_u64()),
        (Some(320), Some(240))
    );

    // Collect the converted stream and check that FFmpeg decodes it.
    let mut file = Vec::new();
    let Message::Binary(b) = next(&mut ws).await else {
        panic!("expected init segment")
    };
    assert_eq!(&b[4..8], b"ftyp");
    file.extend_from_slice(&b);
    for _ in 0..20 {
        let m = next(&mut ws).await;
        assert_eq!(fourcc(&m), *b"moof");
        let Message::Binary(b) = m else {
            unreachable!()
        };
        file.extend_from_slice(&b);
    }
    let path = std::env::temp_dir().join(format!("rustnvr-transcode-{}.mp4", std::process::id()));
    std::fs::write(&path, &file).unwrap();
    let probe = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "stream=codec_name,nb_read_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(&path)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(
        probe.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&probe.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "h264,20");
    eprintln!("first converted frame after {first_frame_ms} ms");
    feeder.abort();
    server.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reports_missing_ffmpeg_to_the_viewer() {
    let settings = LiveSettings {
        ffmpeg: "/nonexistent/ffmpeg".into(),
        ..LiveSettings::default()
    };
    let (server, feeder) = h265_source(settings).await;
    let url = format!(
        "ws://{}/api/v1/cameras/cam/live?transcode=h264",
        server.local_addr()
    );
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let Message::Close(Some(close)) = next(&mut ws).await else {
        panic!("expected close");
    };
    assert!(
        close
            .reason
            .as_str()
            .starts_with("transcode: cannot start FFmpeg"),
        "{}",
        close.reason
    );
    feeder.abort();
    server.shutdown().await;
}

async fn whep(addr: std::net::SocketAddr, offer: &str) -> String {
    post_whep(addr, offer, "", "").await
}

async fn post_whep(addr: std::net::SocketAddr, offer: &str, query: &str, headers: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let request = format!(
        "POST /api/v1/cameras/cam/live/webrtc{query} HTTP/1.1\r\nHost: {addr}\r\n{headers}Content-Type: application/sdp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{offer}",
        offer.len()
    );
    timeout(Duration::from_secs(5), async {
        loop {
            let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
            socket.write_all(request.as_bytes()).await.unwrap();
            let mut response = String::new();
            socket.read_to_string(&mut response).await.unwrap();
            if !response.contains("no recent picture") {
                break response;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
}

const AVC_OFFER: &str = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\n\
        m=video 9 UDP/TLS/RTP/SAVPF 102\r\nc=IN IP4 0.0.0.0\r\na=mid:0\r\na=recvonly\r\n\
        a=ice-ufrag:test\r\na=ice-pwd:fixture-test-signaling-123\r\na=setup:actpass\r\na=rtcp-mux\r\n\
        a=fingerprint:sha-256 00:01:02:03:04:05:06:07:08:09:0A:0B:0C:0D:0E:0F:10:11:12:13:14:15:16:17:18:19:1A:1B:1C:1D:1E:1F\r\n\
        a=rtpmap:102 H264/90000\r\na=fmtp:102 level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f\r\n";

/// Exercise the actual WHEP handler with a camera fixture and a client
/// that only offers H.264. The response must not advertise HEVC.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn webrtc_h264_only_receiver_falls_back() {
    let (server, feeder) = h265_source(LiveSettings::default()).await;
    let addr = server.local_addr();
    let response = whep(addr, AVC_OFFER).await;
    feeder.abort();
    server.shutdown().await;
    assert!(response.starts_with("HTTP/1.1 201"), "{response}");
    assert!(response.contains("a=rtpmap:102 H264/90000"), "{response}");
    assert!(!response.contains("H265/90000"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mixed_hevc_avc_and_websocket_viewers_share_camera_limit() {
    if !ffmpeg_available() {
        return;
    }
    let (server, feeder) = h265_source(LiveSettings::default()).await;
    let addr = server.local_addr();
    let url = format!("ws://{addr}/api/v1/cameras/cam/live");
    let mut viewers = Vec::new();
    let hevc = AVC_OFFER.replace("SAVPF 102", "SAVPF 96 102")
        + "a=rtpmap:96 H265/90000\r\na=fmtp:96 level-id=180;profile-id=1;tier-flag=0\r\n";
    let direct = whep(addr, &hevc).await;
    assert!(direct.contains("a=rtpmap:96 H265/90000"), "{direct}");
    for _ in 0..6 {
        viewers.push(tokio_tungstenite::connect_async(&url).await.unwrap().0);
    }
    let response = whep(addr, AVC_OFFER).await;
    assert!(response.starts_with("HTTP/1.1 201"), "{response}");
    let denied = whep(addr, &hevc).await;
    assert!(
        denied.starts_with("HTTP/1.1 503") && denied.contains("at most 8"),
        "{denied}"
    );
    let response = whep(addr, AVC_OFFER).await;
    assert!(
        response.starts_with("HTTP/1.1 503") && response.contains("at most 8"),
        "{response}"
    );
    drop(viewers.pop());
    timeout(Duration::from_secs(3), async {
        loop {
            let response = whep(addr, AVC_OFFER).await;
            if response.starts_with("HTTP/1.1 201") {
                break;
            }
            assert!(response.contains("at most 8"), "{response}");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
    drop(viewers);
    feeder.abort();
    server.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn eighth_viewer_can_replace_unconnected_hevc_once() {
    if !ffmpeg_available() {
        return;
    }
    let (server, feeder) = h265_source(LiveSettings::default()).await;
    let addr = server.local_addr();
    let url = format!("ws://{addr}/api/v1/cameras/cam/live");
    let mut viewers = Vec::new();
    for _ in 0..7 {
        viewers.push(tokio_tungstenite::connect_async(&url).await.unwrap().0);
    }
    let offer = AVC_OFFER.replace("SAVPF 102", "SAVPF 96 102")
        + "a=rtpmap:96 H265/90000\r\na=fmtp:96 level-id=180;profile-id=1;tier-flag=0\r\n";
    let direct = whep(addr, &offer).await;
    assert!(direct.contains("a=rtpmap:96 H265/90000"), "{direct}");
    // Deliberately never connect ICE, as when setRemoteDescription fails.
    let header = direct
        .lines()
        .find(|line| line.starts_with("x-rustnvr-replace:"))
        .unwrap();
    let header = format!("{header}\r\n");
    let query = "?transcode=h264";
    for (q, h) in [
        (query, "x-rustnvr-replace: unknown\r\n"),
        ("", header.as_str()),
    ] {
        let denied = post_whep(addr, &offer, q, h).await;
        assert!(denied.starts_with("HTTP/1.1 503"), "{denied}");
    }
    // A rejected replacement must neither evict the original eighth viewer
    // nor consume its ticket. Retry with the same ticket and a valid offer.
    let hevc_only = offer
        .replace("96 102", "96")
        .lines()
        .filter(|line| !line.starts_with("a=rtpmap:102") && !line.starts_with("a=fmtp:102"))
        .collect::<Vec<_>>()
        .join("\r\n")
        + "\r\n";
    for invalid in [
        hevc_only,
        offer.replace("a=recvonly", "a=sendonly"),
        offer.replace("packetization-mode=1", "packetization-mode=2"),
    ] {
        let rejected = post_whep(addr, &invalid, query, &header).await;
        assert!(
            rejected.starts_with("HTTP/1.1 400"),
            "{}",
            rejected.lines().next().unwrap()
        );
        let ninth = whep(addr, &offer).await;
        assert!(
            ninth.starts_with("HTTP/1.1 503"),
            "original viewer lost its slot"
        );
    }
    let fallback = post_whep(addr, &offer, query, &header).await;
    assert!(
        fallback.starts_with("HTTP/1.1 201") && fallback.contains("a=rtpmap:102 H264/90000"),
        "{fallback}"
    );
    assert!(!fallback.contains("H265/90000"));
    let replay = post_whep(addr, &offer, query, &header).await;
    assert!(replay.starts_with("HTTP/1.1 503"), "{replay}");
    drop(viewers);
    feeder.abort();
    server.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bundled_port_zero_video_works_without_transcoding() {
    let (server, feeder) = h265_source(LiveSettings {
        transcode: false,
        ..LiveSettings::default()
    })
    .await;
    let offer=AVC_OFFER.replace("BUNDLE 0","BUNDLE 0 1")
        .replace("m=video 9 UDP/TLS/RTP/SAVPF 102","m=audio 9 UDP/TLS/RTP/SAVPF 111")
        .replace("a=rtpmap:102", "a=rtpmap:111 opus/48000/2\r\nm=video 0 UDP/TLS/RTP/SAVPF 96 102\r\n\
            c=IN IP4 0.0.0.0\r\na=mid:1\r\na=bundle-only\r\na=recvonly\r\na=rtcp-mux\r\na=setup:actpass\r\n\
            a=rtpmap:96 H265/90000\r\na=fmtp:96 level-id=180;profile-id=1;tier-flag=0\r\na=rtpmap:102");
    let response = whep(server.local_addr(), &offer).await;
    assert!(
        response.starts_with("HTTP/1.1 201") && response.contains("a=rtpmap:96 H265/90000"),
        "{response}"
    );
    assert!(response.contains("a=group:BUNDLE 0 1") && response.contains("a=sendonly"));
    let rejected = whep(
        server.local_addr(),
        &offer
            .replace("BUNDLE 0 1", "BUNDLE 0")
            .replace("a=bundle-only\r\n", ""),
    )
    .await;
    assert!(!rejected.starts_with("HTTP/1.1 201"), "{rejected}");
    feeder.abort();
    server.shutdown().await;
}
