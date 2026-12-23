import {expect, test} from 'vite-plus/test'
import {decisions} from './decisions.svelte.ts'
import {issue} from './testing.ts'

const read = issue()

test('a decision wins over what was read before it, not over what was read after', () => {
  const before = performance.now() - 1
  expect(decisions.stateOf('1', read, before)).toBe('todo')
  decisions.record('1', read.id, 'resolved')
  expect(decisions.stateOf('1', read, before)).toBe('resolved')
  expect(decisions.stateOf('1', read, performance.now() + 1)).toBe('todo')
  expect(decisions.stateOf('1', issue({id: 4}), before)).toBe('todo')
  // The same number, in another application.
  expect(decisions.stateOf('2', read, before)).toBe('todo')
})
