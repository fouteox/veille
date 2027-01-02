import {expect, test} from 'vite-plus/test'
import {trail} from './trail.svelte.ts'

const visit = (route: string, address: string) =>
  trail.visit(`/(screens)${route}`, new URL(address, 'http://veille.test'))

test('an issue and a trace go back to what opened them, never in circles, and the menu keeps its own period', () => {
  visit('/exceptions', '/exceptions?period=30d')
  visit('/traces/[id=id]', '/traces/7?period=30d')
  expect(trail).toMatchObject({back: '/exceptions?period=30d', screen: '/exceptions?period=30d'})
  visit('/issues/[id=id]', '/issues/3?period=30d')
  visit('/issues/[id=id]', '/issues/3?period=7d')
  expect(trail).toMatchObject({back: '/traces/7?period=30d', screen: '/issues/3?period=7d', period: '30d'})
  visit('/traces/[id=id]', '/traces/7?period=30d')
  expect(trail).toMatchObject({back: '/exceptions?period=30d', screen: '/exceptions?period=30d'})
  visit('/issues', '/issues?period=1h&state=ignored')
  visit('/issues/[id=id]', '/issues/3?period=7d')
  visit('/traces/[id=id]', '/traces/7?period=7d')
  expect(trail).toMatchObject({back: '/issues/3?period=7d', screen: '/issues/3?period=7d', period: '1h'})
  visit('/issues/[id=id]', '/issues/3?period=7d')
  expect(trail.back).toBe('/issues?period=1h&state=ignored')
})

test('an erased issue leaves for the list of the issues, whatever opened it', () => {
  visit('/issues', '/issues?period=1h&state=ignored')
  visit('/traces/[id=id]', '/traces/7')
  visit('/issues/[id=id]', '/issues/3')
  expect(trail.issues).toBe('/issues?period=1h&state=ignored')
  visit('/exceptions', '/exceptions?app=2')
  visit('/issues/[id=id]', '/issues/3?app=2')
  expect(trail.issues).toBe('/issues?app=2')
})

test('nothing goes back to another application', () => {
  visit('/issues', '/issues?period=1h&state=ignored')
  visit('/traces/[id=id]', '/traces/7?app=2')
  expect(trail).toMatchObject({app: '2', back: '/issues?app=2'})
})
