import {expect, test} from 'vite-plus/test'
import type {Repository} from './api/schemas.ts'
import {codeLinks} from './code.ts'

const shop: Repository = {service: 'github', address: 'https://github.com/acme/shop', folder: ''}
const {lineOf} = codeLinks(shop, '4f1c0a9b2d3e')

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
    '@Shop/orders.html.twig:12',
    'storage/framework/views/0a1b.php:3',
    'var/cache/prod/twig/ab/deleted.php:9',
    '[3 frames omitted]',
    'caused by: PDOException app/Db.php:2',
    // These would lead to another repository.
    '../../../../evil/repo/raw/main/a.php:3',
    'app/../../../evil/a.php:3'
  ])
    expect(lineOf(line)).toBe('')
  expect(codeLinks(shop, '..').lineOf('app/a.php:3')).toBe('')
  // Dots alone in a name are only a name.
  expect(lineOf('app/..a.php:3')).toMatch(/\/app\/\.\.a\.php#L3$/)
})

// Without a version, in a folder of the repository, then with a version that needs care.
test.for([
  [
    {service: 'github', address: 'https://git.test/acme/shop'},
    '/blob/HEAD/apps/my%20api/app/my%20A.php#L3',
    '/blob/release/1.4%232/app/my%20A.php#L3',
    {service: 'GitHub', form: '/issues/new?title=A+%26+%60B%60&body=%C3%A9'}
  ],
  [
    {service: 'gitlab', address: 'https://gitlab.com/acme/web/shop'},
    '/-/blob/HEAD/apps/my%20api/app/my%20A.php#L3',
    '/-/blob/release/1.4%232/app/my%20A.php#L3',
    {service: 'GitLab', form: '/-/issues/new?issue%5Btitle%5D=%60A+%26+%27B%27%60&issue%5Bdescription%5D=%C3%A9'}
  ],
  [
    {service: 'bitbucket', address: 'https://bitbucket.org/acme/shop'},
    '/src/HEAD/apps/my%20api/app/my%20A.php#lines-3',
    '',
    undefined
  ],
  [
    {service: 'bitbucket_data_center', address: 'https://git.test/projects/ACME/repos/shop'},
    '/browse/apps/my%20api/app/my%20A.php#3',
    '/browse/app/my%20A.php?at=release%2F1.4%232#3',
    undefined
  ]
] as const)('$0 has its own links', ([repository, inFolder, inVersion, issues]) => {
  const {address} = repository
  const line = 'app/my A.php:3 send'
  const latest = codeLinks({...repository, folder: 'apps/my%20api'}, '')
  expect(latest.lineOf(line)).toBe(address + inFolder)
  expect(codeLinks({...repository, folder: ''}, 'release/1.4#2').lineOf(line)).toBe(inVersion && address + inVersion)
  expect(latest.issues?.service).toBe(issues?.service)
  expect(latest.issues?.form('A & `B`', 'é')).toBe(issues && address + issues.form)
})

test('Bitbucket opens a commit or a tag, when its name has no slash', () => {
  const {lineOf: at} = codeLinks({service: 'bitbucket', address: 'https://bitbucket.org/acme/shop', folder: ''}, 'v1#2')
  expect(at('app/a.php:3')).toBe('https://bitbucket.org/acme/shop/src/v1%232/app/a.php#lines-3')
})
