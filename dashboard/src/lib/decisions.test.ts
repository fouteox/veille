import {expect, test} from 'vite-plus/test'
import {decisions} from './decisions.svelte.ts'
import {issue} from './testing.ts'

const read = issue()

test('a decision wins over what was read before it, not over what was read after', () => {
  const before = performance.now() - 1
  expect(decisions.stateOf(read, before)).toBe('todo')
  decisions.record(read.id, 'resolved')
  expect(decisions.stateOf(read, before)).toBe('resolved')
  expect(decisions.stateOf(read, performance.now() + 1)).toBe('todo')
  expect(decisions.stateOf(issue({id: 4}), before)).toBe('todo')
})
