import type {Page, Route} from '@playwright/test'
import {SEEN, line} from '#lib/testing.ts'
import protocol from '../../protocol/v1.json' with {type: 'json'}
import {before, chart, cost, event, issues, listed, occurrence, run, total, traffic} from './data.ts'
import {attributes, expect, firstRow, settled, test} from './fixtures.ts'

const minute = 60_000
const phone = {width: 360, height: 740}

/** As wide as the fonts of phones: those of a computer can be much wider. */
const writeAsPhones = (page: Page) =>
  page.locator('html').evaluate(root => (root.style.fontFamily = 'Liberation Sans, Arial'))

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
  for (const [read, title] of [
    [{level: 0}, 'Calm traffic'],
    [{level: null, peak: null}, 'Veille is learning'],
    [{silent_since: SEEN}, 'No more requests']
  ] as const) {
    api.answers['traffic'] = {...traffic, ...read}
    await page.clock.runFor(minute)
    await expect(lamp).toHaveText(title)
  }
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
  await expect(banner.getByRole('button')).toHaveCount(0)
  api.answers['losses'] = [{reason: 'agent', events: 336, last_seen: '2026-12-21T23:12:10Z'}, older]
  await page.goBack()
  await expect(banner).toContainText('337')
  api.answers['losses'] = [{reason: 'agent', events: 1, last_seen: '2026-12-21T23:12:11Z'}]
  await page.getByRole('link', {name: '7 days'}).click()
  await expect(banner).toContainText('1 event lost in the last 7 days.')
  // Each loss of the protocol has its own words, and its own advice.
  const reasons = Object.keys(protocol.losses)
  api.answers['losses'] = reasons.map(reason => ({reason, events: 1, last_seen: '2026-12-21T23:12:12Z'}))
  await refresh.click()
  await banner.locator('summary').click()
  for (const role of ['term', 'definition'] as const) {
    await expect(banner.getByRole(role)).toHaveCount(reasons.length)
    expect(new Set(await banner.getByRole(role).allTextContents()).size).toBe(reasons.length)
  }
})

test('a browser that refuses its storage only forgets what was dismissed', async ({page, api}) => {
  await page.addInitScript(() => {
    Object.defineProperty(globalThis, 'localStorage', {
      get() {
        throw new DOMException('denied', 'SecurityError')
      }
    })
  })
  api.answers['losses'] = [{reason: 'relay', events: 336, last_seen: SEEN}]
  await page.goto('/routes')
  await page.getByRole('button', {name: 'Dismiss'}).click()
  await expect(page.locator('.losses')).toHaveCount(0)
  await expect(page.locator('tbody tr')).toHaveCount(1)
})

