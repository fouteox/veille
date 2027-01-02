import type {Route} from '@playwright/test'
import {event, logged} from './data.ts'
import {expect, settled, test, texts} from './fixtures.ts'

test('the log is searched, and each line leads to its trace', async ({page, api}) => {
  await page.goto('/log')
  const rows = page.locator('tbody tr')
  expect(await texts(rows)).toEqual([
    expect.stringMatching(/^View the trace, Dec 22, 00:12:12 error Order 290255 refused$/),
    expect.stringMatching(/^View the trace, Dec 22, 00:12:11 warning Stock is low, .*… Full text$/),
    expect.stringMatching(/^View the trace, Dec 22, 00:12:10 info Order 290255 received from \[email\] user_id=4821$/)
  ])
  await page.getByRole('searchbox').fill(' order 290255 ')
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL('/log?q=order+290255')
  // The keyboard stays there, to search again.
  await expect(page.getByRole('searchbox')).toBeFocused()
  const level = page.getByRole('group', {name: 'Level'})
  for (const [name, chosen] of [
    ['Errors', '&level=error'],
    ['All', ''],
    ['Warnings and errors', '&level=warning']
  ] as const) {
    await level.getByRole('link', {name, exact: true}).click()
    await expect(page).toHaveURL(`/log?q=order+290255${chosen}`)
    await expect(level.locator('[aria-current]')).toHaveText(name)
  }
  await page.getByRole('link', {name: '7 days'}).click()
  await settled(page)
  expect(api.asked.filter(path => path.startsWith('log')).at(-1)).toBe('log?period=7d&q=order+290255&level=300')
  await expect(page.getByRole('searchbox')).toHaveValue('order 290255')

  await rows.first().getByRole('link', {name: 'View the trace, Dec 22, 00:12:12'}).click()
  await expect(page.getByRole('heading', {name: 'GET /blog', level: 1})).toBeVisible()
  // An issue is as old as the line that led to it.
  await expect(page.locator('.issues a').first()).toHaveAttribute('href', /period=7d$/)
  // Back to the same search.
  await page.getByRole('link', {name: 'Back'}).click()
  await expect(page).toHaveURL('/log?q=order+290255&level=warning&period=7d')
})

test('older lines come after the others, and stay when the traffic is read again', async ({page, api}) => {
  api.answers['log?before=20000-101'] = {
    lines: [{...logged('The first of all', 'debug', 0), cut: true}],
    next: null,
    reached_us: 0,
    any: true
  }
  await page.goto('/log?q=order&level=warning')
  const rows = page.locator('tbody tr')
  await expect(rows).toHaveCount(3)
  const older = page.getByRole('button', {name: 'Show older lines'})
  api.failures['log'] = 429
  await older.click()
  await expect(page.getByText('Too many reads at the same time.')).toBeVisible()
  delete api.failures['log']
  await older.press('Enter')
  await expect(rows).toHaveCount(4)
  // The button is gone: the keyboard goes on with the first of these lines.
  await expect(rows.last().getByRole('link')).toBeFocused()
  expect(api.asked.at(-1)).toBe('log?period=24h&q=order&level=300&before=20000-101')
  await expect(rows.last()).toContainText('The first of all…')
  await expect(older).toHaveCount(0)
  await expect(page.getByText('Too many reads at the same time.')).toHaveCount(0)
  const read = page.waitForResponse('**/api/traffic')
  await page.clock.runFor(60_000)
  await read
  await settled(page)
  await expect(rows).toHaveCount(4)
})

test('the end of the log is not an empty search', async ({page, api}) => {
  api.answers['log?before=20000-101'] = {lines: [], next: null, reached_us: 1_766_000_000_000_000, any: true}
  await page.goto('/log')
  const said = page.getByRole('main').getByRole('status')
  await expect(page.locator('tbody tr')).toHaveCount(3)
  await expect(said).toHaveText('3 rows')
  const older = page.getByRole('button', {name: 'Show older lines'})
  await older.click()
  await expect(older).toHaveCount(0)
  await expect(said).toHaveText('3 rows')
})

test('older lines are asked for once, and forgotten when another search starts', async ({page, api}) => {
  const held: Route[] = []
  await page.route('**/api/log?*before=*', route => held.push(route))
  await page.goto('/log')
  const older = page.getByRole('button', {name: 'Show older lines'})
  await older.dblclick()
  await expect(older).toHaveAttribute('aria-disabled', 'true')
  expect(held).toHaveLength(1)
  await page.getByRole('link', {name: 'Warnings and errors'}).click()
  await settled(page)
  await held[0]?.fulfill({json: api.answers['log']})
  await expect(older).toHaveAttribute('aria-disabled', 'false')
  await expect(page.locator('tbody tr')).toHaveCount(3)
  // The new search does not wait for the old one.
  await older.click()
  await page.getByRole('link', {name: 'All', exact: true}).click()
  await settled(page)
  await older.click()
  await expect.poll(() => held).toHaveLength(3)
})

