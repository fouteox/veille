import type {Page, Route} from '@playwright/test'
import {cost, exception, total} from './data.ts'
import {attributes, expect, hide, settled, test, texts} from './fixtures.ts'

const rows = (page: Page) => page.locator('tbody tr')
const figures = (page: Page) => page.locator('.figures')
const menu = (page: Page, name: string) => page.getByRole('navigation', {name: 'Screens'}).getByRole('link', {name})
const view = (page: Page, name: string) => page.getByRole('navigation', {name: 'Views'}).getByRole('link', {name})
const refresh = (page: Page) => page.getByRole('button', {name: 'Refresh'})

test('exceptions show their dates and their stack', async ({page}) => {
  await page.goto('/issues')
  await view(page, 'Errors').click()
  await expect(page).toHaveURL('/exceptions')
  await expect(page).toHaveTitle('Errors · Veille')
  await expect(menu(page, 'Issues')).toHaveAttribute('aria-current', 'page')
  await expect(view(page, 'Errors')).toHaveAttribute('aria-current', 'page')
  // A date moves on without a refresh.
  const seen = rows(page).first().getByRole('time')
  await expect(seen).toHaveText('12h ago')
  await page.clock.runFor(13 * 60_000)
  await expect(seen).toHaveText('13h ago')
  // An open stack stays that of its row when the filter takes away the row above.
  await rows(page).last().getByRole('button').click()
  await expect(rows(page).last().locator('.stack span')).toHaveCount(2)
  await page.getByLabel('Filter').fill('beta')
  await expect(rows(page)).toHaveCount(1)
  await expect(rows(page).locator('.stack span')).toHaveCount(2)
})

test('an error whose type says nothing has its message for a name', async ({page, api}) => {
  api.answers['exceptions'] = [exception('core::io::error::Error', {message: 'no disk', distinct_messages: 1})]
  await page.goto('/exceptions')
  await expect(rows(page).locator('strong')).toHaveText('no disk')
  await expect(rows(page).locator('p')).toHaveText('core::io::error::Error')
  await expect(rows(page)).not.toContainText('different messages')
})

test('a request without a method has only its name', async ({page, api}) => {
  api.answers['routes'] = [total('request', '6', '[unknown]', 1, 0)]
  await page.goto('/routes')
  expect(await texts(rows(page).getByRole('cell').first())).toEqual(['[unknown]'])
})

test('the line that repeats a query can be read and searched', async ({page}) => {
  await page.goto('/n-plus-one')
  await expect(rows(page).locator('.stack')).toHaveText(['app/Blog.php:14'])
  await page.getByLabel('Filter').fill('blog.php')
  await expect(rows(page)).toHaveCount(1)
  // The filter does not follow to another screen.
  await view(page, 'Errors').click()
  await expect(page.getByLabel('Filter')).toHaveValue('')
})

test('a refresh keeps the filter and the focus, and shows the new numbers', async ({page, api}) => {
  await page.goto('/exceptions')
  await page.getByLabel('Filter').fill('beta')
  api.answers['exceptions'] = [exception('Alpha'), exception('Beta', {users: 77})]
  await refresh(page).focus()
  await page.keyboard.press('Enter')
  await expect(rows(page)).toContainText('77 users')
  await expect(rows(page)).toHaveCount(1)
  await expect(refresh(page)).toBeFocused()
})

test('a refresh leaves open the stack that the reader opened', async ({page, api}) => {
  await page.goto('/exceptions')
  await rows(page).last().getByRole('button').click()
  // Another one arrived meanwhile.
  api.answers['exceptions'] = [exception('Gamma'), exception('Alpha'), exception('Beta', {users: 77})]
  await refresh(page).click()
  await expect(rows(page)).toHaveCount(3)
  await expect(rows(page).last()).toContainText('77 users')
  await expect(rows(page).last().locator('.stack span')).toHaveCount(2)
  await expect(rows(page).nth(1).locator('.stack span')).toHaveCount(1)
})

test('a failure says what to do', async ({page, api}) => {
  await page.goto('/exceptions')
  await settled(page)
  api.failures['exceptions'] = 500
  await refresh(page).press('Enter')
  await expect(page.getByRole('alert')).toContainText('The storage does not answer.')
  // The button went away with the list: the keyboard starts again from the title.
  await expect(page.getByRole('heading', {level: 1})).toBeFocused()
  // It can be tried again without leaving the page.
  delete api.failures['exceptions']
  await refresh(page).click()
  await expect(rows(page)).toHaveCount(2)
  await expect(page.getByRole('alert')).toHaveCount(0)
  // An answer of another version, which leaves a trace for those who look for the reason.
  api.logged.push(expect.stringContaining('ValiError'))
  api.answers['exceptions'] = [{exception_class: 'Alpha'}]
  await page.goto('/exceptions')
  await expect(page.getByRole('alert')).toContainText('Reload the page.')
  await page.goto('/nowhere')
  await expect(page.getByRole('alert')).toContainText('Unknown address.')
  // No period would change it.
  await expect(page.getByRole('group', {name: 'Period'})).toHaveCount(0)
  await menu(page, 'Routes').click()
  await expect(rows(page)).toHaveCount(1)
})

