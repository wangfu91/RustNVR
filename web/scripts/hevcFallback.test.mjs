import { test } from 'node:test'
import assert from 'node:assert/strict'
import { hevcFallback } from '../src/components/cameras/hevcFallback.ts'

test('late ICE starts the timeout with the first inbound video and retries once', () => {
  const check = hevcFallback()
  assert.equal(check(12_000, 'connecting', false, false), false)
  assert.equal(check(13_000, 'connected', true, false), false)
  assert.equal(check(24_999, 'connected', true, false), false)
  assert.equal(check(25_000, 'connected', true, false), true)
  assert.equal(check(40_000, 'connected', true, false), false)
})

test('waiting for a long GOP with audio alone is not a decode failure', () => {
  const check = hevcFallback()
  assert.equal(check(0, 'connected', false, false), false)
  assert.equal(check(45_000, 'connected', false, false), false)
  assert.equal(check(46_000, 'connected', true, false), false)
  assert.equal(check(47_000, 'connected', true, true), false)
  assert.equal(check(80_000, 'connected', true, true), false)
})

test('transient disconnect recovers but a terminated session after playback retries', () => {
  const check = hevcFallback()
  assert.equal(check(0, 'connected', true, true), false)
  assert.equal(check(20_000, 'disconnected', false, true), false)
  assert.equal(check(21_000, 'connected', true, true), false)
  assert.equal(check(40_000, 'disconnected', false, true), false)
  assert.equal(check(45_000, 'disconnected', false, true), true)
})
