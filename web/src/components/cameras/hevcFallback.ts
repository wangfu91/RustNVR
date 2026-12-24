// The server sends no video until a keyframe. Neither ICE setup nor a long
// GOP should consume the decoder's grace period. Audio may already be playing.
export function hevcFallback() {
  let firstVideo: number | undefined
  let connected = false
  let disconnectedAt: number | undefined
  let done = false
  return (now: number, state: RTCPeerConnectionState, received: boolean, decoded: boolean) => {
    if (done) return false
    if (state === 'connected') {
      connected = true
      disconnectedAt = undefined
      if (decoded || !received) {
        firstVideo = undefined
        return false
      }
      firstVideo ??= now
      if (now - firstVideo < 12_000) return false
    } else {
      firstVideo = undefined
      // An incompatible camera change terminates an established HEVC session.
      // Allow transient ICE interruptions to recover before requesting AVC.
      if (!connected || (state !== 'disconnected' && state !== 'failed')) return false
      disconnectedAt ??= now
      if (state !== 'failed' && now - disconnectedAt < 5_000) return false
    }
    done = true
    return true
  }
}
