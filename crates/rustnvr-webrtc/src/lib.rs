//! Live view over WebRTC (prototype): one H.264 or H.265 stream per viewer, sent with
//! str0m (sans-IO WebRTC) from a [`LiveTap`], without re-encoding.
//!
//! Signaling follows WHEP: the browser POSTs an SDP offer (receive-only
//! video), the server answers with its SDP and only host ICE candidates (no
//! STUN/TURN: the viewer must reach this machine directly, typically on the
//! local network). Each viewer gets its own UDP socket on an ephemeral port.
//!
//! When the receiver cannot decode the camera’s HEVC profile and level, the
//! caller passes the tap of the H.264 conversion. Sound when it is Opus (the
//! G.711 of cameras, converted by `rustnvr_stream::g711`) and the browser asks
//! for it; browsers take no AAC over WebRTC.

use rustnvr_core::{VideoCodec, VideoFrame};
use rustnvr_stream::{LiveTap, parameter_sets};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use str0m::change::SdpOffer;
use str0m::format::{Codec, PayloadParams};
use str0m::media::{Frequency, MediaKind, MediaTime, Mid, Pt};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig};
use tokio::net::UdpSocket;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;

/// A session that does not connect within this delay is dropped.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

fn annex_b_sets(sets: Vec<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    for nal in sets {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(nal);
    }
    out
}

/// Main profile, Main tier, four-byte NAL lengths and all three parameter sets.
fn hevc_config(entry: &[u8]) -> Option<(u8, Vec<u8>)> {
    let h = parameter_sets::child_box(entry, 78, b"hvcC")?;
    if *h.first()? != 1 || *h.get(1)? != 1 || h.get(21)? & 3 != 3 {
        return None;
    }
    let sets = parameter_sets::hevc(h)?;
    if sets.iter().any(|s| s.len() < 2)
        || !(32..=34).all(|ty| sets.iter().any(|s| (s[0] >> 1) & 63 == ty))
    {
        return None;
    }
    Some((h[12], annex_b_sets(sets)))
}

#[derive(Clone, Copy, Debug)]
struct Hevc {
    pt: Pt,
    resend: Option<Pt>,
    level: u8,
}

impl Hevc {
    fn from_payload(p: &PayloadParams) -> Option<Self> {
        let spec = p.spec();
        let ptl = spec.format.h265_profile_tier_level?;
        (spec.codec == Codec::H265
            && spec.clock_rate == Frequency::NINETY_KHZ
            && ptl.profile_id() == 1
            && ptl.tier_flag() == 0)
            .then_some(Self {
                pt: p.pt(),
                resend: p.resend(),
                level: ptl.level_id(),
            })
    }

    fn supports(self, level: u8) -> bool {
        (1..=180).contains(&level) && level <= self.level
    }

    fn parameter_sets(self, entry: &[u8]) -> Option<Vec<u8>> {
        let (level, sets) = hevc_config(entry)?;
        self.supports(level).then_some(sets)
    }
}

// Configure str0m with an exact offered level. Its default (180) may rank
// a lower, incompatible PT above a higher compatible one.
fn select_hevc(offer: &SdpOffer, entry: &[u8]) -> Option<Hevc> {
    // str0m's bundle_mids() is private. Read the parsed session attributes
    // only, matching complete MID tokens. Port zero alone does not reject a
    // secondary max-bundle line (RFC 8843).
    let bundle = offer
        .session
        .attrs
        .iter()
        .map(ToString::to_string)
        .find(|a| a.starts_with("a=group:BUNDLE "));
    let (level, _) = hevc_config(entry)?;
    let line = offer.media_lines.iter().find(|m| {
        m.typ.to_string() == "video"
            && m.direction().is_receiving()
            && (!m.disabled
                || (m.check_consistent().is_none()
                    && bundle.as_ref().is_some_and(|group| {
                        let mid = m.mid().to_string();
                        group.split_ascii_whitespace().skip(1).any(|id| id == mid)
                    })))
    })?;
    line.rtp_params()
        .iter()
        .filter(|p| line.pts.contains(&p.pt()))
        .filter_map(Hevc::from_payload)
        .filter(|p| p.supports(level))
        .min_by_key(|p| p.level)
}

