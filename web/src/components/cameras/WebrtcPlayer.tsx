import { LoaderCircle, TriangleAlert, Volume2, VolumeX } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { API_BASE, UNAUTHORIZED_EVENT } from '../../api/client'
import type { LiveStream } from '../../api/endpoints'
import { hevcFallback } from './hevcFallback'
import { useCapability } from '../../data/DataContext'
import { t } from '../../lib/i18n'

type Status = { kind: 'connecting' } | { kind: 'playing' } | { kind: 'error'; message: string }

/**
 * Low-latency live view over WebRTC (WHEP): the browser sends its offer, the
 * server answers and sends H.264 or compatible HEVC over UDP. Retry once
 * with H.264 if HEVC is negotiated but the browser cannot display it.
 * `audio`: also ask for the sound, sent when it is Opus (G.711 cameras).
 */
export function WebrtcPlayer({ cameraId, stream, large = false, audio = false }: { cameraId: string; stream?: LiveStream; large?: boolean; audio?: boolean }) {
  return <Session key={JSON.stringify([cameraId, stream, audio])} cameraId={cameraId} stream={stream} large={large} audio={audio} />
}

function Session({ cameraId, stream, large, audio }: { cameraId: string; stream: LiveStream | undefined; large: boolean; audio: boolean }) {
  const canConvert = useCapability('live_transcode') === true
  // null: initial offer. An empty string keeps older servers compatible.
  const [replacement, setReplacement] = useState<string | null>(null)
  const videoRef = useRef<HTMLVideoElement>(null)
  const [status, setStatus] = useState<Status>({ kind: 'connecting' })
  // Muted until the viewer turns the sound on (browsers block autoplay with sound).
  const [muted, setMuted] = useState(true)
  useEffect(() => {
    if (videoRef.current) videoRef.current.muted = muted
  }, [muted])

  useEffect(() => {
    const video = videoRef.current
    if (!video) return
    if (typeof RTCPeerConnection === 'undefined') {
      setStatus({ kind: 'error', message: t('webrtcPlayer.thisBrowserDoesNotSupport') })
      return
    }
    setStatus({ kind: 'connecting' })
    let closed = false
    const forceH264 = replacement !== null
    let ticket = ''
    let hevc = false
    let decodeTimer: number | undefined
    const retryH264 = () => {
      if (!closed && hevc && canConvert && !forceH264) setReplacement(ticket)
    }
    const controller = new AbortController()
    const pc = new RTCPeerConnection()
    pc.addTransceiver('video', { direction: 'recvonly' })
    if (audio) pc.addTransceiver('audio', { direction: 'recvonly' })
    // WHEP can signal audio and video in separate streams. Keep both tracks
    // on one playback stream regardless of arrival order or missing MSIDs.
    const playback = new MediaStream()
    video.srcObject = playback
    pc.ontrack = (e) => {
      if (closed) return
      playback.addTrack(e.track)
      void video.play().catch(() => undefined)
    }
    pc.oniceconnectionstatechange = () => {
      if (closed) return
      if (pc.iceConnectionState === 'failed') {
        setStatus({ kind: 'error', message: t('webrtcPlayer.webRTCConnectionFailedNoDirect') })
      }
    }
    // Without any connection after a while, explain instead of spinning.
    const timer = window.setTimeout(() => {
      if (!closed && pc.iceConnectionState !== 'connected' && pc.iceConnectionState !== 'completed') {
        setStatus({ kind: 'error', message: t('webrtcPlayer.webRTCConnectionTooSlowThe') })
      }
    }, 15_000)
    void (async () => {
      try {
        await pc.setLocalDescription(await pc.createOffer())
        // Non-trickle WHEP: wait for the candidates (bounded).
        await new Promise<void>((resolve) => {
          if (pc.iceGatheringState === 'complete') return resolve()
          pc.onicegatheringstatechange = () => pc.iceGatheringState === 'complete' && resolve()
          window.setTimeout(resolve, 2_000)
        })
        if (closed) return
        const query = new URLSearchParams()
        if (stream) query.set('stream', stream)
        if (forceH264) query.set('transcode', 'h264')
        const q = query.size ? `?${query}` : ''
        const res = await fetch(`${API_BASE}/cameras/${encodeURIComponent(cameraId)}/live/webrtc${q}`, {
          method: 'POST',
          signal: controller.signal,
          headers: {
            'Content-Type': 'application/sdp',
            ...(replacement ? { 'X-RustNVR-Replace': replacement } : {}),
          },
          body: pc.localDescription?.sdp ?? '',
          credentials: 'same-origin',
        })
        const body = await res.text()
        if (res.status === 401) window.dispatchEvent(new Event(UNAUTHORIZED_EVENT))
        if (res.status !== 201) {
          let message = t('webrtcPlayer.errorStatus', { status: res.status })
          try {
            message = (JSON.parse(body) as { error: { message: string } }).error.message
          } catch {
            // keep the generic message
          }
          throw new Error(message)
        }
        if (closed) return
        ticket = res.headers.get('X-RustNVR-Replace') ?? ''
        hevc = /^a=rtpmap:\d+ H265\/90000\s*$/im.test(body)
        await pc.setRemoteDescription({ type: 'answer', sdp: body })
        if (closed || !hevc || forceH264 || !canConvert) return
        const shouldRetry = hevcFallback()
        const check = async () => {
          if (closed) return
          let received = false
          if (pc.connectionState === 'connected' && !video.videoWidth) {
            try {
              const stats = await pc.getStats()
              stats.forEach((r) => {
                if (r.type === 'inbound-rtp' && (r.kind ?? r.mediaType) === 'video' && r.packetsReceived > 0) received = true
              })
            } catch {
              // A closed peer may reject getStats. Do not infer a decode error.
            }
          }
          if (closed) return
          if (shouldRetry(performance.now(), pc.connectionState, received, video.videoWidth > 0)) return retryH264()
          decodeTimer = window.setTimeout(check, 1_000)
        }
        void check()
      } catch (e) {
        if (hevc && canConvert && !forceH264) return retryH264()
        if (!closed) setStatus({ kind: 'error', message: e instanceof Error ? e.message : String(e) })
      }
    })()
    return () => {
      closed = true
      controller.abort()
      window.clearTimeout(decodeTimer)
      window.clearTimeout(timer)
      pc.ontrack = null
      if (video.srcObject === playback) video.srcObject = null
      pc.close()
    }
  }, [cameraId, stream, audio, replacement, canConvert])

  return (
    <div className="relative h-full w-full bg-black">
      <video
        ref={videoRef}
        muted={muted}
        autoPlay
        playsInline
        className="h-full w-full object-contain"
        onPlaying={() => setStatus({ kind: 'playing' })}
      />
      <span className="pointer-events-none absolute top-2 right-2 rounded bg-black/60 px-1.5 py-0.5 text-[10px] font-semibold text-ok">WEBRTC</span>
      {status.kind === 'playing' && audio && (
        <button
          type="button"
          onClick={() => setMuted((m) => !m)}
          aria-label={muted ? t('webrtcPlayer.turnLiveSoundOn') : t('webrtcPlayer.muteLiveSound')}
          title={muted ? t('webrtcPlayer.turnSoundOn') : t('common.mute')}
          className="absolute right-2 bottom-2 rounded bg-black/60 p-1.5 text-white hover:bg-black/80"
        >
          {muted ? <VolumeX className="size-4" /> : <Volume2 className="size-4" />}
        </button>
      )}
      {status.kind === 'connecting' && (
        <div className="absolute inset-0 flex items-center justify-center text-muted">
          <LoaderCircle className={`${large ? 'size-8' : 'size-5'} animate-spin`} aria-label={t('webrtcPlayer.webRTCConnection')} />
        </div>
      )}
      {status.kind === 'error' && (
        <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 p-4 text-center text-sm text-muted">
          <TriangleAlert className="size-5 text-warn" aria-hidden />
          {status.message}
        </div>
      )}
    </div>
  )
}
