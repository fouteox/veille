import {expect, test, vi} from 'vite-plus/test'
import {advice} from './advice.ts'
import {read} from './client.ts'
import {Losses} from './schemas.ts'

const answering = (body: string, status = 200) => vi.fn<typeof fetch>(async () => new Response(body, {status}))
const asker = (fetch: typeof globalThis.fetch, address = '/routes') => ({
  fetch,
  url: new URL(address, 'http://veille.test')
})
const said = (fetch: typeof globalThis.fetch) => read(asker(fetch), Losses, 'losses').then(() => 'read', advice)

test('a read asks for one address and gives what it answers', async () => {
  const losses = [{reason: 'agent', events: 3, last_seen: '2026-12-21T23:12:09Z'}]
  const fetch = answering(JSON.stringify(losses))
  expect(await read(asker(fetch), Losses, 'losses', {period: '7d'})).toEqual(losses)
  expect(fetch.mock.lastCall?.[0]).toBe('/api/losses?period=7d')
  await read(asker(fetch, '/routes?app=2&key=5'), Losses, 'losses')
  expect(fetch.mock.lastCall?.[0]).toBe('/api/losses?app=2')
})

test('a text hides nothing from who reads it or copies it', async () => {
  const hidden = 'a\u{e0041}\u202e\u2066\u{e0101}\u200b\ufeffb 👩‍💻 ❤️ می‌خواهم'
  const fetch = answering(JSON.stringify([{reason: hidden, events: 3, last_seen: ''}]))
  const [loss] = await read(asker(fetch), Losses, 'losses')
  expect(loss?.reason).toBe('ab 👩‍💻 ❤️ می‌خواهم')
})

test('a failed read says what to do', async () => {
  expect(await said(answering('', 400))).toBe('Unknown address.')
  expect(await said(answering('', 403))).toMatch(/^Refused\..* Host header/)
  expect(await said(answering('', 404))).toBe('This is no longer kept.')
  expect(await said(answering('', 429))).toMatch(/^Too many reads/)
  expect(await said(answering('', 500))).toMatch(/^The storage does not answer/)
  // A proxy, when Veille is stopped, then one that asks for a password.
  expect(await said(answering('', 502))).toMatch(/^The server does not answer/)
  expect(await said(answering('', 401))).toMatch(/^Unexpected answer/)
  expect(await said(() => Promise.reject(new TypeError('Failed to fetch')))).toMatch(/^The server does not answer/)
})

test('a server that never answers does not leave the screen waiting', async () => {
  const soon = vi.spyOn(AbortSignal, 'timeout').mockReturnValue(AbortSignal.timeout(1))
  const silent: typeof fetch = (_, init) =>
    new Promise((_resolve, reject) => {
      init?.signal?.addEventListener('abort', () => reject(new DOMException('', 'TimeoutError')))
    })
  expect(await said(silent)).toMatch(/^The server does not answer/)
  soon.mockRestore()
})

test('an answer of another version, or of something else than Veille, is refused', async () => {
  for (const body of ['[{"reason":"agent","events":"3","last_seen":""}]', '[{"reason":"agent"}]', '<html>'])
    expect(await said(answering(body)), body).toBe('Unexpected answer. Reload the page.')
})
