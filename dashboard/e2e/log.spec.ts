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
    lines: [logged('The first of all', 'debug', 0)],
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
  await expect(rows.last()).toContainText('The first of all')
  await expect(older).toHaveCount(0)
  await page.clock.runFor(60_000)
  await expect(rows).toHaveCount(4)
})

test('an empty screen says why', async ({page, api}) => {
  const empty = {lines: [], next: null, reached_us: null, any: false}
  api.answers['log'] = empty
  await page.goto('/log')
  await expect(page.getByText('VEILLE_LOGS=true')).toBeVisible()
  api.answers['log'] = {...empty, any: true}
  await page.goto('/log?q=absent')
  await expect(page.getByText('No line found in this period.')).toBeVisible()
  api.answers['log'] = {...empty, next: '20000-1', reached_us: 1_766_000_000_000_000, any: true}
  await page.goto('/log?q=rare')
  await expect(page.getByText('Searched back to Dec 17, 20:33.')).toBeVisible()
  await expect(page.getByRole('button', {name: 'Show older lines'})).toBeVisible()
})

test('lines written outside of any request make a trace of their own', async ({page, api}) => {
  api.answers['traces/8'] = [event('log', {flags: 3, status: 200, label: 'Worker started'})]
  await page.goto('/traces/8')
  await expect(page.getByText('Worker started')).toBeVisible()
  await expect(page.getByText('No summary received')).toHaveCount(0)
})
