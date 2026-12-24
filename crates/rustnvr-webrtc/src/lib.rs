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
use rustnvr_stream::LiveTap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
pub use str0m::change::SdpOffer;
use str0m::format::Codec;
use str0m::media::{Frequency, MediaKind, MediaTime, Mid, Pt};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig};
use tokio::net::UdpSocket;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;

/// A session that does not connect within this delay is dropped.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

fn decoder_config<'a>(sample_entry: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    // VisualSampleEntry: 8-byte box header and 78 bytes before child boxes.
    let children = sample_entry.get(86..)?;
    let mut pos = 0;
    loop {
        let size = u32::from_be_bytes(children.get(pos..pos + 4)?.try_into().ok()?) as usize;
        if children.get(pos + 4..pos + 8)? == name {
            return children.get(pos + 8..pos + size);
        }
        if size < 8 {
            return None;
        }
        pos += size;
    }
}

/// Annex B parameter sets from a Main profile, Main tier HEVC sample entry.
/// Only accept the four-byte NAL lengths used by our live frames.
fn hevc_config(entry: &[u8]) -> Option<(u8, Vec<u8>)> {
    let h = decoder_config(entry, b"hvcC")?;
    if *h.first()? != 1 || *h.get(1)? != 1 || h.get(21)? & 3 != 3 {
        return None;
    }
    let mut pos = 23;
    let mut sets = [Vec::new(), Vec::new(), Vec::new()];
    for _ in 0..*h.get(22)? {
        let count = u16::from_be_bytes(h.get(pos + 1..pos + 3)?.try_into().ok()?);
        pos += 3;
        for _ in 0..count {
            let len = usize::from(u16::from_be_bytes(h.get(pos..pos + 2)?.try_into().ok()?));
            pos += 2;
            let nal = h.get(pos..pos + len)?;
            pos += len;
            if len < 2 {
                return None;
            }
            let kind = (nal[0] >> 1) & 63;
            if (32..=34).contains(&kind) {
                let set = &mut sets[usize::from(kind - 32)];
                set.extend_from_slice(&[0, 0, 0, 1]);
                set.extend_from_slice(nal);
            }
        }
    }
    if sets.iter().any(Vec::is_empty) {
        return None;
    }
    Some((h[12], sets.concat()))
}

/// Select direct HEVC only for an explicit compatible receiving video offer.
/// str0m narrows levels during negotiation but cannot lower a camera's bitstream.
pub fn accepts_hevc(offer: &SdpOffer, entry: &[u8]) -> bool {
    let Some((level, _)) = hevc_config(entry) else {
        return false;
    };
    offer
        .media_lines
        .iter()
        .find(|m| !m.disabled && m.typ.to_string() == "video" && m.direction().is_receiving())
        .is_some_and(|m| {
            m.rtp_params().iter().any(|p| {
                let spec = p.spec();
                m.pts.contains(&p.pt())
                    && spec.codec == Codec::H265
                    && spec.clock_rate == Frequency::NINETY_KHZ
                    && spec.format.h265_profile_tier_level.is_some_and(|ptl| {
                        ptl.profile_id() == 1
                            && ptl.tier_flag() == 0
                            && ptl.level_id() >= level
                            && level > 0
                            && level <= 180
                    })
            })
        })
}

/// Concatenated parameter sets (SPS, PPS) of an `avc1` sample entry, in
/// Annex B form, to send before each key frame.
pub fn h264_parameter_sets(sample_entry: &[u8]) -> Option<Vec<u8>> {
    let avcc = decoder_config(sample_entry, b"avcC")?;
    let mut out = Vec::new();
    let mut i = 5;
    let sps_count = avcc.get(i)? & 0x1f;
    i += 1;
    for _ in 0..sps_count {
        let len = u16::from_be_bytes(avcc.get(i..i + 2)?.try_into().ok()?) as usize;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(avcc.get(i + 2..i + 2 + len)?);
        i += 2 + len;
    }
    let pps_count = *avcc.get(i)?;
    i += 1;
    for _ in 0..pps_count {
        let len = u16::from_be_bytes(avcc.get(i..i + 2)?.try_into().ok()?) as usize;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(avcc.get(i + 2..i + 2 + len)?);
        i += 2 + len;
    }
    Some(out)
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

/// Starts a viewer session for `offer` (SDP); returns the SDP answer. The
/// session ends when the viewer leaves, the stream ends or `cancel` fires;
/// `cancel` is cancelled when it ends, so that a task watching the session
/// stops with it.
pub async fn start_session(
    offer: SdpOffer,
    codec: VideoCodec,
    source: LiveTap,
    host_ips: &[IpAddr],
    cancel: CancellationToken,
) -> Result<String, String> {
    let mut rtc = RtcConfig::new()
        .clear_codecs()
        .enable_h264(codec == VideoCodec::H264)
        .enable_h265(codec == VideoCodec::H265)
        .enable_opus(true, false)
        .build(Instant::now());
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
    tracing::info!(%codec, candidates = ?candidates, "WebRTC viewer session starting");
    tokio::spawn(async move {
        let ended = cancel.clone();
        if let Err(e) = run(rtc, sockets, source, cancel, codec).await {
            tracing::debug!(error = %e, "WebRTC session ended with an error");
        }
        ended.cancel();
        tracing::info!("WebRTC viewer session ended");
    });
    Ok(answer.to_sdp_string())
}

struct Sender {
    codec: VideoCodec,
    skip_rasl: bool,
    mid: Option<Mid>,
    pt: Option<Pt>,
    /// Audio track and Opus payload type, when the browser asked for sound.
    audio_mid: Option<Mid>,
    audio_pt: Option<Pt>,
    connected: bool,
    /// Sending started (from a key frame).
    started: bool,
}

async fn run(
    mut rtc: Rtc,
    sockets: Vec<Arc<UdpSocket>>,
    source: LiveTap,
    cancel: CancellationToken,
    codec: VideoCodec,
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
        codec,
        skip_rasl: false,
        mid: None,
        pt: None,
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
                    Event::MediaAdded(m) if m.kind == MediaKind::Video => {
                        s.mid = Some(m.mid);
                        s.pt = rtc.writer(m.mid).and_then(|w| {
                            w.payload_params()
                                .find(|p| {
                                    p.spec().codec
                                        == match codec {
                                            VideoCodec::H264 => Codec::H264,
                                            VideoCodec::H265 => Codec::H265,
                                        }
                                })
                                .map(|p| p.pt())
                        });
                    }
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
    let (Some(mid), Some(pt)) = (s.mid, s.pt) else {
        return Ok(());
    };
    if !s.connected || f.params.codec != s.codec {
        return Ok(());
    }
    if !s.started {
        if !f.is_key {
            return Ok(());
        }
        s.started = true;
        s.skip_rasl = s.codec == VideoCodec::H265;
    } else if s.skip_rasl {
        if rustnvr_stream::session::h265_is_rasl(&f.data) {
            return Ok(());
        }
        s.skip_rasl = false;
    }
    let prefix = if f.is_key {
        match s.codec {
            VideoCodec::H264 => h264_parameter_sets(&f.params.sample_entry).unwrap_or_default(),
            VideoCodec::H265 => {
                hevc_config(&f.params.sample_entry)
                    .ok_or("invalid HEVC configuration")?
                    .1
            }
        }
    } else {
        Vec::new()
    };
    let data = to_annex_b(&f.data, &prefix);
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
            accepts_hevc(
                &SdpOffer::from_sdp_string(text).expect("valid offer"),
                &sample_hevc(),
            )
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
