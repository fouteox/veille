import {expect, test} from '@playwright/test'

test('a browser keeps only the files whose name changes with their content', async ({page, request}) => {
  const pageLoad = await page.goto('/docs/installation/')
  expect(pageLoad?.headers()['cache-control']).toBe('no-cache')

  const style = await page.locator('link[rel=stylesheet]').first().getAttribute('href')
  const kept = await request.get(style ?? '')
  expect(kept.headers()['cache-control']).toBe('public, max-age=31536000, immutable')

  // During an update, the other version may answer: this absence must not be kept.
  const missing = await request.get('/_astro/missing.js')
  expect(missing.status()).toBe(404)
  expect(missing.headers()['cache-control']).toBe('no-store')
})

test('a missing page says so, with the look of the site', async ({page}) => {
  const answer = await page.goto('/missing')
  expect(answer?.status()).toBe(404)
  await expect(page.getByRole('link', {name: 'Documentation'})).toBeVisible()
})

test('a redirection stays on the address of the visitor, behind any proxy', async ({request}) => {
  const answer = await request.get('/docs/installation', {maxRedirects: 0})
  expect(answer.headers()['location']).toBe('/docs/installation/')
})

test('the image says that it is ready', async ({request}) => {
  expect((await request.get('/healthz')).status()).toBe(200)
})
