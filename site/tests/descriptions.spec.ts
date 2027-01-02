import {expect, test} from '@playwright/test'
import {readdirSync} from 'node:fs'
import {descriptions, titles} from '../src/descriptions.ts'

const guides = readdirSync('../docs')
  .filter(file => file.endsWith('.md'))
  .map(file => file.replace('.md', ''))

test('each page has its own description, short enough for a search engine to show it whole', async ({page}) => {
  const seen = new Set<string>()
  const read = async (address: string): Promise<string> => {
    await page.goto(address)
    const description = (await page.locator('meta[name="description"]').getAttribute('content')) ?? ''
    expect(description.length, address).toBeLessThanOrEqual(160)
    expect(seen, address).not.toContain(description)
    seen.add(description)
    return description
  }
  for (const [language, home] of [
    ['en', '/'],
    ['fr', '/fr/']
  ] as const) {
    expect(await read(home)).toContain('Nightwatch')
    for (const guide of guides) {
      expect(await read(`${home}docs/${guide}/`), guide).toBe(descriptions[guide]?.[language])
    }
  }
})

test('a search engine reads what a page is for, where its name is too short', async ({page}) => {
  for (const [language, docs, name] of [
    ['en', '/docs/', 'Alerts'],
    ['fr', '/fr/docs/', 'Alertes']
  ] as const) {
    for (const guide of guides) {
      const title = titles[guide]?.[language]
      if (title === undefined) continue
      await page.goto(`${docs}${guide}/`)
      await expect(page).toHaveTitle(`${title} | Veille`)
      await expect(page.locator('meta[property="og:title"]')).toHaveAttribute('content', title)
      expect(`${title} | Veille`.length, title).toBeLessThanOrEqual(60)
    }
    // The reader and the menu keep the name.
    await page.goto(`${docs}alerts/`)
    await expect(page.getByRole('heading', {level: 1})).toHaveText(name)
    await expect(page.getByRole('link', {name, exact: true}).first()).toBeVisible()
  }
})
