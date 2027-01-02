import {AxeBuilder} from '@axe-core/playwright'
import {test as base, expect, type Locator, type Page, type Route} from '@playwright/test'
import {NOW, answers, counts} from './data.ts'

/** The server of these tests: it answers what the test says, and remembers what it was asked. */
class Api {
  readonly answers = answers()
  /** The error statuses to answer, by path. */
  readonly failures: Record<string, number> = {}
  readonly asked: string[] = []
  /** What the page has to write in the console, and nothing else. */
  readonly logged: unknown[] = []
  readonly changes: {id: string; state: unknown}[] = []
  readonly erased: string[] = []
  readonly live = {opened: 0, refusals: 0, counts: {...counts}}

  async answer(route: Route): Promise<void> {
    const request = route.request()
    const {pathname, searchParams} = new URL(request.url())
    const path = pathname.replace('/api/', '')
    if (path === 'live') return this.#stream(route)
    const status = this.failures[path] ?? this.failures[path.split('/', 1).join('')]
    if (request.method() === 'PATCH') {
      const body: unknown = request.postDataJSON()
      this.changes.push({
        id: [path.replace('issues/', ''), searchParams.toString()].filter(Boolean).join('?'),
        state: body
      })
      return route.fulfill({status: status ?? 204})
    }
    if (request.method() === 'DELETE') {
      this.erased.push([path, searchParams.toString()].filter(Boolean).join('?'))
      return route.fulfill({status: status ?? 204})
    }
    this.asked.push([path, searchParams.toString()].filter(Boolean).join('?'))
    if (status !== undefined) return route.fulfill({status})
    // The most precise answer: with one of its parameters, for this path, for this family of paths.
    const names = [...[...searchParams].map(([name, value]) => `${path}?${name}=${value}`), path, path.split('/')[0]]
    const name = names.find(key => key !== undefined && key in this.answers)
    return name === undefined ? route.fulfill({status: 404}) : route.fulfill({json: this.answers[name]})
  }

  #stream(route: Route): Promise<void> {
    this.live.opened += 1
    if (this.live.opened <= this.live.refusals) return route.fulfill({status: 503})
    return route.fulfill({
      contentType: 'text/event-stream',
      body: `retry: 50\ndata: ${JSON.stringify(this.live.counts)}\n\n`
    })
  }
}

/** Waits until the screen shows the answers it asked for. */
export const settled = (page: Page): Promise<void> => expect(page.locator('main [aria-busy="false"]')).toBeAttached()

/** Contrasts, titles, names and roles, in light and in dark. */
export async function checkAccessibility(page: Page): Promise<void> {
  await settled(page)
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({colorScheme, reducedMotion: 'reduce'})
    // The texts of a chart, whose contrasts axe cannot judge, are in contrast.spec.ts.
    const {violations, incomplete} = await new AxeBuilder({page}).exclude('.chart svg').analyze()
    // What axe cannot judge would pass in silence.
    expect({violations, incomplete}, `${page.url()} ${colorScheme}`).toEqual({violations: [], incomplete: []})
  }
}

/** The text of each element, with ordinary spaces. */
export async function texts(locator: Locator): Promise<string[]> {
  await locator.first().waitFor()
  return (await locator.allInnerTexts()).map(text => text.replaceAll(/\s+/g, ' ').trim())
}

/** One attribute of each element, such as the height of the bars of a chart. */
export const attributes = (locator: Locator, name: string): Promise<(string | null)[]> =>
  locator.evaluateAll((nodes, attribute) => nodes.map(node => node.getAttribute(attribute)), name)

/** The cells of the first row, each under the title of its column. */
export async function firstRow(table: Locator): Promise<Record<string, string>> {
  const cells = await texts(table.locator('tbody tr').first().getByRole('cell'))
  const titles = await texts(table.getByRole('columnheader'))
  expect(titles).toHaveLength(cells.length)
  return Object.fromEntries(titles.map((title, index) => [title, cells[index] ?? '']))
}

/** Puts the tab in the background, or brings it back. */
export const hide = (page: Page, hidden: boolean): Promise<void> =>
  page.evaluate(value => {
    Object.defineProperty(document, 'hidden', {value, configurable: true})
    document.dispatchEvent(new Event('visibilitychange', {bubbles: true}))
  }, hidden)

export const test = base.extend<{api: Api}>({
  api: [
    async ({page}, use) => {
      const api = new Api()
      const errors: string[] = []
      page.on('pageerror', error => errors.push(error.message))
      // Also what the rules of security of the page refuse.
      page.on('console', message => {
        if (message.type() === 'error' && !message.text().startsWith('Failed to load resource'))
          errors.push(message.text())
      })
      await page.clock.install({time: NOW})
      await page.route('**/api/**', route => api.answer(route))
      await use(api)
      expect(errors).toEqual(api.logged)
    },
    {auto: true}
  ]
})

export {expect}
