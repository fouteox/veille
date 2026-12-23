import type {Route} from '@playwright/test'
import {SEEN} from '#lib/testing.ts'
import {issues, total, traffic} from './data.ts'
import {attributes, expect, settled, test} from './fixtures.ts'

const minute = 60_000
const phone = {width: 360, height: 740}

test('the lamp tells the traffic, and explains it on a click', async ({page, api}) => {
  await page.goto('/issues')
  const lamp = page.locator('.lamp')
  const told = page.locator('#traffic')
  const count = page.getByRole('link', {name: 'Issues'}).locator('small')
  await expect(lamp).toHaveText('Busy traffic')
  // Its level is also read without colors: a ray on each side at each level, and dashes when it is off.
  const rays = lamp.locator('g path:nth-child(n + 3)')
  expect(await attributes(rays, 'opacity')).toEqual(['1', '1', '0'])
  await expect(lamp.locator('[stroke-dasharray]')).toHaveCount(0)
  await expect(told).toBeHidden()
  await lamp.focus()
  await page.keyboard.press('Enter')
  await expect(told).toContainText('Up to 412 requests per minute over the last 20 minutes.')
  await expect(told.locator('[aria-current]')).toHaveText('Busy')
  await page.keyboard.press('Escape')
  await expect(told).toBeHidden()
  await expect(lamp).toBeFocused()
  // One read per minute, without touching anything.
  api.answers['traffic'] = {...traffic, level: 0}
  await page.clock.runFor(minute)
  await expect(lamp).toHaveText('Calm traffic')
  // Without an answer, it does not pretend that all is calm.
  api.failures['traffic'] = 502
  await page.clock.runFor(minute)
  await expect(lamp).toHaveText('Traffic unknown')
  expect(await attributes(rays, 'opacity')).toEqual(['0', '0', '0'])
  await expect(lamp.locator('[stroke-dasharray]')).toHaveCount(1)
  await expect(count).toHaveCount(0)
})

test('a slow server shows the lamp, not an empty page', async ({page}) => {
  const held = Promise.withResolvers<Route>()
  await page.route('**/api/issues?*', route => held.resolve(route))
  await page.goto('/issues')
  const route = await held.promise
  const app = page.locator('.app')
  await expect(app).toHaveCSS('background-image', /favicon\.svg/)
  await route.fallback()
  await expect(page.getByRole('heading', {level: 1})).toBeVisible()
  await expect(app).toHaveCSS('background-image', 'none')
})

test('a loss can be dismissed for good, until the next one', async ({page, api}) => {
  const banner = page.locator('.losses')
  const refresh = page.getByRole('button', {name: 'Refresh'})
  // Losses that cannot be read are announced, without hiding the list.
  api.failures['losses'] = 502
  await page.goto('/exceptions')
  await expect(page.getByText('Losses unknown')).toBeVisible()
  await expect(page.locator('tbody tr')).toHaveCount(2)
  delete api.failures['losses']
  await refresh.click()
  await expect(banner).toHaveCount(0)
  const older = {reason: 'relay', events: 1, last_seen: '2026-12-20T10:00:00Z'}
  api.answers['losses'] = [{reason: 'agent', events: 335, last_seen: SEEN}, older]
  await refresh.click()
  await banner.locator('summary').click()
  await expect(banner).toContainText('336 events lost in the last 24 h.')
  await expect(banner.getByRole('term')).toHaveText(['Not delivered by the application335', 'Kept too long1'])
  await banner.getByRole('button', {name: 'Dismiss'}).click()
  await expect(page.getByRole('heading', {level: 1})).toBeFocused()
  await expect(banner).toHaveCount(0)
  await page.reload()
  await expect(page.locator('tbody tr')).toHaveCount(2)
  await expect(banner).toHaveCount(0)
  // The live screen always shows them.
  await page.getByRole('link', {name: 'Live activity'}).click()
  await expect(banner).toContainText('336')
  api.answers['losses'] = [{reason: 'agent', events: 336, last_seen: '2026-12-21T23:12:10Z'}, older]
  await page.goBack()
  await expect(banner).toContainText('337')
  api.answers['losses'] = [{reason: 'agent', events: 1, last_seen: '2026-12-21T23:12:11Z'}]
  await page.getByRole('link', {name: '7 days'}).click()
  await expect(banner).toContainText('1 event lost in the last 7 days.')
})

