import {expect, test} from '@playwright/test'
import {readdirSync} from 'node:fs'
import {descriptions} from '../src/descriptions.ts'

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
