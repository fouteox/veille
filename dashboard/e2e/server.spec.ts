import {expect, test, type Page} from '@playwright/test'

// A real server, which already received some traffic, whatever it is. VEILLE_URL is the link it prints, with its password.

const link = process.env['VEILLE_URL'] ?? ''
const rows = (page: Page) => page.locator('tbody tr')

const problems: string[] = []
test.beforeEach(({page}) => {
  problems.length = 0
  page.on('pageerror', error => problems.push(error.message))
  // Also what the server or its rules of security refuse.
  page.on('console', message => {
    if (message.type() === 'error') problems.push(message.text())
  })
})
test.afterEach(() => expect(problems).toEqual([]))

/** Opens a screen, and waits for what the server says. */
async function open(page: Page, path: string): Promise<void> {
  await page.goto(path)
  await expect(page.locator('main [aria-busy="false"]')).toBeAttached()
  await expect(page.getByRole('alert')).toHaveCount(0)
}
/** Follows the first link of a list to its trace. */
async function followTrace(page: Page): Promise<void> {
  await rows(page).getByRole('link', {name: 'View →'}).first().click()
  await expect(page.getByRole('heading', {name: 'Timeline'})).toBeVisible()
  await expect(rows(page).first()).toBeVisible()
}

test('the link opens the dashboard, and its password stays out of a copied report', async ({browser}) => {
  // Without the credentials of the other tests: they are in the link.
  const page = await browser.newPage({httpCredentials: []})
  await page.goto(link)
  await expect(page.getByRole('heading', {level: 1})).toHaveText('Issues')
  await rows(page).first().getByRole('link').first().click()
  await expect(page.getByRole('heading', {name: 'Latest occurrences'})).toBeVisible()
  await page.evaluate(() => {
    navigator.clipboard.writeText = async text => {
      document.documentElement.dataset['copied'] = text
    }
  })
  await page.getByRole('button', {name: 'Copy'}).click()
  await expect(page.getByText('Copied', {exact: true})).toBeVisible()
  const report = (await page.locator('html').getAttribute('data-copied')) ?? ''
  expect(report).toMatch(/\nhttps?:\/\/[^@]+\/issues\/\d+\?period=7d$/)
  await page.close()
})

test('every screen understands the answers, and a chart those of each period', async ({page}) => {
  for (const path of [
    '/issues',
    '/issues?state=resolved',
    '/issues?state=ignored',
    '/exceptions',
    '/n-plus-one',
    '/routes',
    '/slow-requests',
    '/jobs',
    '/queries',
    '/outgoing-requests'
  ])
    await open(page, path)
  for (const period of ['1h', '7d', '30d']) {
    await open(page, `/routes?period=${period}`)
    await expect(page.locator('.chart')).toBeVisible()
    await expect(rows(page).first()).toBeVisible()
  }
})

test('a chart counts the same calls as its list', async ({page}) => {
  await open(page, '/routes?period=7d')
  const total = async (path: string, count: string) => {
    const response = await page.request.get(path)
    const numbers = count === 'hits' ? /"hits":(\d+)/g : /\[\d+,(\d+),/g
    return [...(await response.text()).matchAll(numbers)].reduce((sum, [, value]) => sum + Number(value), 0)
  }
  const calls = await total('/api/routes?period=7d', 'hits')
  expect(calls).toBeGreaterThan(0)
  expect(await total('/api/charts/routes?period=7d', 'points')).toBe(calls)
  await expect(page.locator('.figures dd').first()).toContainText(calls.toLocaleString('en'))
})

test('a route leads to its chart and to a trace', async ({page}) => {
  await open(page, '/routes')
  const name = (await rows(page).first().locator('code').innerText()).trim()
  await rows(page).first().getByRole('link').first().click()
  await expect(page.locator('h2').first()).toContainText(name)
  await followTrace(page)
})

test('a job leads to its runs, then to a trace', async ({page}) => {
  await open(page, '/jobs')
  await rows(page).locator('a[href^="/runs/"]').first().click()
  await expect(page.getByRole('group', {name: 'Order'})).toBeVisible()
  await expect(rows(page).first()).toBeVisible()
  await followTrace(page)
})

test('a decision on an issue survives a reload', async ({page}) => {
  await open(page, '/issues')
  const address = await rows(page).first().getByRole('link').first().getAttribute('href')
  const issue = rows(page).filter({has: page.locator(`a[href="${address}"]`)})
  await issue.getByRole('button', {name: 'Resolve'}).click()
  await expect(issue.getByRole('button', {name: 'Reopen'})).toBeVisible()
  await open(page, '/issues?state=resolved')
  await issue.getByRole('button', {name: 'Reopen'}).click()
  await expect(issue.getByRole('button', {name: 'Resolve'})).toBeVisible()
  await open(page, '/issues')
  await expect(issue).toHaveCount(1)
})

test('the live screen follows the server', async ({page}) => {
  await open(page, '/live')
  await expect(page.getByRole('status').filter({hasText: 'Live'})).toBeVisible()
  await expect(page.locator('.figures dd').first()).toHaveText(/\d/)
  await page.setViewportSize({width: 390, height: 844})
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
})