test('what is typed stays when the traffic is read again', async ({page}) => {
  await page.goto('/log')
  const field = page.getByRole('searchbox')
  await field.fill('order 29')
  const read = page.waitForResponse('**/api/traffic')
  await page.clock.runFor(60_000)
  await read
  await settled(page)
  await expect(field).toHaveValue('order 29')
  // Nor does another level, nor another period.
  for (const name of ['Warnings and errors', '7 days']) {
    await page.getByRole('link', {name}).click()
    await expect(page.getByRole('link', {name})).toHaveAttribute('aria-current', 'true')
    await settled(page)
    await expect(field).toHaveValue('order 29')
  }
  await page.getByRole('button', {name: 'Refresh'}).click()
  await settled(page)
  await expect(field).toHaveValue('order 29')
  // The browser goes back to the search before, not to what was typed.
  await field.press('Enter')
  await expect(page).toHaveURL('/log?level=warning&period=7d&q=order+29')
  await page.goBack()
  await expect(field).toHaveValue('')
})

test('the same search again reads the lines that came since', async ({page, api}) => {
  await page.goto('/log?q=order')
  const rows = page.locator('tbody tr')
  await expect(rows).toHaveCount(3)
  api.answers['log'] = {lines: [logged('Order paid', 'info', 1)], next: null, reached_us: 0, any: true}
  const steps = await page.evaluate(() => history.length)
  await page.getByRole('button', {name: 'Search', exact: true}).click()
  await expect(rows).toHaveCount(1)
  // And the button back leaves it at once.
  expect(await page.evaluate(() => history.length)).toBe(steps)
})

test('the lines still awaited do not move another screen', async ({page, api}) => {
  const lines = Array.from({length: 97}, () => logged('One of the first', 'debug', 0))
  api.answers['log?before=20000-101'] = {lines, next: null, reached_us: 0, any: true}
  await page.goto('/log')
  await page.getByRole('button', {name: 'Show older lines'}).click()
  await expect(page.locator('tbody tr')).toHaveCount(100)
  await page.locator('tbody a').last().click()
  await expect(page.getByRole('heading', {name: 'GET /blog', level: 1})).toBeVisible()
  const held = Promise.withResolvers<Route>()
  await page.route('**/api/log?*before=*', route => held.resolve(route))
  await page.goBack()
  const route = await held.promise
  await page.setViewportSize({width: 1340, height: 300})
  await page.getByRole('link', {name: 'SQL', exact: true}).click()
  await expect(page).toHaveURL('/queries')
  await settled(page)
  const answer = page.waitForResponse('**/api/log?*before=*')
  await route.fulfill({json: api.answers['log?before=20000-101']})
  await answer
  await settled(page)
  expect(await page.evaluate(() => scrollY)).toBe(0)
})

test('the button back finds the older lines, at the same place', async ({page, api}) => {
  const lines = Array.from({length: 97}, () => logged('One of the first', 'debug', 0))
  api.answers['log?before=20000-101'] = {lines, next: null, reached_us: 0, any: true}
  await page.goto('/log')
  const rows = page.locator('tbody tr')
  await page.getByRole('button', {name: 'Show older lines'}).click()
  await expect(rows).toHaveCount(100)
  await rows.last().getByRole('link').click()
  await expect(page.getByRole('heading', {name: 'GET /blog', level: 1})).toBeVisible()
  await page.goBack()
  await expect(rows).toHaveCount(100)
  await expect(rows.last()).toBeInViewport()
})

test('another search forgets a failure', async ({page, api}) => {
  await page.goto('/log')
  await expect(page.locator('tbody tr')).toHaveCount(3)
  api.failures['log'] = 429
  await page.getByRole('button', {name: 'Show older lines'}).click()
  await expect(page.getByText('Too many reads at the same time.')).toBeVisible()
  delete api.failures['log']
  api.answers['log'] = {lines: [], next: null, reached_us: null, any: true}
  await page.getByRole('searchbox').fill('absent')
  await page.keyboard.press('Enter')
  await expect(page.getByText('No line found in this period.')).toBeVisible()
})

test('the log says how to turn it on, and what stays visible in it', async ({page, api}) => {
  api.answers['log'] = {lines: [], next: null, reached_us: null, any: false}
  await page.goto('/')
  await page.getByRole('link', {name: 'Log', exact: true}).click()
  await expect(page.getByText('VEILLE_LOGS=true')).toBeVisible()
  await expect(page.getByText('The rest stays visible: names')).toBeVisible()
  // There is nothing to search.
  await expect(page.getByRole('searchbox')).toHaveCount(0)
  await expect(page.getByRole('link', {name: /^(Warnings and errors|7 days)$/})).toHaveCount(0)
})

test('a search that stopped before the end says how far it went', async ({page, api}) => {
  api.answers['log'] = {lines: [], next: '20000-1', reached_us: 1_766_000_000_000_000, any: true}
  await page.goto('/log?q=rare')
  await expect(page.getByText('Searched back to Dec 17, 20:33.')).toBeVisible()
  await expect(page.getByRole('button', {name: 'Show older lines'})).toBeVisible()
})

test('lines written outside of any request make a trace of their own', async ({page, api}) => {
  api.answers['traces/8'] = [event('log', {flags: 3, status: 200, label: 'Worker started'})]
  await page.goto('/traces/8')
  await expect(page.getByText('Worker started')).toBeVisible()
  await expect(page.getByText('No summary received')).toHaveCount(0)
  // A job that was killed follows its request, and never said how it ended.
  api.answers['traces/8'] = [event('request'), event('log', {flags: 3, status: 200, label: 'Importing', entry_id: '2'})]
  await page.goto('/traces/8?again')
  await expect(page.getByText('Importing')).toBeVisible()
  await expect(page.getByText('No summary received')).toBeVisible()
})
