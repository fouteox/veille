import {once} from 'node:events'
import {createServer, type ServerResponse} from 'node:http'
import {counts} from './data.ts'
import {expect, hide, test} from './fixtures.ts'

test('the live screen comes back after a refusal, then follows the server', async ({page, api}) => {
  api.live.refusals = 1
  await page.goto('/live')
  const status = page.locator('main').getByRole('status').first()
  const figures = page.locator('.figures dd')
  await expect(status).toContainText('Connection refused')
  await expect(figures).toHaveText(['—', '—', '—', '—'])
  // Without harassing the server.
  await page.clock.runFor(4000)
  expect(api.live.opened).toBe(1)
  await page.clock.runFor(1500)
  // Received, written, waiting and lost.
  await expect(figures).toHaveText(['1,005', '1,003', '1', '3'])
  // Nothing arrived since the screen is open.
  await expect(page.getByText('At most')).toHaveCount(0)
  await expect(status).not.toContainText('refused')
  expect(api.live.opened).toBeGreaterThanOrEqual(2)
  // Restarted, the server counts from zero: the chart does not go below its axis.
  api.live.counts.accepted = 10
  await expect(figures.first()).toHaveText('10')
  await page.clock.runFor(1000)
  for (const bar of await page.locator('main svg[role="img"] rect').all())
    expect(Number(await bar.getAttribute('height'))).toBeGreaterThanOrEqual(0)
})

test('an answer of another version stops the live screen, and says it', async ({page, api}) => {
  Object.assign(api.live.counts, {stored: undefined})
  await page.goto('/live')
  await expect(page.getByRole('alert')).toContainText('Reload the page.')
  const {opened} = api.live
  await page.clock.runFor(20_000)
  expect(api.live.opened).toBe(opened)
})

test('leaving the live screen gives its place back', async ({page, api}) => {
  await page.goto('/live')
  await expect(page.locator('.figures dd').first()).toHaveText('1,005')
  await page.getByRole('link', {name: 'Routes'}).click()
  await expect(page.locator('tbody tr')).toHaveCount(1)
  const {opened} = api.live
  await page.clock.runFor(20_000)
  expect(api.live.opened).toBe(opened)
})

test('a hidden live screen gives its place back, until it is seen again', async ({page, api}) => {
  await page.goto('/live')
  const received = page.locator('.figures dd').first()
  await expect(received).toHaveText('1,005')
  await hide(page, true)
  const {opened} = api.live
  await page.clock.runFor(20_000)
  expect(api.live.opened).toBe(opened)
  api.live.counts.accepted = 1010
  await hide(page, false)
  await expect(received).toHaveText('1,010')
})

test('a silent server is lost, and a mere sign of life brings it back', async ({page}) => {
  // The answers of Playwright are whole: only a real server keeps its stream open.
  const streams: ServerResponse[] = []
  const server = createServer((_, response) => {
    response.writeHead(200, {'content-type': 'text/event-stream'}).flushHeaders()
    streams.push(response)
  }).listen(0, '127.0.0.1')
  await once(server, 'listening')
  const address = server.address()
  if (address === null || typeof address === 'string') throw new Error('no port')
  await page.route('**/api/live', route => route.continue({url: `http://127.0.0.1:${address.port}/`}))
  const send = (accepted: number) => streams.at(-1)?.write(`data: ${JSON.stringify({...counts, accepted})}\n\n`)

  await page.goto('/live')
  const status = page.locator('main').getByRole('status').first()
  const received = page.locator('.figures dd').first()
  await expect(status).toHaveText('Connecting...')
  await expect.poll(() => streams).toHaveLength(1)
  send(1005)
  await expect(status).toHaveText('Live')
  send(1012)
  await expect(received).toHaveText('1,012')
  await page.clock.runFor(1000)
  await expect(page.getByText('At most 7')).toBeVisible()
  // The highest bar takes the whole height, and the others stand on the axis.
  const bars = page.locator('main svg[role="img"] rect')
  await expect(bars).toHaveCount(60)
  await expect(bars.last()).toHaveAttribute('height', '1')
  await expect(bars.last()).toHaveAttribute('y', '0')
  await expect(bars.first()).toHaveAttribute('y', '1')

  await page.clock.runFor(4000)
  await expect(status).toHaveText('Connection lost, trying again...')
  // What was known stays in sight.
  await expect(received).toHaveText('1,012')
  await expect.poll(() => streams.length).toBeGreaterThan(1)
  streams.at(-1)?.write('event: pulse\ndata: null\n\n')
  await expect(status).toHaveText('Live')
  server.closeAllConnections()
  server.close()
})
