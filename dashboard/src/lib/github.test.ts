import {expect, test} from 'vite-plus/test'
import {codeLinks} from './github.ts'

const {lineOf} = codeLinks('https://github.com/acme/shop', '4f1c0a9b2d3e')

test('a line leads to the code of its version', () => {
  const root = 'https://github.com/acme/shop/blob/4f1c0a9b2d3e'
  expect(lineOf('app/Orders.php:12 App\\Orders->refuse')).toBe(`${root}/app/Orders.php#L12`)
  expect(lineOf('main.go:7')).toBe(`${root}/main.go#L7`)
  expect(lineOf('src/http/orders.rs:42 <app::Refund as app::Payment>::send')).toBe(`${root}/src/http/orders.rs#L42`)
  expect(lineOf('src/main.rs:12')).toBe(`${root}/src/main.rs#L12`)
  // The line of a template is not known.
  expect(lineOf('resources/views/my page.blade.php')).toBe(`${root}/resources/views/my%20page.blade.php`)
})

test('what the repository does not hold leads nowhere', () => {
  for (const line of [
    '',
    'vendor/laravel/framework/Pipeline.php:180 handle',
    '[internal] array_map',
    '[external]/tool.php:4 run',
    '[closure]:4',
    './nptl/pthread_create.c:447 start_thread',
    '[3 frames omitted]',
    'caused by: PDOException app/Db.php:2',
    // These would lead to another repository.
    '../../../../evil/repo/raw/main/a.php:3',
    'app/../../../evil/a.php:3'
  ])
    expect(lineOf(line)).toBe('')
  expect(codeLinks('https://github.com/acme/shop', '../..').lineOf('app/a.php:3')).toBe('')
  // Dots alone in a name are only a name.
  expect(lineOf('app/..a.php:3')).toMatch(/\/app\/\.\.a\.php#L3$/)
})

test('the application can be in a folder, and its version unknown or a tag', () => {
  const folder = 'https://git.test/acme/shop/apps/api'
  expect(codeLinks(folder, '').lineOf('src/main.go:3')).toBe(
    'https://git.test/acme/shop/blob/HEAD/apps/api/src/main.go#L3'
  )
  expect(codeLinks(folder, 'release/1.4#2').lineOf('a.go:3')).toBe(
    'https://git.test/acme/shop/blob/release/1.4%232/apps/api/a.go#L3'
  )
  expect(codeLinks(folder, '').newIssue({title: 'A & B', body: 'é'})).toBe(
    'https://git.test/acme/shop/issues/new?title=A+%26+B&body=%C3%A9'
  )
})
