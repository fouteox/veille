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

test('the demo opens on any of its screens, with what is delivered and nothing else', async ({page, request}) => {
  const problems: string[] = []
  page.on('pageerror', error => problems.push(error.message))
  // Also what the rules of security refuse, and a file that is missing.
  page.on('console', message => {
    if (message.type() === 'error') problems.push(message.text())
  })
  await page.goto('/')
  await page.getByRole('link', {name: 'Try the demo'}).click()
  await expect(page).toHaveURL('/demo/issues')
  await page.locator('tbody').getByRole('link').first().click()
  await expect(page.getByRole('heading', {name: 'Latest occurrences'})).toBeVisible()
  await page.reload()
  await expect(page.getByRole('heading', {name: 'Latest occurrences'})).toBeVisible()
  expect(problems).toEqual([])

  const script = await page.locator('link[href*="/_app/"]').first().getAttribute('href')
  const kept = await request.get(script ?? '')
  expect(kept.headers()).toMatchObject({
    'cache-control': 'public, max-age=31536000, immutable',
    'content-encoding': 'br',
    'content-type': 'text/javascript; charset=utf-8'
  })
  expect((await request.get('/demo/issues')).headers()['cache-control']).toBe('private, no-cache, no-transform')
  expect((await request.get('/demo/_app/immutable/missing.js')).status()).toBe(404)
})

for (const address of ['/DEMO/issues', '//demo/issues'])
  test(`${address} leads to the demo, once`, async ({page, baseURL}) => {
    await page.goto(new URL(baseURL ?? '').origin + address)
    await expect(page).toHaveURL('/demo/issues')
    await expect(page.locator('tbody').getByRole('link').first()).toBeVisible()
  })
