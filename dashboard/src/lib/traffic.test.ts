import {expect, test} from 'vite-plus/test'
import type {Traffic} from './api/schemas.ts'
import {describe} from './traffic.ts'

const traffic = (more: Partial<Traffic>): Traffic => ({
  todo: [],
  level: 1,
  requests_per_hour: 0,
  window_minutes: 20,
  known_minutes: 20_000,
  peak: 11_400,
  silent_since: null,
  ...more
})
const text = (more: Partial<Traffic>) => describe(traffic(more)).text
const DAY = 1440

test('the traffic of the moment is compared with the busiest hour of a usual day', () => {
  expect(describe(traffic({level: 2, requests_per_hour: 24_720}))).toEqual({
    light: 2,
    level: 2,
    title: 'Busy traffic',
    text: 'Up to 412 requests per minute over the last 20 minutes. At the busiest hour of a usual day: 190.'
  })
  expect(text({level: 0})).toMatch(/^No requests over the last 20 minutes\. /)
  expect(text({requests_per_hour: 1200, window_minutes: 1})).toMatch(
    /^Up to 20 requests per minute over the last minute\. /
  )
})

test('a small site is counted by the hour, without announcing more than it receives', () => {
  expect(text({requests_per_hour: 40, peak: 200})).toBe(
    'Up to 40 requests per hour over the last 20 minutes. At the busiest hour of a usual day: 200.'
  )
  expect(text({requests_per_hour: 9, peak: 50})).toMatch(/: 50 or fewer\.$/)
})

test('a silence and a stopped server switch the lamp off', () => {
  const silent = describe(traffic({level: 0, silent_since: '2026-12-22T08:30:00Z'}))
  expect(silent).toMatchObject({light: null, level: null, title: 'No more requests'})
  expect(silent.text).toMatch(/^Nothing since Dec 22, 09:30, /)
  expect(describe(null)).toMatchObject({light: null, level: null, title: 'Traffic unknown'})
})

test('a new site keeps the lamp dimmed, without pretending that its traffic is calm', () => {
  const told = describe(traffic({level: null, peak: null, known_minutes: 0, window_minutes: 0}))
  expect(told).toMatchObject({light: 0, level: null, title: 'Veille is learning'})
  expect(told.text).toContain('from the first minutes')
})

test('a recent site is judged, and the bubble says since when Veille knows it', () => {
  expect(text({peak: null, requests_per_hour: 1200, known_minutes: 5, window_minutes: 5})).toBe(
    'Up to 20 requests per minute over the last 5 minutes. Veille has been learning this site for 5 minutes and adjusts by itself.'
  )
  expect(text({known_minutes: 130})).toMatch(/ Busiest so far: 190\. .* for 2 hours and /)
  expect(text({known_minutes: DAY})).toMatch(/ usual day: 190\. .* for 1 day and /)
  expect(text({known_minutes: 7 * DAY})).not.toContain('learning')
})