/// Concatenated parameter sets (SPS, PPS) of an `avc1` sample entry, in
/// Annex B form, to send before each key frame.
pub fn h264_parameter_sets(sample_entry: &[u8]) -> Option<Vec<u8>> {
    parameter_sets::avc(sample_entry).map(annex_b_sets)
}

/// A length-prefixed (4 bytes) access unit converted to Annex B.
pub fn to_annex_b(mut data: &[u8], prefix: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(prefix.len() + data.len() + 16);
    out.extend_from_slice(prefix);
    while data.len() > 4 {
        let len = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
        let Some(nal) = data.get(4..4 + len) else {
            break;
        };
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(nal);
        data = &data[4 + len..];
    }
    out
}

// Keep one validated binding from the SDP answer through to the writer.
// An audio-only answer cannot be represented as a video session.
#[derive(Clone, Copy)]
enum Video {
    Avc(Mid, Pt),
    Hevc(Mid, Hevc),
}

impl Video {
    fn codec(self) -> VideoCodec {
        match self {
            Self::Avc(..) => VideoCodec::H264,
            Self::Hevc(..) => VideoCodec::H265,
        }
    }
}

/// A negotiated connection, before opening a camera or transcoder subscription.
pub struct Prepared {
    rtc: Rtc,
    sockets: Vec<Arc<UdpSocket>>,
    answer: String,
    video: Video,
}

/// Verify the actual negotiated payload before deciding whether to transcode.
pub async fn prepare(
    sdp: &str,
    hevc_entry: Option<&[u8]>,
    host_ips: &[IpAddr],
) -> Result<Prepared, String> {
    let parse = || SdpOffer::from_sdp_string(sdp).map_err(|e| format!("invalid SDP: {e}"));
    let mut offer = parse()?;
    if let Some(entry) = hevc_entry
        && let Some(selected) = select_hevc(&offer, entry)
    {
        if let Some(direct) = negotiate(offer, Some(selected), host_ips).await?
            && let Video::Hevc(_, h) = direct.video
            && h.pt == selected.pt
            && h.parameter_sets(entry).is_some()
        {
            return Ok(direct);
        }
        // str0m consumed the original offer during the unsuccessful HEVC attempt.
        offer = parse()?;
    }
    negotiate(offer, None, host_ips)
        .await?
        .ok_or_else(|| "no compatible H.264 video payload".to_owned())
}

async fn negotiate(
    offer: SdpOffer,
    selected: Option<Hevc>,
    host_ips: &[IpAddr],
) -> Result<Option<Prepared>, String> {
    let mut config = RtcConfig::new()
        .clear_codecs()
        .enable_h264(selected.is_none())
        .enable_opus(true, false);
    if let Some(p) = selected {
        config
            .codec_config()
            .add_h265(p.pt, p.resend, 1, 0, p.level);
    }
    let mut rtc = config.build(Instant::now());
    // One socket per address: str0m needs the exact local address of each
    // received packet, which a socket bound to 0.0.0.0 does not give.
    let mut sockets = Vec::new();
    let mut candidates = Vec::new();
    for ip in host_ips {
        let socket = UdpSocket::bind(SocketAddr::new(*ip, 0))
            .await
            .map_err(|e| format!("socket UDP {ip} : {e}"))?;
        let addr = socket.local_addr().map_err(|e| e.to_string())?;
        sockets.push(Arc::new(socket));
        let c = Candidate::host(addr, "udp").map_err(|e| format!("candidat ICE {addr} : {e}"))?;
        rtc.add_local_candidate(c);
        candidates.push(addr);
    }
    let answer = rtc
        .sdp_api()
        .accept_offer(offer)
        .map_err(|e| format!("offre refusée : {e}"))?;
    let video = answer
        .media_lines
        .iter()
        .filter(|m| !m.disabled && m.typ.to_string() == "video" && m.direction().is_sending())
        .find_map(|m| {
            let mid = m.mid();
            rtc.writer(mid)?
                .payload_params()
                .filter(|p| m.pts.contains(&p.pt()))
                .find_map(|p| {
                    if selected.is_some() {
                        Hevc::from_payload(p).map(|h| Video::Hevc(mid, h))
                    } else {
                        (p.spec().codec == Codec::H264
                            && p.spec().clock_rate == Frequency::NINETY_KHZ)
                            .then_some(Video::Avc(mid, p.pt()))
                    }
                })
        });
    tracing::debug!(?candidates, "WebRTC host candidates");
    Ok(video.map(|video| Prepared {
        rtc,
        sockets,
        answer: answer.to_sdp_string(),
        video,
    }))
}

