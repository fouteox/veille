import {AxeBuilder} from '@axe-core/playwright'
import {expect, test} from '@playwright/test'
import {readdirSync} from 'node:fs'

const documentation = readdirSync('../docs')
  .filter(file => file.endsWith('.md'))
  .map(file => `/docs/${file.replace('.md', '')}/`)
const pages = ['/', '/404.html', ...documentation]

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`${colorScheme} theme`, () => {
    test.use({colorScheme})
    for (const page of pages) {
      test(`everyone can read ${page}`, async ({page: browser}) => {
        await browser.goto(page)
        await expect(browser.locator('html')).toHaveAttribute('data-theme', colorScheme)
        const {violations} = await new AxeBuilder({page: browser}).analyze()
        expect(violations).toEqual([])
      })
    }
  })
}

for (const page of pages) {
  test(`${page} fits on a phone, and asks nothing of another site`, async ({page: browser, baseURL}) => {
    const elsewhere: string[] = []
    browser.on('request', request => {
      if (!request.url().startsWith(baseURL ?? '')) elsewhere.push(request.url())
    })
    await browser.setViewportSize({width: 360, height: 740})
    await browser.goto(page, {waitUntil: 'networkidle'})
    expect(await browser.evaluate(() => document.documentElement.scrollWidth)).toBe(360)
    expect(elsewhere).toEqual([])
  })
}

test('each page of the documentation is in the menu, under its own title', async ({page}) => {
  await page.goto('/docs/installation/')
  const links = await page.getByRole('navigation', {name: 'Main'}).getByRole('link').all()
  const targets = await Promise.all(links.map(link => link.getAttribute('href')))
  expect(new Set(targets)).toEqual(new Set(documentation))
  await expect(page.getByRole('heading', {level: 1})).toHaveText('Installation')
})

test('the search finds a setting', async ({page}) => {
  await page.goto('/')
  await page.getByRole('button', {name: 'Search'}).click()
  await page.getByRole('textbox', {name: 'Search'}).fill('VEILLE_RETENTION_DAYS')
  await expect(page.getByRole('link', {name: 'Configuration'}).first()).toBeVisible()
})

test('a visitor lights the lamp with the keyboard', async ({page}) => {
  await page.goto('/')
  const busy = page.getByRole('radio', {name: 'Busy'})
  await expect(busy).toBeChecked()
  await busy.focus()
  await page.keyboard.press('ArrowRight')
  await expect(page.getByRole('radio', {name: 'Exceptional'})).toBeChecked()
})
