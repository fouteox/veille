import {expect, test} from '@playwright/test'

test('a browser keeps only the files whose name changes with their content', async ({page, request}) => {
  const pageLoad = await page.goto('/docs/installation/')
  expect(pageLoad?.headers()['cache-control']).toBe('private, no-cache, no-transform')

  const style = await page.locator('link[rel=stylesheet]').first().getAttribute('href')
  const kept = await request.get(style ?? '')
  expect(kept.headers()['cache-control']).toBe('public, max-age=31536000, immutable')

  // During an update, the other version may answer: this absence must not be kept.
  const missing = await request.get('/_astro/missing.js')
  expect(missing.status()).toBe(404)
  expect(missing.headers()['cache-control']).toBe('no-store, no-transform')
})

test('the pages are compressed, although a proxy must not touch them', async ({request}) => {
  const answer = await request.get('/docs/installation/')
  expect(answer.headers()['content-encoding']).toBe('gzip')
})

test('robots.txt gives the list of the pages', async ({request}) => {
  const sitemap = /^Sitemap: https:\/\/[^/]+(.+)$/m.exec(await (await request.get('/robots.txt')).text())
  expect((await request.get(sitemap?.[1] ?? '/missing')).status()).toBe(200)
})

for (const [address, text] of [
  ['/missing', 'Page not found'],
  ['/fr/missing', 'Page non trouvée']
] as const) {
  test(`${address} says that this page is missing, with the look of the site`, async ({page}) => {
    const answer = await page.goto(address)
    expect(answer?.status()).toBe(404)
    expect(answer?.headers()['cache-control']).toBe('no-store, no-transform')
    await expect(page.getByRole('main')).toContainText(text)
    await expect(page.getByRole('link', {name: 'Documentation'})).toBeVisible()
  })
}

test('a redirection stays on the address of the visitor, behind any proxy', async ({request}) => {
  const answer = await request.get('/docs/installation', {maxRedirects: 0})
  expect(answer.headers()['location']).toBe('/docs/installation/')
})

test('the image says that it is ready', async ({request}) => {
  expect((await request.get('/healthz')).status()).toBe(200)
})