test('an empty list is good news, not a failure', async ({page, api}) => {
  await page.goto('/routes')
  await view(page, 'Slow requests').click()
  // Only a failure is in red, not every status.
  await expect(rows(page).locator('.red')).toHaveText(['500'])
  api.answers['slow-requests'] = []
  await refresh(page).click()
  await expect(page.getByRole('status').last()).toHaveText('No request took longer than 1s.')
})

test('the period is in the address and follows from one screen to the next', async ({page}) => {
  await page.goto('/exceptions')
  const period = page.getByRole('group', {name: 'Period'}).locator('[aria-current]')
  await expect(period).toHaveText('24 h')
  await page.getByRole('link', {name: '30 days'}).click()
  await expect(page).toHaveURL('/exceptions?period=30d')
  await expect(period).toHaveText('30 days')
  // The keyboard stays on the choice.
  await expect(period).toBeFocused()
  await expect(view(page, 'N+1')).toHaveAttribute('href', '/n-plus-one?period=30d')
  // What is no longer kept is announced, instead of a wrong total.
  await expect(page.getByText('Data kept since')).toBeVisible()
  await expect(page.locator('.chart .unknown')).toHaveCount(1)
  await page.getByRole('slider').press('Home')
  await expect(page.getByRole('slider')).toHaveAttribute('aria-valuetext', 'Dec 17, 20:31 to 20:32 · nothing kept')
  await rows(page).first().getByRole('link', {name: 'View →'}).click()
  await expect(page.getByRole('heading', {name: 'Timeline'})).toBeVisible()
  // The new screen is read aloud.
  await expect(page.locator('#svelte-announcer')).toHaveText('App\\Jobs\\Send · Veille')
  await expect(page.getByRole('group', {name: 'Period'})).toHaveCount(0)
  await expect(menu(page, 'Issues')).toHaveAttribute('aria-current', 'page')
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/exceptions?period=30d')
  await menu(page, 'Routes').click()
  await expect(page).toHaveURL('/routes?period=30d')
  await expect(page.getByText('Calls per 6 hours')).toBeVisible()
  await expect(page.getByText('Data kept')).toHaveCount(0)
  await page.getByRole('link', {name: '24 h'}).click()
  await expect(page).toHaveURL('/routes')
  await expect(page.getByText('Calls per 15 minutes')).toBeVisible()
})

test('routes have four orders, without asking the server again', async ({page, api}) => {
  api.answers['routes'] = [
    total('request', '1', 'GET /fast', 90, 0, {p95_us: 10}),
    total('request', '2', 'GET /broken', 20, 3, {p95_us: 20}),
    total('request', '3', 'GET /slow', 5, 1, {
      p95_us: 30,
      client_errors: 4,
      client_errors_by_status: {404: 1, 422: 3}
    }),
    total('request', '4', 'GET /unknown', 1, 0, {p95_us: null})
  ]
  await page.goto('/routes?period=30d')
  await expect(rows(page)).toHaveCount(4)
  await settled(page)
  expect(await texts(figures(page))).toEqual(['Calls 116 Errors 4 3.4% Client errors 4 3.4%'])
  api.asked.length = 0
  const order = page.getByRole('group', {name: 'Order'})
  for (const [name, routes] of [
    ['Client errors', ['/slow']],
    ['With errors', ['/broken', '/slow']],
    ['Slowest', ['/slow', '/broken', '/fast', '/unknown']],
    ['Most called', ['/fast', '/broken', '/slow', '/unknown']],
    ['With errors', ['/broken', '/slow']]
  ] as const) {
    await order.getByRole('link', {name}).click()
    await expect(rows(page).locator('td:first-child code')).toHaveText([...routes])
  }
  expect(api.asked).toEqual([])
  await expect(page).toHaveURL('/routes?period=30d&order=errors')
  expect((await texts(rows(page).last().getByRole('cell')))[3]).toBe('4 3 × 422, 1 × 404')
  // The order stays after a trace, and when a route is chosen then left.
  await rows(page).first().getByRole('link', {name: 'View →'}).click()
  await expect(page.getByRole('heading', {name: 'Timeline'})).toBeVisible()
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(rows(page)).toHaveCount(2)
  await rows(page).first().getByRole('link', {name: '/broken'}).click()
  await expect(page).toHaveURL('/routes?period=30d&order=errors&key=2')
  await settled(page)
  expect(await texts(figures(page))).toEqual(['Calls 20 Errors 3 15% Client errors 0'])
  await page.getByRole('link', {name: 'Show all'}).click()
  await expect(page).toHaveURL('/routes?period=30d&order=errors')
  api.answers['routes'] = [total('request', '5', 'GET /a', 1234, 0)]
  await refresh(page).click()
  await expect(page.getByText('No errors in this period.')).toBeVisible()
  await order.getByRole('link', {name: 'Client errors'}).click()
  await expect(page.getByText('No client errors in this period.')).toBeVisible()
})

