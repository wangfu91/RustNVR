// Only poll during startup. The server waits for a keyframe, so start the
// decode deadline with inbound video, never with ICE or audio playback.
export function watchHevc(pc: RTCPeerConnection, video: HTMLVideoElement, retry: () => void) {
  let timer: ReturnType<typeof setTimeout>
  let connected = false
  // Ignore getStats results from a previous connection or a closed player.
  let generation = 0

  async function waitForVideo(current: number) {
    if (current !== generation || video.videoWidth || pc.connectionState !== 'connected') return
    let received = false
    try {
      const stats = await pc.getStats()
      stats.forEach((r) => {
        if (r.type === 'inbound-rtp' && (r.kind ?? r.mediaType) === 'video' && r.packetsReceived > 0) received = true
      })
    } catch {
      // Stats may be unavailable while the peer is closing.
    }
    if (current !== generation || video.videoWidth || pc.connectionState !== 'connected') return
    if (received) timer = setTimeout(() => { if (!video.videoWidth) retry() }, 12_000)
    else timer = setTimeout(() => waitForVideo(current), 1_000)
  }

  function onChange() {
    generation++
    clearTimeout(timer)
    if (pc.connectionState === 'connected') {
      connected = true
      void waitForVideo(generation)
    } else if (connected && pc.connectionState === 'disconnected') {
      timer = setTimeout(retry, 5_000)
    } else if (connected && pc.connectionState === 'failed') {
      retry()
    }
  }

  pc.addEventListener('connectionstatechange', onChange)
  onChange()
  return () => {
    generation++
    clearTimeout(timer)
    pc.removeEventListener('connectionstatechange', onChange)
  }
}

// A failed HEVC handshake may still occupy the last viewer slot. Retry
// only once, and only when the server explicitly asks us to wait.
export async function postFallback(post: () => Promise<Response>, signal: AbortSignal) {
  const response = await post()
  const seconds = Number(response.headers.get('Retry-After'))
  if (response.status !== 503 || !(seconds > 0 && seconds <= 30)) return response
  signal.throwIfAborted()
  await new Promise<void>((resolve) => {
    const timer = setTimeout(resolve, seconds * 1000)
    signal.addEventListener('abort', () => { clearTimeout(timer); resolve() }, { once: true })
  })
  signal.throwIfAborted()
  return post()
}
