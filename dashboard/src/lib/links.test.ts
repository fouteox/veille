import {expect, test} from 'vite-plus/test'
import {change, keyOf, link} from './links.ts'
import {periodOf} from './period.ts'
import {sectionOf} from './screens.ts'

const url = (address: string) => new URL(address, 'http://veille.test')

test('an address only has the parameters that say something', () => {
  expect(link('/routes', {period: '24h'})).toBe('/routes')
  expect(link('/routes', {period: '7d', key: '18446744073709551615'})).toBe(
    '/routes?period=7d&key=18446744073709551615'
  )
  expect(change(url('/routes?period=7d&order=errors'), {key: '5'})).toBe('/routes?period=7d&order=errors&key=5')
  expect(change(url('/routes?period=7d&key=5'), {key: ''})).toBe('/routes?period=7d')
  expect(change(url('/routes?period=7d&key=5'), {period: '24h'})).toBe('/routes?key=5')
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
    ['/live', '/live']
  ] as const)
    expect(sectionOf(address)?.path).toBe(section)
  expect(sectionOf('/nowhere')).toBeUndefined()
})