test('an order the screen does not offer is ignored', async ({page}) => {
  await page.goto('/jobs?order=client_errors')
  await expect(page.getByRole('group', {name: 'Order'}).locator('[aria-current]')).toHaveText('Most frequent')
  await expect(page.locator('table:not([aria-label]) tbody tr')).toHaveCount(3)
})

test('the chart of one route is read with the keyboard', async ({page}) => {
  await page.goto('/routes')
  await rows(page).getByRole('link', {name: '/a'}).click()
  await expect(page).toHaveURL('/routes?key=5')
  await expect(page.getByRole('heading', {name: 'GET /a'})).toBeVisible()
  // Its new title is what a screen reader says.
  await expect(page).toHaveTitle('GET /a · Routes · Veille')
  await expect(rows(page)).toHaveClass(/chosen/)
  // Ten calls, none, then four, one of them with an error. The line of the durations stops where nothing was measured.
  await expect(page.locator('.chart .failed')).toHaveCount(1)
  expect(await attributes(page.locator('.chart svg svg').first().locator('rect'), 'height')).toEqual([
    '100',
    '40',
    '10'
  ])
  await expect(page.locator('.chart path')).toHaveAttribute('d', /^M0\.5 [\d.]+h0M2\.5 [\d.]+h0$/)
  const slider = page.getByRole('slider')
  const reading = page.locator('.reading')
  const [first, second, last] = [
    'Dec 17, 20:31 to 20:32 · 10 · 0 with errors · p95 2ms',
    'Dec 17, 20:32 to 20:33 · 0 · 0 with errors · p95 —',
    'Dec 17, 20:33 to now · 4 · 1 with errors · p95 900ms'
  ]
  const drawing = page.locator('.chart .drawing')
  // A finger that explores the screen finds the cursor all over the drawing.
  expect(await slider.boundingBox()).toEqual(await page.locator('.chart .drawing > svg').boundingBox())
  await expect(reading).toBeEmpty()
  // The browser only shows the focus after a key.
  await page.keyboard.press('Shift')
  await slider.focus()
  await expect(reading).toHaveText(last)
  await expect(drawing).toHaveCSS('outline-style', 'solid')
  for (const [key, text] of [
    ['ArrowLeft', second],
    ['Home', first],
    ['ArrowRight', second],
    ['End', last]
  ] as const) {
    await page.keyboard.press(key)
    await expect(slider).toHaveAttribute('aria-valuetext', text)
    await expect(reading).toHaveText(text)
  }
  // Then with the mouse, which needs no precision, and which the keyboard follows after a click.
  await slider.blur()
  await expect(reading).toBeEmpty()
  // The end of the first step: a click there does not go to the next one.
  const {width = 0} = (await drawing.boundingBox()) ?? {}
  await drawing.hover({position: {x: width / 3 - 5, y: 60}})
  await expect(reading).toHaveText(first)
  await page.mouse.down()
  await page.mouse.up()
  await expect(slider).toBeFocused()
  await expect(drawing).toHaveCSS('outline-style', 'none')
  await expect(reading).toHaveText(first)
  await expect(slider).toHaveValue('0')
  await page.keyboard.press('ArrowRight')
  await expect(reading).toHaveText(second)
  // Nor does a click at the start of the last step go to the one before.
  await drawing.click({position: {x: (width * 2) / 3 + 5, y: 60}})
  await expect(slider).toHaveValue('2')
  await page.mouse.move(0, 0)
  await expect(reading).toBeEmpty()
  // A finger reads as soon as it touches, and may slide out of the drawing.
  await slider.dispatchEvent('pointerdown', {clientX: 5000})
  await expect(reading).toHaveText(last)
  await slider.dispatchEvent('pointermove', {clientX: -50})
  await expect(reading).toHaveText(first)
  await page.getByRole('link', {name: 'Show all'}).click()
  await expect(page).toHaveURL('/routes')
  await expect(page.getByRole('heading', {name: 'GET /a'})).toHaveCount(0)
})

