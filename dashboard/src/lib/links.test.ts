import {expect, test} from 'vite-plus/test'
import {appOf, change, keyOf, link} from './links.ts'
import {periodOf} from './period.ts'
import {sectionOf} from './screens.ts'

const url = (address: string) => new URL(address, 'http://veille.test')

test('an address only has the parameters that say something', () => {
  expect(link(url('/issues'), '/routes', {period: '24h'})).toBe('/routes')
  expect(link(url('/issues?state=ignored'), '/routes', {period: '7d', key: '18446744073709551615'})).toBe(
    '/routes?period=7d&key=18446744073709551615'
  )
  expect(change(url('/routes?period=7d&order=errors'), {key: '5'})).toBe('/routes?period=7d&order=errors&key=5')
  expect(change(url('/routes?period=7d&key=5'), {key: ''})).toBe('/routes?period=7d')
  expect(change(url('/routes?period=7d&key=5'), {period: '24h'})).toBe('/routes?key=5')
  expect(change(url('/log'), {q: '24h'})).toBe('/log?q=24h')
})

test('a link stays in the same application, unless it leads to another one', () => {
  expect(link(url('/routes?app=2&key=5'), '/issues/3', {period: '7d'})).toBe('/issues/3?app=2&period=7d')
  expect(link(url('/routes?app=2'), '/routes', {app: '3'})).toBe('/routes?app=3')
  // The first one is not said: an address from before the others leads to it.
  expect(link(url('/routes?app=2'), '/routes', {app: '1'})).toBe('/routes')
  expect(link(url('/routes'), '/routes', {key: '1'})).toBe('/routes?key=1')
  for (const address of ['/routes', '/routes?app=', '/routes?app=0', '/routes?app=x'])
    expect(appOf(url(address))).toBe('1')
})

test('a damaged period is the usual one', () => {
  expect(periodOf(url('/routes?period=30d'))).toBe('30d')
  for (const address of ['/routes', '/routes?period=', '/routes?period=2d', '/routes?period=constructor'])
    expect(periodOf(url(address))).toBe('24h')
})

test('a damaged key is no key', () => {
  expect(keyOf(url('/routes?key=18446744073709551615'))).toBe('18446744073709551615')
  for (const address of ['/routes', '/routes?key=', '/routes?key=x', '/routes?key=../../issues'])
    expect(keyOf(url(address))).toBe('')
})

test('every screen is found under an entry of the menu', () => {
  for (const [address, section] of [
    ['/n-plus-one?period=7d', '/issues'],
    ['/issues/3', '/issues'],
    ['/slow-requests', '/routes'],
    ['/runs/job/3?order=errors', '/jobs'],
    ['/log?q=290255', '/log'],
    ['/live', '/live']
  ] as const)
    expect(sectionOf(address)?.path).toBe(section)
  expect(sectionOf('/nowhere')).toBeUndefined()
})
