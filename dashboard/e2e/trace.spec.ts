import {detail, event} from './data.ts'
import {attributes, checkAccessibility, expect, settled, test, texts} from './fixtures.ts'

test('a trace shows its entries, their queries and their outgoing requests', async ({page}) => {
  await page.goto('/traces/8')
  await expect(page.getByRole('heading', {name: 'GET /blog', level: 1})).toBeVisible()
  expect(await texts(page.locator('.figures'))).toEqual([
    'Duration 1s Status 200 SQL queries 14 26ms Outgoing requests 2 4ms'
  ])
  await expect(page.getByRole('heading', {name: 'Timeline'})).toContainText('December 17, 2025 at 20:33:20 GMT+1')
  const tables = page.getByRole('table')
  await expect(tables).toHaveCount(2)
  const rows = tables.first().locator('tbody tr')
  // The request, a query, the repeated one on one line, the rejected one and three outgoing requests.
  await expect(rows).toHaveCount(7)
  await expect(page.locator('mark')).toHaveText(['× 12'])
  expect((await texts(rows.nth(2).getByRole('cell'))).at(-1)).toBe('24ms in total')
  await expect(rows.nth(3)).toContainText('database error')
  expect(await texts(page.locator('.outcome'))).toEqual([
    '200',
    '503',
    'No answer',
    '404',
    'Failed for good',
    'warning',
    'error'
  ])
  // All that failed is in red, and nothing else.
  await expect(page.getByRole('main').locator('.red')).toHaveText([
    'database error',
    '503',
    'No answer',
    'DomainException',
    'Failed for good',
    'error'
  ])
  await page.getByRole('button', {name: 'Show the 12 runs'}).click()
  await expect(rows).toHaveCount(7 + 12)
  await expect(rows.nth(3)).toContainText('same SQL query')
  // The time for an entry, then the distance of each query from its start.
  const times = await texts(page.locator('.time'))
  expect(times[0]).toMatch(/^\d\d:\d\d:\d\d\.\d{3}$/)
  expect(times[1]).toBe('+1ms')
  expect(times.at(-4)).toMatch(/^\d\d:\d\d:\d\d\.\d{3} \+1\.5s$/)
  expect(times.at(-1)).toBe('+500ms')
  await expect(page.getByText('Truncated trace')).toHaveCount(0)
  // The exception of the job, above its own table.
  await expect(page.getByText('DomainException')).toBeVisible()
  await expect(page.getByText('No model')).toBeVisible()
  await expect(page.getByText('app/Jobs/Send.php:12')).toBeVisible()
  await expect(page.getByText('attempt 2 · queue high · web-1 · version 4f1c · waited 1.5ms')).toBeVisible()
  // The log before it, among its queries, without a duration.
  const line = tables.last().locator('tbody tr').nth(1)
  await expect(line.locator('rect title')).toHaveText('+100ms')
  expect(await texts(line.getByRole('cell'))).toEqual(['+100ms', 'LOG Stock is low, one left warning', '', ''])
  // Its query, cut by the agent, is placed on the length of this job, not of the trace.
  const query = tables.last().locator('tbody tr').last()
  await expect(query.locator('code')).toHaveText('delete from "queue"…')
  // As long as its job, and as short as a bar can be.
  expect(await attributes(tables.last().locator('rect'), 'width')).toEqual(['100%', '0.4%', '0.4%', '0.4%'])
  const place = Number.parseFloat((await query.locator('rect').getAttribute('x')) ?? '')
  expect(place).toBeCloseTo(50, 3)
})

test('an entry leads to its issues, which go back to its trace', async ({page}) => {
  await page.goto('/exceptions?period=30d')
  await page.goto('/traces/8?period=30d')
  const issues = page.locator('.entry').getByRole('link')
  await expect(issues).toHaveText(['Issue: Slow route', 'Issue: N+1', 'Issue: Error'])
  await issues.last().click()
  await expect(page).toHaveURL('/issues/3?period=30d')
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/traces/8?period=30d')
  await expect(issues).toHaveCount(3)
})

test('an issue and its trace do not lead to each other for ever', async ({page}) => {
  await page.goto('/slow-requests')
  await page.getByRole('link', {name: 'View →'}).last().click()
  await page.locator('.entry').getByRole('link').last().click()
  await page.getByRole('link', {name: '30 days'}).click()
  await expect(page).toHaveURL('/issues/3?period=30d')
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/traces/8')
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/slow-requests')
})

test('an old issue still shows its occurrences when it is opened from its trace', async ({page, api}) => {
  api.answers['traces/7'] = api.answers['traces/8']
  await page.goto('/issues')
  await page.locator('tbody a[href^="/traces/"]').first().click()
  await page.getByRole('link', {name: 'Issue: Error'}).click()
  await expect(page).toHaveURL('/issues/3?period=7d')
})

test('what is unfolded stays open, and keeps the keyboard, when the traffic is read again', async ({page}) => {
  await page.goto('/traces/8')
  const rows = page.getByRole('table').first().locator('tbody tr')
  await page.getByRole('button', {name: 'Show the 12 runs'}).click()
  await expect(rows).toHaveCount(7 + 12)
  const read = page.waitForResponse('**/api/traffic')
  await page.clock.runFor(60_000)
  await read
  await settled(page)
  await expect(rows).toHaveCount(7 + 12)
  await expect(page.getByRole('button', {name: 'Collapse', expanded: true})).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(rows).toHaveCount(7)
})

test('a job has a result in place of an HTTP status', async ({page}) => {
  await page.goto('/traces/7')
  expect(await texts(page.locator('.figures'))).toEqual(['Duration 1s Outcome Requeued SQL queries 0 0μs'])
  await expect(page.getByText('waited 1.5ms · user 00ff00ff00ff00ff')).toBeVisible()
})

