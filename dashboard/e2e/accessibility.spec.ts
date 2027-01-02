import {SEEN} from '#lib/testing.ts'
import {traffic} from './data.ts'
import {checkAccessibility, expect, settled, test} from './fixtures.ts'

const screens = [
  '/issues',
  '/issues?state=ignored',
  '/issues/3',
  '/exceptions?period=30d',
  '/n-plus-one',
  '/routes',
  '/routes?key=5',
  '/slow-requests',
  '/jobs',
  '/runs/job/3',
  '/queries',
  '/outgoing-requests',
  '/traces/8',
  '/log',
  '/log?q=absent&level=error',
  '/live'
]
const sizes = {desktop: {width: 1340, height: 852}, phone: {width: 360, height: 740}}

for (const [size, viewport] of Object.entries(sizes))
  test.describe(`on a ${size}`, () => {
    test.use({viewport})
    for (const path of screens)
      test(`${path} is accessible`, async ({page, api}) => {
        api.answers['losses'] = [{reason: 'relay', events: 336, last_seen: SEEN}]
        await page.goto(path)
        await checkAccessibility(page)
      })
  })

test('what opens, what fails and what is under the mouse stay accessible', async ({page, api}) => {
  await page.goto('/issues')
  await settled(page)
  api.answers['traffic'] = {...traffic, todo: [3, 4, 5, 6, 7, 8]}
  await page.clock.runFor(60_000)
  await expect(page.getByText('1 new issue')).toBeVisible()
  await page.locator('.lamp').click()
  await page.locator('tbody tr').first().getByRole('button', {name: 'Resolve'}).hover()
  await checkAccessibility(page)

  await page.goto('/issues/3')
  await settled(page)
  await page.evaluate(() => {
    navigator.clipboard.writeText = () => Promise.reject(new Error('refused'))
  })
  await page.getByRole('button', {name: 'Copy'}).click()
  await page.getByRole('button', {name: 'Show the stack'}).click()
  await expect(page.getByRole('textbox')).toBeVisible()
  await checkAccessibility(page)
  await page.getByRole('button', {name: 'Erase'}).click()
  await checkAccessibility(page)

  api.failures['charts'] = 502
  api.failures['losses'] = 502
  await page.goto('/routes?order=errors')
  await expect(page.getByText('Chart unavailable')).toBeVisible()
  await page.getByText('How to read this screen').click()
  await checkAccessibility(page)

  api.failures['jobs'] = 502
  await page.goto('/jobs')
  await expect(page.getByRole('alert')).toBeVisible()
  await checkAccessibility(page)
})

test('nothing but the chart is lost when the colors are imposed by the system', async ({page}) => {
  await page.emulateMedia({forcedColors: 'active'})
  await page.goto('/routes?period=7d')
  await settled(page)
  // The screen, the view, the period and the order chosen differ from their neighbors.
  for (const [group, property] of [
    // Not the background: without any, it already differs from that of a link that has one.
    [page.getByRole('navigation', {name: 'Screens'}), 'color'],
    [page.getByRole('navigation', {name: 'Views'}), 'border-bottom-color'],
    [page.getByRole('group', {name: 'Period'}), 'color'],
    [page.getByRole('group', {name: 'Order'}), 'color']
  ] as const) {
    const color = (selector: string) =>
      group
        .locator(selector)
        .first()
        .evaluate((node, name) => getComputedStyle(node).getPropertyValue(name), property)
    expect(await color('[aria-current]')).not.toBe(await color('a:not([aria-current])'))
  }
  // On a black background, a mark takes the color of the other texts.
  await page.emulateMedia({forcedColors: 'active', colorScheme: 'dark'})
  await page.goto('/issues')
  await expect(page.locator('mark').first()).toHaveCSS('color', 'rgb(255, 255, 255)')
})