test.describe('on a phone', () => {
  test.use({viewport: phone, hasTouch: true, isMobile: true})

  for (const path of [
    '/issues',
    '/issues/3',
    '/exceptions',
    '/routes',
    '/jobs',
    '/runs/job/3',
    '/queries',
    '/traces/8'
  ])
    test(`nothing sticks out of ${path}`, async ({page}) => {
      await page.goto(path)
      await settled(page)
      await expect(page.locator('.table').first()).toBeVisible()
      const wide = await page.evaluate(() => ({
        page: document.documentElement.scrollWidth > innerWidth,
        blocks: [...document.querySelectorAll('main *')].filter(node => node.scrollWidth > innerWidth).length,
        // A long result goes to the next line, instead of covering the number beside it.
        cells: [...document.querySelectorAll('td')]
          .filter(cell => cell.scrollWidth > cell.clientWidth)
          .map(cell => cell.textContent)
      }))
      expect(wide).toEqual({page: false, blocks: 0, cells: []})
    })

  test('a version as long as a commit stays in its column', async ({page, api}) => {
    const commit = 'a3f19c0b'.repeat(5)
    api.answers['issues?state=todo'] = [{...issues.exception, first_release: commit, last_release: commit}]
    await page.goto('/issues')
    await settled(page)
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(phone.width)
  })

  test('the chart waits to be asked for, and the titles stay in sight', async ({page, api}) => {
    api.answers['routes'] = Array.from({length: 60}, (_, index) =>
      total('request', String(index), `GET /r${index}`, 1, 0)
    )
    await page.goto('/routes')
    const rows = page.locator('tbody tr')
    await expect(rows.first()).toBeInViewport()
    await expect(page.locator('.chart')).toHaveCount(0)
    await page.getByRole('button', {name: 'Show the chart'}).focus()
    await page.keyboard.press('Enter')
    await expect(page.locator('.chart')).toBeVisible()
    // The button is gone: the keyboard goes on with the chart.
    await expect(page.getByRole('slider')).toBeFocused()
    await rows.nth(40).scrollIntoViewIfNeeded()
    await expect(page.getByRole('columnheader', {name: 'p95'})).toBeInViewport({ratio: 1})
  })

  test('the buttons of an issue are in sight, and the bar at the bottom hides nothing', async ({page}) => {
    await page.goto('/issues')
    const lamp = page.locator('.lamp')
    await expect(page.getByRole('button', {name: 'Ignore'}).first()).toBeInViewport({ratio: 1})
    // The short title is seen, the whole title is read aloud.
    await page.getByRole('link', {name: 'Jobs and tasks'}).click()
    await expect(page.locator('nav [aria-current] .short')).toHaveText('Jobs')
    await expect(page.locator('nav [aria-current]')).toBeInViewport({ratio: 1})
    await settled(page)
    // The lamp steps aside on the way down, and comes back on the way up. At the very end, it covers nothing.
    await expect(lamp).toBeInViewport({ratio: 1})
    await page.evaluate(() => scrollTo(0, document.body.scrollHeight))
    await expect(lamp).not.toBeInViewport()
    const end = await page.evaluate(
      () => innerHeight - (document.querySelector('main footer')?.getBoundingClientRect().bottom ?? 0)
    )
    expect(end).toBeGreaterThanOrEqual(145)
    await page.evaluate(() => scrollBy(0, -20))
    await expect(lamp).toBeInViewport({ratio: 1})
    await lamp.click()
    await expect(page.locator('#traffic')).toBeInViewport({ratio: 1})
  })
})

// A window of 1340 pixels at 200 %, then one of 1280 by 1024 at 400 %: WCAG 1.4.4 and 1.4.10.
test('zoomed twice, only a table goes sideways, and shows what the keyboard reaches', async ({page}) => {
  await page.setViewportSize({width: 670, height: 426})
  await page.goto('/issues')
  await settled(page)
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(670)
  await page.locator('tbody tr').first().getByRole('button', {name: 'Ignore'}).focus()
  await page.keyboard.press('Tab')
  const link = page.locator('tbody tr').nth(1).getByRole('link').first()
  await expect(link).toBeFocused()
  await expect(link).toBeInViewport({ratio: 0.9})
})

test('zoomed four times, the explanation of the traffic can still be read', async ({page}) => {
  await page.setViewportSize({width: 320, height: 256})
  await page.goto('/issues')
  await page.locator('.lamp').click()
  await expect(page.locator('#traffic')).toBeInViewport({ratio: 1})
})