test('without its chart, the list stays and says that it may be incomplete', async ({page, api}) => {
  api.failures['charts'] = 502
  await page.goto('/routes')
  await expect(page.getByText('Chart unavailable.')).toBeVisible()
  await expect(rows(page)).toHaveCount(1)
})

test('jobs and queues, then the runs of one job', async ({page, api}) => {
  await page.goto('/jobs?period=30d')
  await expect(page.getByText('Runs per 6 hours')).toBeVisible()
  const queues = page.getByRole('table', {name: 'Queues'}).locator('tbody tr')
  expect(await texts(queues.last().getByRole('cell'))).toEqual(['slow', '1', '0', '—', '—'])
  const jobs = page.locator('table:not([aria-label]) tbody tr')
  expect(await texts(jobs.locator('td:first-child'))).toEqual([
    'JOB App\\Jobs\\Send',
    'CRON App\\Jobs\\Send',
    'CMD artisan report'
  ])
  await expect(jobs.nth(1).getByRole('link').first()).toHaveAttribute('href', '/runs/task/3?period=30d')
  await expect(jobs.nth(2).getByRole('link').first()).toHaveAttribute('href', '/runs/command/8?period=30d')
  await jobs.first().getByRole('link', {name: 'Send'}).click()
  await expect(page.getByRole('heading', {name: 'App\\Jobs\\Send'})).toBeVisible()
  await expect(menu(page, 'Jobs and tasks')).toHaveAttribute('aria-current', 'page')
  expect(await texts(rows(page).locator('td:nth-child(2)'))).toEqual([
    'Succeeded, error reported',
    'Failed, will retry',
    'Failed for good'
  ])
  const lastCells = await texts(rows(page).last().getByRole('cell'))
  expect(lastCells.slice(2, 4)).toEqual(['—', '—'])
  expect(lastCells.at(-1)).toBe('—')
  await expect(page.getByText('Runs kept since')).toBeVisible()
  await page.getByRole('link', {name: 'With errors'}).click()
  await expect(page).toHaveURL('/runs/job/3?period=30d&order=errors')
  await settled(page)
  expect(api.asked).toContain('runs/job/3?period=30d&order=errors')
  // A trace goes back to the same runs.
  await rows(page).first().getByRole('link', {name: 'View →'}).click()
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/runs/job/3?period=30d&order=errors')
})

test('without anything to show, the order can still be changed', async ({page}) => {
  await page.goto('/runs/task/3?order=longest')
  await expect(page.getByRole('status').last()).toHaveText('No runs to show.')
  await expect(page.getByRole('group', {name: 'Order'}).locator('[aria-current]')).toHaveText('Longest')
  // Only a job, a command or a task has runs.
  await page.goto('/runs/request/3')
  await expect(page.getByRole('alert')).toContainText('Unknown address.')
})

test('a long query is folded, and one without its text is still counted', async ({page, api}) => {
  const long = `select ${'a, '.repeat(200)}b`
  api.answers['queries'] = [cost('4', long), cost('9', null)]
  await page.goto('/queries')
  await expect(rows(page)).toHaveCount(2)
  await expect(rows(page).last()).toContainText('SQL text not kept')
  await expect(rows(page).last()).toContainText('25% of the total')
  const text = rows(page).first().locator('code')
  await expect(text).toHaveText(`${long.slice(0, 300)}…`)
  await page.getByRole('button', {name: 'Full text'}).click()
  await expect(text).toHaveText(long)
  await expect(page.getByRole('button', {name: 'Collapse'})).toHaveAttribute('aria-expanded', 'true')
})

test('the start of a list too long is not sorted: the worst may be elsewhere', async ({page, api}) => {
  const services = Array.from({length: 100}, (_, index) => cost(String(index), `service-${index}`, 0))
  api.answers['outgoing-requests'] = services.slice(1)
  await page.goto('/outgoing-requests?order=errors')
  await expect(page.getByText('No errors in this period.')).toBeVisible()
  api.answers['outgoing-requests'] = services
  await refresh(page).click()
  await expect(page.getByText('First 100 results only')).toBeVisible()
  await expect(rows(page)).toHaveCount(100)
  await expect(page.getByRole('group', {name: 'Order'})).toHaveCount(0)
  // Nor is what the filter does not find always missing.
  await page.getByLabel('Filter').fill('service-100')
  await expect(page.getByText('No results among the first 100.')).toBeVisible()
})