test.describe('on a phone', () => {
  test.use({viewport: phone, hasTouch: true, isMobile: true})

  // In French, whose words are longer. Nor may a word sent by an application widen the page, such as the version of a commit.
  test.describe('in French', () => {
    test.use({locale: 'fr'})
    const word = 'a3f19c0b'.repeat(10)
    for (const path of [
      '/issues',
      '/issues/3',
      '/issues/6',
      '/exceptions',
      '/n-plus-one',
      '/routes?key=5',
      '/slow-requests',
      '/jobs',
      '/runs/job/3',
      '/queries?key=4',
      '/outgoing-requests',
      '/traces/8'
    ])
      test(`nothing sticks out of ${path}`, async ({page, api}) => {
        const long = {
          label: `GET /${word}`,
          query: word,
          message: word,
          stack: word,
          first_release: word,
          last_release: word
        }
        api.answers['issues?state=todo'] = listed(Object.values(issues).map(issue => ({...issue, ...long})))
        api.answers['issues/3'] = {
          issue: {...issues.exception, ...long},
          occurrences: [occurrence(word, {release: word})],
          log: [before(line(word, 300), line(`${word} ${word}=1`, 300))]
        }
        api.answers['issues/6'] = {issue: {...issues.repeated, ...long}, occurrences: [occurrence(word)], log: []}
        api.answers['runs/job/3'] = [{...run(200, 5, '7'), release: word}]
        api.answers['queries'] = [cost('4', word)]
        api.answers['charts/queries?key=4'] = {...chart, label: word}
        await page.goto(path)
        await settled(page)
        await expect(page.locator('.table').first()).toBeVisible()
        await writeAsPhones(page)
        // Not innerWidth: a phone zooms out to show what sticks out.
        const wide = await page.evaluate(
          width => ({
            page: document.documentElement.scrollWidth > width,
            blocks: [...document.querySelectorAll('main *')].filter(node => node.scrollWidth > width).length,
            // A long result goes to the next line, instead of covering the number beside it.
            cells: [...document.querySelectorAll('td')]
              .filter(cell => cell.scrollWidth > cell.clientWidth)
              .map(cell => cell.textContent),
            // The titles of the numbers have room for their words.
            titles: [...document.querySelectorAll('th')]
              .filter(title => {
                const text = title.firstChild
                // Those that are only read aloud take one pixel.
                if (!text || title.clientWidth <= 1) return false
                return [...(title.textContent ?? '').matchAll(/\S+/g)].some(({index, 0: {length}}) => {
                  const range = document.createRange()
                  range.setStart(text, index)
                  range.setEnd(text, index + length)
                  return range.getClientRects().length > 1
                })
              })
              .map(title => title.textContent)
          }),
          phone.width
        )
        expect(wide).toEqual({page: false, blocks: 0, cells: [], titles: []})
      })
  })

  // Out of sight, the title of the first column still counts: without it, each number would have the title of the next.
  test('each number keeps its title for a screen reader', async ({page}) => {
    for (const path of ['/issues', '/routes', '/traces/7']) {
      await page.goto(path)
      await firstRow(page.getByRole('table'))
    }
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
    // What a finger points at stays, once it is lifted.
    await page.getByRole('slider').tap({position: {x: 5, y: 60}})
    await expect(page.locator('.reading')).toContainText('19:59')
    await rows.nth(40).scrollIntoViewIfNeeded()
    await expect(page.getByRole('columnheader', {name: 'p95'})).toBeInViewport({ratio: 1})
    // That of an issue is what the screen is about: it does not wait.
    await page.goto('/issues/3')
    await expect(page.getByRole('slider')).toBeVisible()
    // Without a chart, nothing to show.
    api.failures['charts'] = 500
    await page.goto('/routes')
    await expect(page.getByText('Chart unavailable.')).toBeVisible()
    await expect(page.getByRole('button', {name: 'Show the chart'})).toHaveCount(0)
  })

  test('the buttons of an issue are in sight, and the bar at the bottom hides nothing', async ({page}) => {
    await page.goto('/issues')
    const lamp = page.locator('.lamp')
    const ignore = page.getByRole('button', {name: 'Ignore'}).first()
    await expect(ignore).toBeInViewport({ratio: 1})
    expect((await ignore.boundingBox())?.height).toBeGreaterThanOrEqual(44)
    // The short title is seen, the whole title is read aloud.
    await page.getByRole('link', {name: 'Jobs and tasks', exact: true}).click()
    await expect(page.locator('nav [aria-current] .short')).toHaveText('Jobs')
    await expect(page.locator('nav [aria-current]')).toBeInViewport({ratio: 1})
    await settled(page)
    // The browser only shows the focus after a key, which moves it: once further down, it would move the page too.
    await page.keyboard.press('Tab')
    // The lamp steps aside on the way down, and comes back on the way up. At the very end, it covers nothing.
    await expect(lamp).toBeInViewport({ratio: 1})
    await page.evaluate(() => scrollTo(0, document.body.scrollHeight))
    await expect(lamp).not.toBeInViewport()
    // Nor does the keyboard reach it out of sight.
    await lamp.focus()
    await expect(lamp).toBeInViewport({ratio: 1})
    await lamp.blur()
    const end = await page.evaluate(
      () => innerHeight - (document.querySelector('main footer')?.getBoundingClientRect().bottom ?? 0)
    )
    expect(end).toBeGreaterThanOrEqual(145)
    await page.evaluate(() => scrollBy(0, -20))
    await expect(lamp).toBeInViewport({ratio: 1})
    await lamp.click()
    await expect(page.locator('#traffic')).toBeInViewport({ratio: 1})
  })

  test('the dates of a chart do not touch each other', async ({page, api}) => {
    const start = chart.now - 7 * 86_400
    api.answers['charts/exceptions?period=7d'] = {...chart, start, step: 7200, points: [[start, 10, 0, null]]}
    await page.setViewportSize({width: 320, height: 740})
    await page.goto('/exceptions?period=7d')
    await page.getByRole('button', {name: 'Show the chart'}).click()
    await writeAsPhones(page)
    const dates = page.locator('.dates text:visible')
    expect(await dates.count()).toBeGreaterThan(2)
    const boxes = await dates.evaluateAll(nodes =>
      nodes.map(node => node.getBoundingClientRect()).map(({left, right}) => ({left, right}))
    )
    for (const [index, {left}] of boxes.slice(1).entries())
      expect(left).toBeGreaterThan(boxes[index]?.right ?? Infinity)
  })
})