test('what is missing from a trace is said', async ({page, api}) => {
  api.answers['traces/9'] = [
    event('request', {
      label: 'GET /export',
      status: 500,
      query_count: 1201,
      repeat_max: 1200,
      repeat_key: '20',
      flags: 1 | 8
    }),
    ...Array.from({length: 6}, (_, index) =>
      detail('query', index * 1000, {key: '20', label: index ? '' : 'select 1'})
    ),
    ...Array.from({length: 5}, (_, index) =>
      detail('query', index * 1000, {key: '21', label: index ? '' : 'select 2'})
    ),
    // The summary of this entry was not received.
    {...detail('query', 5000, {key: '22', label: 'select 3'}), entry_id: '2'},
    // Nor was the stack of this error.
    event('command', {
      entry_id: '3',
      label: 'artisan report',
      flags: 1 | 4 | 8,
      start_us: 1_766_000_002_000_000,
      exception_class: 'Log::error',
      issues: [{id: 4, type: 'exception'}]
    }),
    event('job', {entry_id: '4', label: 'App\\Jobs\\Send', query_count: 3, start_us: 1_766_000_003_000_000})
  ]
  await page.goto('/traces/9')
  await expect(page.getByRole('link', {name: 'Issue: Logged error'})).toHaveAttribute('href', '/issues/4')
  await expect(page.locator('.warning')).toHaveText([
    'Truncated trace: 11 of 1,201 SQL queries shown. Others, repeated or not, may be missing below.',
    'No summary received for one request or job. Its details may be incomplete.',
    'Truncated trace: some events are missing below.',
    'Truncated trace: 0 of 3 SQL queries shown for App\\Jobs\\Send. Others, repeated or not, may be missing below.'
  ])
  await expect(page.locator('.figures .red')).toHaveText('500')
  await expect(page.getByText('Log::error')).toBeVisible()
  await expect(page.locator('.stack')).toHaveCount(0)
  // The summary knows the real count of the most repeated query only.
  await expect(page.locator('mark')).toHaveText(['× 1,200', 'at least 5'])
  await expect(page.getByRole('button', {name: 'Show the 6 runs received'})).toBeVisible()
  await expect(page.getByText('at least', {exact: true})).toHaveCount(2)
})

test('the stack of an error leads to the code, as it was then', async ({page, api}) => {
  const repository = {service: 'github', address: 'https://github.com/acme/shop', folder: ''}
  api.answers['applications'] = [{id: 1, name: 'Shop', todo: 0, received: true, repository}]
  const error = {exception_class: 'Log::critical', message: 'The bank is silent', stack: 'app/A.php:1\nvendor/a.php:2'}
  api.answers['traces/9'] = [event('request', {...error, flags: 1 | 4, release: 'v2'})]
  await page.goto('/traces/9')
  const panel = page.locator('.table .panel')
  await expect(panel).toHaveText(/^\s*The bank is silent\s+critical\s+app\/A\.php:1/)
  await panel.getByRole('button', {name: 'stack'}).click()
  await expect(panel.getByRole('link')).toHaveText('app/A.php:1')
  await expect(panel.getByRole('link')).toHaveAttribute('href', `${repository.address}/blob/v2/app/A.php#L1`)
})

test('an endless trace is cut, and says so', async ({page, api}) => {
  api.answers['traces/9'] = Array.from({length: 2001}, (_, index) =>
    event('job', {entry_id: String(index + 1), label: `Job ${index}`})
  )
  await page.goto('/traces/9')
  await expect(page.getByText('Only the first 2,000 events are shown. The trace has more.')).toBeVisible()
  // Its jobs come in parts, like the rows of a list.
  await expect(page.getByRole('table')).toHaveCount(100)
  await page.getByRole('table').last().scrollIntoViewIfNeeded()
  await expect(page.getByRole('table')).toHaveCount(200)

  // So do the lines of a single one. The browser would go back to the same place in the same page.
  api.answers['traces/8'] = [
    event('request'),
    ...Array.from({length: 250}, (_, index) => detail('http', index, {key: String(index)}))
  ]
  await page.goto('/traces/8')
  await expect(page.locator('tbody tr')).toHaveCount(101)
  await page.locator('tbody tr').last().scrollIntoViewIfNeeded()
  await expect(page.locator('tbody tr')).toHaveCount(201)
})

test('an unknown trace or a wrong address is not an empty page', async ({page, api}) => {
  api.answers['traces/9'] = []
  await page.goto('/traces/9')
  await expect(page.getByRole('status')).toHaveText('Trace not found.')
  await page.goto('/traces/nothing')
  await expect(page.getByRole('alert')).toContainText('Unknown address.')
})

test('a user is erased from their trace once the reader confirms it', async ({page, api}) => {
  const user = '00ff00ff00ff00ff'
  api.answers['traces/9'] = [
    event('request', {user}),
    event('job', {entry_id: '2', user}),
    event('job', {entry_id: '3'})
  ]
  await page.goto('/traces/9?app=2')
  await expect(page.getByRole('button', {name: 'Erase'})).toHaveCount(1)
  await page.getByRole('button', {name: 'Erase'}).click()
  const dialog = page.getByRole('dialog', {name: `Erase user ${user} for good?`})
  await checkAccessibility(page)
  expect(api.erased).toEqual([])
  await dialog.getByRole('button', {name: 'Erase'}).click()
  await expect(page).toHaveURL('/issues?app=2')
  expect(api.erased).toEqual([`users/${user}?app=2`])
})