impl Prepared {
    /// Video codec the sender will actually use.
    pub fn codec(&self) -> VideoCodec {
        self.video.codec()
    }
    /// The caller owns the session lifetime. Dropping the future stops
    /// the sender and its UDP readers before the viewer permit is reused.
    pub fn into_session(
        self,
        source: LiveTap,
        cancel: CancellationToken,
    ) -> (String, impl Future<Output = ()> + Send + 'static) {
        let codec = self.codec();
        let Self {
            rtc,
            sockets,
            answer,
            video,
        } = self;
        let session = async move {
            let _ended = cancel.clone().drop_guard();
            tracing::info!(%codec, "WebRTC viewer session starting");
            if let Err(e) = run(rtc, sockets, source, cancel, video).await {
                tracing::debug!(error = %e, "WebRTC session ended with an error");
            }
            tracing::info!("WebRTC viewer session ended");
        };
        (answer, session)
    }
}

struct Sender {
    video: Video,
    last_params: Option<Arc<rustnvr_core::VideoParams>>,
    prefix: Vec<u8>,
    skip_rasl: bool,
    /// Audio track and Opus payload type, when the browser asked for sound.
    audio_mid: Option<Mid>,
    audio_pt: Option<Pt>,
    connected: bool,
    /// Sending started (from a key frame).
    started: bool,
}

impl Sender {
    fn check_params(&mut self, params: &Arc<rustnvr_core::VideoParams>) -> Result<(), String> {
        if params.codec != self.video.codec() {
            return Err("camera codec changed".into());
        }
        if self
            .last_params
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, params) || old == params)
        {
            return Ok(());
        }
        // Validate changes before even a non-key frame and reuse the resulting
        // Annex B prefix until the camera changes its decoder configuration.
        self.prefix = match self.video {
            Video::Avc(..) => h264_parameter_sets(&params.sample_entry).unwrap_or_default(),
            Video::Hevc(_, h) => h
                .parameter_sets(&params.sample_entry)
                .ok_or("camera exceeds negotiated HEVC profile or level")?,
        };
        self.last_params = Some(params.clone());
        self.started = false;
        Ok(())
    }
}