// Smaller windows, and larger ones enlarged by the reader.
for (const width of [1024, 960, 768])
  test(`the buttons of an issue are in sight, ${width} pixels wide`, async ({page}) => {
    await page.setViewportSize({width, height: 768})
    await page.goto('/issues')
    for (const name of ['Resolve', 'Ignore'])
      await expect(page.getByRole('button', {name}).first()).toBeInViewport({ratio: 1})
  })

test.describe('in a French browser', () => {
  test.use({locale: 'fr-FR'})
  // A phone on its side. The words are longer.
  test('the buttons of an issue are in sight', async ({page}) => {
    await page.setViewportSize({width: 667, height: 375})
    await page.goto('/issues')
    await writeAsPhones(page)
    for (const name of ['Résoudre', 'Ignorer'])
      await expect(page.getByRole('button', {name}).first()).toBeInViewport({ratio: 1})
  })

  test('the longest outcome does not cover the bars of a trace', async ({page, api}) => {
    api.answers['traces/7'] = [event('job', {label: 'App\\Jobs\\Send', flags: 1 | 4 | 32})]
    await page.setViewportSize({width: 650, height: 375})
    await page.goto('/traces/7')
    const right = (selector: string) =>
      page
        .locator(selector)
        .first()
        .evaluate(node => node.getBoundingClientRect().right)
    await expect(page.locator('.outcome')).toHaveText('Remis en file, erreur signalée')
    expect(await right('.outcome')).toBeLessThanOrEqual(await right('td.text'))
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

// WCAG 2.4.11, for a window of 1340 pixels at 200 % and for a phone.
for (const viewport of [
  {width: 670, height: 426},
  {width: 390, height: 664}
])
  test(`nothing covers what the keyboard reaches, ${viewport.width} pixels wide`, async ({page, api}) => {
    api.answers['queries'] = Array.from({length: 12}, (_, index) =>
      cost(String(index + 1), `select ${index} `.repeat(8))
    )
    await page.emulateMedia({reducedMotion: 'reduce'})
    await page.setViewportSize(viewport)
    await page.goto('/queries')
    await settled(page)
    // A long text can be partly hidden, not entirely.
    const covered = () =>
      page.evaluate(() => {
        const node = document.activeElement
        const {x = 0, y = 0, width = 0, height = 0} = node?.getBoundingClientRect() ?? {}
        const isSeen = [0.1, 0.5, 0.9].some(
          share => node?.contains(document.elementFromPoint(x + width / 2, y + share * height)) === true
        )
        return isSeen ? '' : (node?.textContent ?? 'nothing')
      })
    await page.getByRole('link', {name: 'Skip to content'}).press('Enter')
    const stops = await page.getByRole('main').locator('a, button:visible, input:not([type=range]), summary').count()
    expect(stops).toBeGreaterThan(24)
    for (const key of ['Tab', 'Shift+Tab'])
      for (let stop = 1; stop < stops; stop += 1) {
        await page.keyboard.press(key)
        await expect.poll(covered, `${key} ${stop}`).toBe('')
      }
  })

test('zoomed four times, the explanation of the traffic can still be read', async ({page}) => {
  await page.setViewportSize({width: 320, height: 256})
  await page.goto('/issues')
  await page.locator('.lamp').click()
  const told = page.locator('#traffic')
  await expect(told).toBeInViewport({ratio: 1})
  // More than a line of it.
  expect((await told.boundingBox())?.height).toBeGreaterThan(130)
})
