import {issues, listed, total} from './data.ts'
import {expect, firstRow, settled, test} from './fixtures.ts'

// The first row of each list: every number differs from the others, so that none can take the place of another.

interface List {
  path: string
  cells: Record<string, string>
  /** The columns in red. */
  red?: string[]
  /** Where the row leads. */
  links: string[]
  /** What the screen asks, besides the traffic and the losses. */
  asked: string[]
  /** The top of the chart, in its unit. */
  scale?: string
}

const lists: List[] = [
  {
    path: '/exceptions?period=7d',
    cells: {
      Error: 'Alpha refused Last of 21 different messages app/Alpha.php:1 Show the stack, 2 lines',
      Occurrences: '4,321 321 users',
      'Last seen': '12h ago',
      'Latest trace': 'View →'
    },
    links: ['/issues/3?period=7d', '/traces/7?period=7d'],
    asked: ['charts/exceptions?period=7d', 'exceptions?period=7d']
  },
  {
    path: '/n-plus-one?period=7d',
    cells: {
      'Repeated SQL query': 'select 9 HTTP GET /a app/Blog.php:14',
      'Requests or runs': '2',
      Median: '7',
      'Max.': '12',
      Total: '19',
      Trace: 'View →'
    },
    links: ['/issues/6?period=7d', '/traces/7?period=7d'],
    asked: ['charts/n-plus-one?period=7d', 'n-plus-one?period=7d']
  },
  {
    path: '/routes?period=7d&key=5',
    cells: {
      Route: 'GET /a',
      Calls: '1,234',
      Errors: '1,200',
      'Client errors': '34 404',
      p95: '1s',
      'Latest trace': 'View →'
    },
    red: ['Errors'],
    links: ['/routes?period=7d&key=5', '/traces/7?period=7d'],
    asked: ['charts/routes?period=7d&key=5', 'routes?period=7d']
  },
  {
    path: '/slow-requests?period=7d',
    cells: {Request: 'GET /slow', When: '12h ago', Status: '500', Duration: '1.54s', Trace: 'View →'},
    red: ['Status'],
    links: ['/traces/7?period=7d'],
    asked: ['charts/slow-requests?period=7d', 'slow-requests?period=7d']
  },
  {
    path: '/jobs?period=7d',
    cells: {Name: 'JOB App\\Jobs\\Send', Runs: '12', Errors: '2', Mean: '1.5ms', p95: '1s', 'Latest trace': 'View →'},
    red: ['Errors'],
    links: ['/runs/job/3?period=7d', '/traces/7?period=7d'],
    asked: ['charts/jobs?period=7d', 'jobs?period=7d', 'queues?period=7d']
  },
  {
    path: '/runs/job/3?period=7d&order=errors',
    cells: {
      Started: 'Dec 22, 00:12:09 attempt 2 · queue high · web-1 · version 4f1c',
      Outcome: 'Succeeded, error reported',
      Wait: '1.5ms',
      Duration: '2.5s',
      SQL: '1,234',
      'SQL time': '8ms',
      Trace: 'View →'
    },
    red: ['Outcome'],
    links: ['/traces/7?period=7d'],
    asked: ['charts/runs-job?period=7d&key=3', 'runs/job/3?period=7d&order=errors']
  },
  {
    path: '/queries?period=7d&key=4',
    cells: {
      'SQL query': 'select 9 Show its chart',
      'Total time': '1.5ms 25% of the total',
      Calls: '3',
      Mean: '500μs',
      p95: '700μs',
      'Latest trace': 'View →'
    },
    links: ['/queries?period=7d&key=4', '/traces/7?period=7d'],
    asked: ['charts/queries?period=7d&key=4', 'queries?period=7d'],
    scale: '10μs'
  },
  {
    path: '/outgoing-requests?period=7d&key=8',
    cells: {
      Service: 'api.test Show its chart',
      'Total time': '1.5ms 25% of the total',
      Calls: '3',
      Errors: '2',
      Mean: '500μs',
      p95: '700μs',
      'Latest trace': 'View →'
    },
    red: ['Errors'],
    links: ['/outgoing-requests?period=7d&key=8', '/traces/7?period=7d'],
    asked: ['charts/outgoing-requests?period=7d&key=8', 'outgoing-requests?period=7d'],
    scale: '10μs'
  }
]

for (const {path, cells, red = [], links, asked, scale = '10'} of lists)
  test(`each column of ${path} says what its title announces`, async ({page, api}) => {
    await page.goto(path)
    await settled(page)
    // The queues have a table of their own.
    const table = page.locator('table:not([aria-label])')
    expect(await firstRow(table)).toEqual(cells)
    const row = table.locator('tbody tr').first()
    await expect(row.locator('td.red')).toHaveText(red.map(title => cells[title] ?? ''))
    expect(await row.getByRole('link').evaluateAll(all => all.map(link => link.getAttribute('href')))).toEqual(links)
    expect(api.asked.toSorted()).toEqual([...asked, 'applications', 'losses?period=7d', 'traffic'].toSorted())
    await expect(page.locator('.chart svg > text').first()).toHaveText(scale)
    // The line whose chart is shown.
    await expect(table.locator('.chosen')).toHaveCount(path.includes('key=') ? 1 : 0)
  })

test('each column of the issues, of the queues and of a trace says what its title announces', async ({page, api}) => {
  api.answers['issues?state=todo'] = listed([issues.exception])
  await page.goto('/issues')
  expect(await firstRow(page.getByRole('table'))).toEqual({
    Issue: 'Refusal GET /a · balance',
    Type: 'Error Came back',
    Occurrences: '1,234 more than 100 users',
    First: '2d ago version v1',
    Last: 'View the trace, 12h ago version v2',
    State: 'ResolveIgnore'
  })
  api.answers['queues'] = [total('queue', '1', 'high', 15, 3)]
  await page.goto('/jobs')
  expect(await firstRow(page.getByRole('table', {name: 'Queues'}))).toEqual({
    Queue: 'high',
    Attempts: '15',
    Errors: '3',
    'Mean wait': '1.5ms',
    'p95 wait': '1s'
  })
  await page.goto('/traces/7')
  expect(await firstRow(page.getByRole('table'))).toEqual({
    Start: expect.stringMatching(/^\d\d:\d\d:\d\d\.\d{3}$/),
    Operation: expect.stringMatching(/^JOB App\\Jobs\\Send Requeued attempt 2 · /),
    Chronology: '',
    Duration: '1s'
  })
})