test('what is shown stays in place, and is said to be busy, until the next screen', async ({page}) => {
  await page.goto('/exceptions')
  await settled(page)
  const held = Promise.withResolvers<Route>()
  await page.route('**/api/routes?*', route => held.resolve(route))
  await menu(page, 'Routes').click()
  await expect(page.locator('main [aria-busy="true"]').getByText('Alpha', {exact: true})).toBeVisible()
  await (await held.promise).fallback()
  await expect(page.getByRole('heading', {name: 'Routes', level: 1})).toBeVisible()
  await settled(page)
})

test('the number of rows found is said', async ({page}) => {
  await page.goto('/exceptions')
  const said = page.locator('main').getByRole('status')
  await expect(said).toHaveText(['2 rows', ''])
  await page.getByLabel('Filter').fill('BETA')
  await expect(said).toHaveText(['1 row', ''])
  await page.getByLabel('Filter').fill('gamma')
  await expect(said).toHaveText(['0 rows', 'No results for this filter.'])
})

test('a page open during an update of Veille loads the new one', async ({page}) => {
  await page.goto('/exceptions')
  await settled(page)
  await page.evaluate(() => document.documentElement.classList.add('old'))
  await page.route('**/_app/version.json', route => route.fulfill({json: {version: 'next'}}))
  // SvelteKit asks for the version when the reader comes back to the tab.
  const checked = page.waitForResponse('**/_app/version.json')
  await hide(page, false)
  await checked
  await menu(page, 'Routes').click()
  await expect(page).toHaveURL('/routes')
  await expect(rows(page)).toHaveCount(1)
  await expect(page.locator('html')).not.toHaveClass('old')
})

test('a long list goes on, even on a busy machine that gives several changes at once', async ({page, api}) => {
  api.answers['routes'] = Array.from({length: 400}, (_, index) =>
    total('request', String(index), `GET /r${index}`, 1, 0)
  )
  await page.addInitScript(() => {
    globalThis.IntersectionObserver = class extends IntersectionObserver {
      constructor(callback: IntersectionObserverCallback, options?: IntersectionObserverInit) {
        // "Not in sight" only arrives with what follows it.
        const waiting: IntersectionObserverEntry[] = []
        super((changes, observer) => {
          waiting.push(...changes)
          if (waiting.length > 1) callback(waiting.splice(0), observer)
        }, options)
      }
    }
  })
  await page.goto('/routes')
  await expect(rows(page)).toHaveCount(200)
  await settled(page)
  await page.evaluate(() => scrollTo(0, document.body.scrollHeight))
  await expect(rows(page)).toHaveCount(400)
})

test('a long list comes in parts, but its total and its filter cover it all', async ({page, api}) => {
  api.answers['routes'] = Array.from({length: 1000}, (_, index) =>
    total('request', String(index), `GET /r${index}`, 1, 0)
  )
  await page.goto('/routes')
  await expect(rows(page)).toHaveCount(200)
  await expect(page.getByText('1,000 rows')).toBeVisible()
  await expect(page.getByText('results only')).toHaveCount(0)
  const filter = page.getByLabel('Filter')
  await filter.fill('/r999')
  await expect(rows(page)).toHaveCount(1)
  await filter.fill('')
  await expect(rows(page)).toHaveCount(200)
  for (const count of [400, 600, 800, 1000]) {
    await page.evaluate(() => scrollTo(0, document.body.scrollHeight))
    await expect.poll(() => rows(page).count()).toBeGreaterThanOrEqual(count)
  }
  await expect(page.getByRole('button', {name: 'Show more'})).toHaveCount(0)
})

test('a long list stays where it is when the traffic is read again, and after a trace', async ({page, api}) => {
  api.answers['routes'] = Array.from({length: 400}, (_, index) =>
    total('request', String(index), `GET /r${index}`, 1, 400 - index)
  )
  await page.goto('/routes?order=errors')
  await page.getByLabel('Filter').fill('/r')
  await rows(page).last().scrollIntoViewIfNeeded()
  await expect(rows(page)).toHaveCount(400)
  const row = rows(page).nth(350)
  await row.getByRole('link', {name: 'View →'}).focus()
  await expect(row).toBeInViewport()
  const read = page.waitForResponse('**/api/traffic')
  await page.clock.runFor(60_000)
  await read
  await settled(page)
  await expect(rows(page)).toHaveCount(400)
  await expect(row.getByRole('link', {name: 'View →'})).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page.getByRole('heading', {name: 'Timeline'})).toBeVisible()
  await page.goBack()
  await expect(row).toBeInViewport()
  await expect(page.getByLabel('Filter')).toHaveValue('/r')
})