async fn run(
    mut rtc: Rtc,
    sockets: Vec<Arc<UdpSocket>>,
    source: LiveTap,
    cancel: CancellationToken,
    video: Video,
) -> Result<(), String> {
    // Each socket forwards its datagrams with its own address.
    let (packets_tx, mut packets) =
        tokio::sync::mpsc::channel::<(Vec<u8>, SocketAddr, SocketAddr)>(256);
    let mut readers = tokio::task::JoinSet::new();
    for socket in &sockets {
        let (socket, tx) = (socket.clone(), packets_tx.clone());
        readers.spawn(async move {
            let local = socket.local_addr()?;
            let mut buf = vec![0u8; 2000];
            loop {
                let (n, from) = socket.recv_from(&mut buf).await?;
                if tx.send((buf[..n].to_vec(), from, local)).await.is_err() {
                    return Ok::<(), std::io::Error>(());
                }
            }
        });
    }
    drop(packets_tx);
    let (_, mut frames) = source.subscribe();
    let mut s = Sender {
        video,
        last_params: None,
        prefix: Vec::new(),
        skip_rasl: false,
        audio_mid: None,
        audio_pt: None,
        connected: false,
        started: false,
    };
    let started_at = Instant::now();

    loop {
        // Drain what str0m wants to do now.
        let deadline = loop {
            match rtc.poll_output().map_err(|e| e.to_string())? {
                Output::Timeout(t) => break t,
                Output::Transmit(t) => {
                    if let Some(s) = sockets
                        .iter()
                        .find(|s| s.local_addr().is_ok_and(|a| a == t.source))
                    {
                        let _ = s.send_to(&t.contents, t.destination).await;
                    }
                }
                Output::Event(e) => match e {
                    Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                        return Ok(());
                    }
                    Event::Connected => s.connected = true,
                    Event::MediaAdded(m) if m.kind == MediaKind::Audio => {
                        s.audio_mid = Some(m.mid);
                        s.audio_pt = rtc.writer(m.mid).and_then(|w| {
                            w.payload_params()
                                .find(|p| p.spec().codec == Codec::Opus)
                                .map(|p| p.pt())
                        });
                    }
                    _ => {}
                },
            }
        };
        if !rtc.is_alive() {
            return Ok(());
        }
        if !s.connected && started_at.elapsed() > CONNECT_TIMEOUT {
            return Err("viewer never connected".to_owned());
        }
        let wait = deadline.saturating_duration_since(Instant::now());
        tokio::select! {
            _ = cancel.cancelled() => {
                rtc.disconnect();
                return Ok(());
            }
            _ = tokio::time::sleep(wait) => {
                rtc.handle_input(Input::Timeout(Instant::now())).map_err(|e| e.to_string())?;
            }
            received = packets.recv() => {
                let Some((data, source, destination)) = received else {
                    return Err("UDP sockets closed".to_owned());
                };
                let Ok(contents) = data.as_slice().try_into() else { continue };
                let input = Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination, contents });
                if rtc.accepts(&input) {
                    rtc.handle_input(input).map_err(|e| e.to_string())?;
                }
            }
            frame = frames.recv() => match frame {
                Ok(f) => send_frame(&mut rtc, &mut s, &f)?,
                // Too slow: start again at the next key frame.
                Err(RecvError::Lagged(_)) => s.started = false,
                Err(RecvError::Closed) => return Ok(()),
            },
        }
    }
}

fn send_frame(rtc: &mut Rtc, s: &mut Sender, f: &VideoFrame) -> Result<(), String> {
    if !s.connected {
        return Ok(());
    }
    s.check_params(&f.params)?;
    if !s.started {
        if !f.is_key {
            return Ok(());
        }
        s.started = true;
        s.skip_rasl = matches!(s.video, Video::Hevc(..));
    } else if s.skip_rasl {
        if rustnvr_stream::session::h265_is_rasl(&f.data) {
            return Ok(());
        }
        s.skip_rasl = false;
    }
    let (mid, pt) = match s.video {
        Video::Avc(mid, pt) => (mid, pt),
        Video::Hevc(mid, h) => (mid, h.pt),
    };
    let data = to_annex_b(&f.data, if f.is_key { &s.prefix } else { &[] });
    let clock = u64::from(f.params.clock_rate.max(1));
    let rtp = MediaTime::from_90khz(u64::try_from(f.pts).unwrap_or(0) * 90_000 / clock);
    let now = Instant::now();
    let Some(writer) = rtc.writer(mid) else {
        return Ok(());
    };
    writer
        .write(pt, now, rtp, data)
        .map_err(|e| e.to_string())?;
    send_audio(rtc, s, f, now)
}

