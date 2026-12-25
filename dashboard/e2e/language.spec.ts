import protocol from '../../protocol/v1.json' with {type: 'json'}
import {total} from './data.ts'
import {expect, settled, test} from './fixtures.ts'

test.describe('in a French browser', () => {
  test.use({locale: 'fr-FR'})

  test('the screens are in French, with French numbers and dates', async ({page}) => {
    await page.goto('/issues')
    await expect(page).toHaveTitle('Problèmes · Veille')
    await expect(page.locator('html')).toHaveAttribute('lang', 'fr')
    const row = page.locator('tbody tr')
    await expect(row.first().getByRole('button')).toHaveText(['Résoudre', 'Ignorer'])
    await expect(row.nth(2)).toContainText('1,54 s la dernière fois, seuil 1 s')
    await expect(row.last()).toContainText('Prévue le 22/12 00:12:09, planificateur arrêté')
    await expect(row.first()).toContainText('1\u202f234')
    await expect(row.first().getByRole('time').last()).toHaveText('il y a 12\u00a0h')
    await expect(page.locator('.lamp')).toHaveText('Trafic fort')
    // A language only detected is not a choice: another one would be followed.
    expect((await page.context().storageState()).origins).toEqual([])
    await row.first().getByRole('button', {name: 'Résoudre'}).click()
    await expect(row.first().getByRole('status')).toHaveText('Résolu')
    await page.getByRole('link', {name: 'SQL'}).click()
    await expect(page.getByRole('columnheader')).toHaveText([
      'Requête SQL',
      'Temps total',
      'Appels',
      'Moyenne',
      'p95',
      'Dernière trace'
    ])
  })

  test('the name of the requests without a route is translated', async ({page, api}) => {
    api.answers['routes'] = [
      total('request', '5', protocol.labels.unmatched_route, 8, 0),
      total('request', '6', 'GET /a', 1, 0)
    ]
    await page.goto('/routes')
    const names = page.locator('tbody tr td:first-child')
    await expect(names).toContainText(['HTTP (aucune route trouvée)', 'GET /a'])
    await page.getByLabel('Filtrer').fill('aucune')
    await expect(names).toHaveCount(1)
  })

  test('another language can be chosen, and is remembered', async ({page}) => {
    await page.goto('/routes?period=7d')
    await expect(page.getByRole('heading', {level: 1})).toHaveText('Routes')
    const english = page.getByRole('complementary').getByRole('button', {name: 'English'})
    // A screen reader says its name in its own language.
    await expect(english).toHaveAttribute('lang', 'en')
    await english.click()
    await expect(page.getByText('Calls per 2 hours')).toBeVisible()
    await expect(page).toHaveURL('/routes?period=7d')
    await expect(page.locator('html')).toHaveAttribute('lang', 'en')
    await page.reload()
    await settled(page)
    await expect(page.getByText('Calls per 2 hours')).toBeVisible()
  })

  test('a language chosen in another tab does not mix with that of this one', async ({page, context, api}) => {
    await page.goto('/issues')
    await settled(page)
    const other = await context.newPage()
    await other.route('**/api/**', route => api.answer(route))
    await other.goto('/issues')
    await other.getByRole('complementary').getByRole('button', {name: 'English'}).click()
    await expect(other).toHaveTitle('Issues · Veille')
    await page.getByRole('link', {name: 'SQL'}).click()
    await expect(page.getByRole('columnheader').first()).toHaveText('Requête SQL')
    await page.reload()
    await expect(page.getByRole('columnheader').first()).toHaveText('SQL query')
  })
})

test.describe('in a browser of another language', () => {
  test.use({locale: 'de-DE', viewport: {width: 360, height: 740}})

  test('the screens are in English, and a phone can change it too', async ({page}) => {
    await page.goto('/issues')
    await expect(page).toHaveTitle('Issues · Veille')
    await page.getByRole('main').getByRole('button', {name: 'français'}).click()
    await expect(page).toHaveTitle('Problèmes · Veille')
  })
})
