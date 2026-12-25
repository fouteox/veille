import type {Route} from '@playwright/test'
import {event, logged} from './data.ts'
import {expect, settled, test, texts} from './fixtures.ts'

test('the log is searched, and each line leads to its trace', async ({page, api}) => {
  await page.goto('/log')
  const rows = page.locator('tbody tr')
  expect(await texts(rows)).toEqual([
    expect.stringMatching(/^Dec 22, 00:12:12 error Order 290255 refused$/),
    expect.stringMatching(/^Dec 22, 00:12:11 warning Stock is low, .*… Full text$/),
    expect.stringMatching(/^Dec 22, 00:12:10 info Order 290255 received from \[email\] user_id=4821$/)
  ])
  await page.getByRole('searchbox').fill(' order 290255 ')
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL('/log?q=order+290255')
  await page.getByRole('link', {name: 'Warnings and errors'}).click()
  await expect(page).toHaveURL('/log?q=order+290255&level=warning')
  await expect(page.getByRole('link', {name: 'Warnings and errors'})).toHaveAttribute('aria-current', 'true')
  await page.getByRole('link', {name: '7 days'}).click()
  await settled(page)
  expect(api.asked.filter(path => path.startsWith('log')).at(-1)).toBe('log?period=7d&q=order+290255&level=300')
  await expect(page.getByRole('searchbox')).toHaveValue('order 290255')

  await rows.first().getByRole('link').click()
  await expect(page.getByRole('heading', {name: 'GET /blog', level: 1})).toBeVisible()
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
  await page.goto('/log')
  const rows = page.locator('tbody tr')
  await expect(rows).toHaveCount(3)
  const older = page.getByRole('button', {name: 'Show older lines'})
  api.failures['log'] = 429
  await older.click()
  await expect(page.getByText('Too many reads at the same time.')).toBeVisible()
  delete api.failures['log']
  await older.click()
  await expect(rows).toHaveCount(4)
  await expect(rows.last()).toContainText('The first of all…')
  await expect(older).toHaveCount(0)
  await expect(page.getByText('Too many reads at the same time.')).toHaveCount(0)
  const read = page.waitForResponse('**/api/traffic')
  await page.clock.runFor(60_000)
  await read
  await settled(page)
  await expect(rows).toHaveCount(4)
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
})

test('the button back finds the older lines', async ({page, api}) => {
  const last = {lines: [logged('The first of all', 'debug', 0)], next: null, reached_us: 0, any: true}
  api.answers['log?before=20000-101'] = last
  await page.goto('/log')
  const rows = page.locator('tbody tr')
  await page.getByRole('button', {name: 'Show older lines'}).click()
  await expect(rows).toHaveCount(4)
  await rows.last().getByRole('link').click()
  await expect(page.getByRole('heading', {name: 'GET /blog', level: 1})).toBeVisible()
  await page.goBack()
  await expect(rows).toHaveCount(4)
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

test('an empty screen says why', async ({page, api}) => {
  const empty = {lines: [], next: null, reached_us: null, any: true}
  api.answers['log'] = empty
  await page.goto('/log?q=absent')
  await expect(page.getByText('No line found in this period.')).toBeVisible()
  api.answers['log'] = {...empty, next: '20000-1', reached_us: 1_766_000_000_000_000}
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