/// The Opus sound that came with `f` (the samples received since the
/// previous frame). The last one ends about now: each sample is dated back
/// by its distance to that end, so that the browser lines the sound up with
/// the picture (RTCP sender reports map RTP times to these instants).
fn send_audio(rtc: &mut Rtc, s: &Sender, f: &VideoFrame, now: Instant) -> Result<(), String> {
    let (Some(mid), Some(pt), Some(audio)) = (s.audio_mid, s.audio_pt, f.audio.as_ref()) else {
        return Ok(());
    };
    if audio.params.rfc6381_codec != "opus" || audio.samples.is_empty() {
        return Ok(());
    }
    let rate = i64::from(audio.params.clock_rate.max(1));
    let end = audio
        .samples
        .iter()
        .map(|a| a.pts + i64::from(a.duration))
        .max()
        .unwrap_or(0);
    for sample in &audio.samples {
        let Ok(pts) = u64::try_from(sample.pts) else {
            continue;
        };
        let ahead = u64::try_from((end - sample.pts).max(0) * 1_000_000 / rate).unwrap_or(0);
        let at = now.checked_sub(Duration::from_micros(ahead)).unwrap_or(now);
        let rtp = MediaTime::new(pts, Frequency::FORTY_EIGHT_KHZ);
        let Some(writer) = rtc.writer(mid) else {
            return Ok(());
        };
        writer
            .write(pt, at, rtp, sample.data.to_vec())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_hevc() -> Vec<u8> {
        let mut config = vec![0; 23];
        config[0] = 1;
        config[1] = 1;
        config[12] = 150;
        config[21] = 3;
        config[22] = 3;
        for kind in [34, 32, 33] {
            config.extend_from_slice(&[kind, 0, 1, 0, 2, kind << 1, 1]);
        }
        let mut entry = vec![0; 86];
        entry.extend_from_slice(
            &u32::try_from(config.len() + 8)
                .expect("short box")
                .to_be_bytes(),
        );
        entry.extend_from_slice(b"hvcC");
        entry.extend(config);
        entry
    }

    #[test]
    fn hevc_sets_and_truncated_config() {
        let entry = sample_hevc();
        assert_eq!(
            hevc_config(&entry).expect("valid HEVC"),
            (
                150,
                vec![0, 0, 0, 1, 64, 1, 0, 0, 0, 1, 66, 1, 0, 0, 0, 1, 68, 1]
            )
        );
        for n in 0..entry.len() {
            assert!(hevc_config(&entry[..n]).is_none());
        }
        let mut main10 = entry;
        main10[95] = 2;
        assert!(hevc_config(&main10).is_none());
    }

    #[test]
    fn only_compatible_receivers_get_hevc() {
        let sdp = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\n\
            m=video 9 UDP/TLS/RTP/SAVPF 96 102\r\nc=IN IP4 0.0.0.0\r\na=mid:0\r\na=recvonly\r\n\
            a=rtpmap:102 H264/90000\r\na=rtpmap:96 H265/90000\r\n\
            a=fmtp:96 level-id=180;profile-id=1;tier-flag=0\r\na=setup:actpass\r\n";
        let supports = |text: &str| {
            select_hevc(
                &SdpOffer::from_sdp_string(text).expect("valid offer"),
                &sample_hevc(),
            )
            .is_some()
        };
        assert!(supports(sdp));
        assert!(supports(&sdp.replace("180", "150")));
        for (from, to) in [
            ("180", "120"),
            ("profile-id=1", "profile-id=2"),
            ("tier-flag=0", "tier-flag=1"),
            ("recvonly", "sendonly"),
            ("H265", "VP8"),
        ] {
            assert!(!supports(&sdp.replace(from, to)), "{from} -> {to}");
        }
    }

    #[tokio::test]
    async fn actual_answer_selects_compatible_payload_in_either_order() {
        let mut entry = sample_hevc();
        entry[106] = 180;
        for pts in ["96 97", "97 96"] {
            let sdp = format!(
                "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\n\
                m=video 9 UDP/TLS/RTP/SAVPF {pts} 102\r\nc=IN IP4 0.0.0.0\r\na=mid:0\r\na=recvonly\r\n\
                a=ice-ufrag:test\r\na=ice-pwd:fixture-test-signaling-123\r\na=setup:actpass\r\na=rtcp-mux\r\n\
                a=fingerprint:sha-256 00:01:02:03:04:05:06:07:08:09:0A:0B:0C:0D:0E:0F:10:11:12:13:14:15:16:17:18:19:1A:1B:1C:1D:1E:1F\r\n\
                a=rtpmap:96 H265/90000\r\na=fmtp:96 level-id=156;profile-id=1;tier-flag=0\r\n\
                a=rtpmap:97 H265/90000\r\na=fmtp:97 level-id=186;profile-id=1;tier-flag=0\r\n\
                a=rtpmap:102 H264/90000\r\na=fmtp:102 level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f\r\n"
            );
            let ips = ["127.0.0.1".parse().expect("loopback")];
            let direct = prepare(&sdp, Some(&entry), &ips)
                .await
                .expect("HEVC answer");
            let Video::Hevc(_, h) = direct.video else {
                panic!("expected HEVC")
            };
            assert_eq!(h.pt, 97.into());
            assert!(h.level >= 180);
            assert!(direct.answer.contains("a=rtpmap:97 H265/90000"));
            let fallback = prepare(&sdp.replace("186", "150"), Some(&entry), &ips)
                .await
                .expect("fallback");
            assert_eq!(fallback.codec(), VideoCodec::H264);
            assert!(fallback.answer.contains("a=rtpmap:102 H264/90000"));
        }
    }

    #[test]
    fn sender_stops_before_an_incompatible_parameter_change() {
        let mut sender = Sender {
            video: Video::Hevc(
                "0".into(),
                Hevc {
                    pt: 96.into(),
                    resend: None,
                    level: 120,
                },
            ),
            last_params: None,
            prefix: Vec::new(),
            skip_rasl: false,
            audio_mid: None,
            audio_pt: None,
            connected: true,
            started: false,
        };
        let params = |level| {
            let mut entry = sample_hevc();
            entry[106] = level;
            Arc::new(rustnvr_core::VideoParams {
                codec: VideoCodec::H265,
                rfc6381_codec: String::new(),
                width: 1920,
                height: 1080,
                clock_rate: 90000,
                sample_entry: entry.into(),
            })
        };
        sender.check_params(&params(120)).expect("initial level");
        assert!(!sender.prefix.is_empty());
        let prefix = sender.prefix.clone();
        sender.started = true;
        sender.check_params(&params(120)).expect("unchanged level");
        assert!(sender.started);
        sender.check_params(&params(93)).expect("compatible change");
        assert!(!sender.started, "must wait for a keyframe");
        sender.started = true;
        assert!(sender.check_params(&params(150)).is_err());
        assert_eq!(sender.prefix, prefix);
        let mut changed = params(120);
        let config = Arc::make_mut(&mut changed);
        let mut entry = config.sample_entry.to_vec();
        *entry.last_mut().expect("last NAL byte") = 7;
        config.sample_entry = entry.into();
        sender.check_params(&changed).expect("new SPS");
        assert_ne!(sender.prefix, prefix);
        assert!(!sender.started);
    }

    #[test]
    fn converts_access_units_to_annex_b() {
        let au = [0, 0, 0, 2, 0x65, 0xaa, 0, 0, 0, 1, 0x06];
        assert_eq!(
            to_annex_b(&au, &[9]),
            vec![9, 0, 0, 0, 1, 0x65, 0xaa, 0, 0, 0, 1, 0x06]
        );
        // avc1 entry with an avcC carrying one SPS [0x67, 1] and one PPS [0x68].
        let mut entry = vec![0u8; 86];
        let avcc = [
            1, 0x42, 0xc0, 0x1e, 0xff, 0xe1, 0, 2, 0x67, 1, 1, 0, 1, 0x68,
        ];
        entry.extend_from_slice(&((8 + avcc.len()) as u32).to_be_bytes());
        entry.extend_from_slice(b"avcC");
        entry.extend_from_slice(&avcc);
        assert_eq!(
            h264_parameter_sets(&entry),
            Some(vec![0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68])
        );
        assert_eq!(h264_parameter_sets(&[0; 10]), None);
    }
}
