import {expect, test} from 'vite-plus/test'
import {trail} from './trail.svelte.ts'

const visit = (route: string, address: string) =>
  trail.visit(`/(screens)${route}`, new URL(address, 'http://veille.test'))

test('a trace goes back to the last screen, an issue to its list, and the menu keeps its own period', () => {
  visit('/issues', '/issues?period=1h&state=ignored')
  visit('/issues/[id=id]', '/issues/3?period=7d')
  visit('/traces/[id=id]', '/traces/7?period=7d')
  expect(trail).toMatchObject({screen: '/issues/3?period=7d', issues: '/issues?period=1h&state=ignored', period: '1h'})
  visit('/routes', '/routes?period=30d')
  expect(trail).toMatchObject({screen: '/routes?period=30d', issues: '/issues?period=1h&state=ignored', period: '30d'})
})

test('nothing goes back to another application', () => {
  visit('/issues', '/issues?period=1h&state=ignored')
  visit('/traces/[id=id]', '/traces/7?app=2')
  expect(trail).toMatchObject({app: '2', screen: '/issues?app=2', issues: '/issues?app=2'})
  visit('/routes', '/routes?app=2')
  expect(trail).toMatchObject({screen: '/routes?app=2', issues: '/issues?app=2'})
})
