import {expect, test} from '@playwright/test'
import {checkAccessibility, settled} from './fixtures.ts'

// The demo of the site, as it is delivered: its answers come from the page itself.

const problems: string[] = []
test.beforeEach(({page}) => {
  problems.length = 0
  page.on('pageerror', error => problems.push(error.message))
  page.on('console', message => {
    if (message.type() === 'error') problems.push(message.text())
  })
  // The site has nothing to answer there.
  page.on('request', request => {
    if (new URL(request.url()).pathname.startsWith('/api/')) problems.push(request.url())
  })
})
test.afterEach(() => expect(problems).toEqual([]))

/** Addresses opened for each screen: its periods, its orders, then some of its lines. api.test.ts goes through them all. */
const ALIKE = 2

for (const app of ['1', '2', '3', '4']) {
  test(`the links of application ${app} lead to screens that have something to show`, async ({page}) => {
    const waiting = [`/demo/issues?app=${app}`]
    const seen = new Map<string, number>()
    for (const address of waiting) {
      expect(address).toMatch(/^\/demo\//)
      await page.goto(address)
      await settled(page)
      await expect(page.getByRole('alert'), address).toHaveCount(0)
      if (address.startsWith('/demo/traces/')) await expect(page.locator('tr.entry').first(), address).toBeVisible()
      const links = await page
        .locator('nav a[href], main a[href]')
        .evaluateAll(nodes => nodes.map(node => node.getAttribute('href') ?? ''))
      for (const link of links.filter(found => !waiting.includes(found))) {
        const screen = link.replace(/\?.*/, '').replaceAll(/\d+/g, '')
        const alike = seen.get(screen) ?? 0
        seen.set(screen, alike + 1)
        if (alike < ALIKE) waiting.push(link)
      }
    }
    expect(waiting.length).toBeGreaterThan(25)
  })
}

test('an issue resolved in the demo changes list, until the page is read again', async ({page}) => {
  await page.goto('issues')
  await settled(page)
  const rows = page.locator('tbody tr')
  const before = await rows.count()
  await rows.first().getByRole('button', {name: 'Resolve'}).click()
  await expect(rows.first().getByRole('button', {name: 'Reopen'})).toBeVisible()
  await page.getByRole('button', {name: 'Refresh'}).click()
  await expect(rows).toHaveCount(before - 1)
  await page.reload()
  await expect(rows).toHaveCount(before)
})

test('another application of the demo shows the same screen', async ({page}) => {
  await page.goto('routes')
  await page.getByRole('combobox', {name: 'Application'}).selectOption('2')
  await expect(page).toHaveURL(/\/demo\/routes\?app=2$/)
  await expect(page.getByRole('navigation', {name: 'Views'}).locator('[aria-current]')).toHaveText('By route')
  await expect(page.locator('tbody tr').first()).toBeVisible()
})

test('the live screen moves', async ({page}) => {
  await page.goto('live')
  await expect(page.getByRole('main').getByRole('status').first()).toHaveText('Live')
  await expect(page.getByText(/^Peak/)).toBeVisible()
})

test('the banner says that it is a demo, to everyone, and leads to the guide in the language of the page', async ({
  page
}) => {
  await page.goto('')
  await expect(page).toHaveURL(/\/demo\/issues$/)
  const guide = page.getByRole('complementary', {name: 'About this demo'}).getByRole('link')
  await expect(guide).toHaveAttribute('href', '/docs/installation/')
  await checkAccessibility(page)
  await page.getByRole('button', {name: 'Français'}).first().click()
  await expect(page.getByRole('link', {name: 'Installer Veille'})).toHaveAttribute('href', '/fr/docs/installation/')
})

test('the site opens it in the language of its page, and the reader may choose another', async ({page}) => {
  const html = page.locator('html')
  await page.goto('?lang=fr')
  await expect(page).toHaveURL(/\/demo\/issues$/)
  await expect(html).toHaveAttribute('lang', 'fr')
  await page.goto('issues?lang=de')
  await expect(page.getByRole('main')).toBeVisible()
  await expect(html).toHaveAttribute('lang', 'fr')
  await page.goto('routes?app=2&lang=fr')
  await page.getByRole('button', {name: 'English'}).first().click()
  await expect(html).toHaveAttribute('lang', 'en')
  await expect(page).toHaveURL(/\/demo\/routes\?app=2$/)
})

test('the banner takes nothing from the menu, whose lamp stays in sight', async ({page}) => {
  await page.goto('routes')
  await settled(page)
  const lamp = page.getByText(/^(Usual|Calm) traffic/).first()
  await expect(lamp).toBeInViewport({ratio: 1})
  await page.mouse.wheel(0, 400)
  await expect(page.getByRole('complementary', {name: 'About this demo'})).toBeInViewport({ratio: 1})
  await expect(lamp).toBeInViewport({ratio: 1})
})

test('the log finds an order, whose trace goes back to the search', async ({page}) => {
  await page.goto('log')
  const box = page.getByRole('searchbox')
  const lines = page.locator('tbody tr')
  await box.fill('confirmation sent')
  await box.press('Enter')
  await expect(page).toHaveURL(/\/demo\/log\?q=/)
  const number = /\d{6}/.exec((await lines.first().textContent()) ?? '')?.[0] ?? ''
  await box.fill(number)
  await box.press('Enter')
  // One line more when no copy is left.
  await expect(lines.filter({hasNotText: number})).toHaveCount(0)
  expect(await lines.count()).toBeGreaterThanOrEqual(4)
  await lines.first().getByRole('link').click()
  await expect(page.getByRole('heading', {name: 'POST /checkout'})).toBeVisible()
  await expect(page.getByRole('link', {name: 'Log', exact: true})).toHaveAttribute('aria-current', 'page')
  await page.getByRole('link', {name: /Back/}).click()
  await expect(page).toHaveURL(new RegExp(`/demo/log\\?q=${number}$`))
})
