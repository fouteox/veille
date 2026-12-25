import {expect, test} from 'vite-plus/test'
import {stack as words} from '../../../protocol/v1.json' with {type: 'json'}
import stacks from '../../../protocol/stacks.json' with {type: 'json'}
import {digest} from './stack.ts'

const lines = (...stack: string[]) => digest(stack.join('\n'))
const vendor = 'vendor/laravel/framework/src/Illuminate/View/Factory.php:149 Illuminate\\View\\Factory->make'
const own = 'app/Http/Controllers/TagController.php:180 view'

test('a folded stack starts with the code of the application', () => {
  // Once, even when it calls itself.
  expect(lines(vendor, own, own, 'public/index.php:20 handle')).toEqual([own])
  expect(lines(vendor, '[external]/routes.php:3 {closure}', 'public/index.php:20')).toEqual([
    '[external]/routes.php:3 {closure}'
  ])
  expect(lines(vendor, '[internal] array_map', 'artisan:16')).toEqual([vendor])
})

test('the notes of the agent stay in sight', () => {
  const cause = 'caused by: PDOException vendor/laravel/framework/src/Illuminate/Database/Connection.php:838'
  expect(lines(cause, vendor, own, '[12 frames omitted]', 'public/index.php:20')).toEqual([
    cause,
    own,
    '[12 frames omitted]'
  ])
})

test('it knows the words of the agents', () => {
  const notes = [`${words.cause}PDOException`, words.one_omitted, words.omitted]
  expect(lines(...notes, `${words.internal} f`, `${words.external}a.php:3`, own)).toEqual([...notes, own])
})

test('a folded stack shows the line by which the server groups the exceptions', () => {
  for (const {stack, line} of stacks) expect(lines(...stack)).toContain(line)
})
