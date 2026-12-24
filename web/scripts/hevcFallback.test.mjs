import { test } from 'node:test'
import assert from 'node:assert/strict'
import { watchHevc, postFallback } from '../src/components/cameras/hevcFallback.ts'

function viewer(t) {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const video = { videoWidth: 0 }
  const pc = Object.assign(new EventTarget(), {
    connectionState: 'connecting',
    packets: 0,
    getStats: t.mock.fn(async () => [
      { type: 'inbound-rtp', kind: 'audio', packetsReceived: 100 },
      { type: 'inbound-rtp', kind: 'video', packetsReceived: pc.packets },
    ]),
  })
  const change = (state) => {
    pc.connectionState = state
    pc.dispatchEvent(new Event('connectionstatechange'))
  }
  const retry = t.mock.fn()
  const stop = watchHevc(pc, video, retry)
  t.after(stop)
  return { video, pc, change, retry, stop }
}

test('late ICE and a long GOP do not consume the decode timeout', async (t) => {
  const { pc, change, retry } = viewer(t)
  t.mock.timers.tick(13_000)
  change('connected')
  await Promise.resolve()
  t.mock.timers.tick(45_000)
  await Promise.resolve()
  assert.equal(retry.mock.callCount(), 0)
  pc.packets = 1
  t.mock.timers.tick(1_000)
  await Promise.resolve()
  t.mock.timers.tick(11_999)
  assert.equal(retry.mock.callCount(), 0)
  t.mock.timers.tick(1)
  assert.equal(retry.mock.callCount(), 1)
})

test('decoded video stops polling and only persistent disconnection retries', async (t) => {
  const { video, pc, change, retry } = viewer(t)
  pc.packets = 1
  change('connected')
  await Promise.resolve()
  video.videoWidth = 3840
  t.mock.timers.tick(60_000)
  assert.equal(pc.getStats.mock.callCount(), 1)
  change('disconnected')
  t.mock.timers.tick(4_999)
  change('connected')
  t.mock.timers.tick(10_000)
  assert.equal(retry.mock.callCount(), 0)
  change('disconnected')
  t.mock.timers.tick(5_000)
  assert.equal(retry.mock.callCount(), 1)
})

test('cleanup ignores in-flight stats and subsequent events', async (t) => {
  const { pc, change, retry, stop } = viewer(t)
  pc.packets = 1
  change('connected')
  stop()
  await Promise.resolve()
  change('failed')
  t.mock.timers.tick(60_000)
  assert.equal(retry.mock.callCount(), 0)
})

test('a full camera gets exactly one delayed retry, even if it is still full', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  for (const status of [201, 503]) {
    let calls = 0
    const post = async () => new Response(null, { status: ++calls === 1 ? 503 : status, headers: { 'Retry-After': '21' } })
    const pending = postFallback(post, new AbortController().signal)
    await Promise.resolve()
    t.mock.timers.tick(20_999)
    assert.equal(calls, 1)
    t.mock.timers.tick(1)
    assert.equal((await pending).status, status)
    assert.equal(calls, 2)
  }
})

test('no retry on unrelated errors, and closing the player cancels a pending retry', async () => {
  const controller = new AbortController()
  let calls = 0
  await postFallback(async () => { calls++; return new Response(null, { status: 503 }) }, controller.signal)
  assert.equal(calls, 1)
  const pending = postFallback(async () => {
    calls++
    return new Response(null, { status: 503, headers: { 'Retry-After': '21' } })
  }, controller.signal)
  await Promise.resolve()
  controller.abort()
  await assert.rejects(pending, { name: 'AbortError' })
  assert.equal(calls, 2)
})
