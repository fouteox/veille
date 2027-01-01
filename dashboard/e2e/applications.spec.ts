import type {Route} from '@playwright/test'
import {issue, issues, listed, total, traffic} from './data.ts'
import {checkAccessibility, expect, settled, test} from './fixtures.ts'

const menu = 'complementary'

test('an application alone has no choice to offer', async ({page}) => {
  await page.goto('/issues')
  await settled(page)
  await expect(page.getByRole('combobox', {name: 'Application'})).toHaveCount(0)
  await expect(page).toHaveTitle('Issues · Veille')
})

test.describe('with several applications', () => {
  test.beforeEach(({api}) => {
    api.answers['applications'] = [
      {id: 1, name: 'Shop', todo: 5, received: true, repository: null},
      {id: 2, name: 'Blog', todo: 1200, received: true, repository: null},
      {id: 3, name: '', todo: 0, received: true, repository: null}
    ]
    // The first parameter chooses the answer: the application.
    api.answers['issues?app=2'] = listed([issue(3, 'exception', {exception_class: 'Unreadable'})])
    api.answers['issues/3?app=2'] = {
      issue: issue(3, 'exception', {exception_class: 'Unreadable'}),
      occurrences: [],
      log: []
    }
    api.answers['routes?app=2'] = [total('request', '6', 'GET /articles', 7, 0)]
    api.answers['traffic?app=2'] = {...traffic, todo: [3]}
  })

  test('the choice changes the application, keeps the screen, and stays in every address', async ({page, api}) => {
    await page.goto('/routes?period=7d&key=5')
    const choice = page.getByRole(menu).getByRole('combobox', {name: 'Application'})
    await expect(choice).toHaveValue('1')
    await expect(choice.getByRole('option')).toHaveText(['Application without a name', 'Blog (1,200)', 'Shop (5)'])
    await expect(page).toHaveTitle('GET /a · Routes · Shop · Veille')
    await page.getByLabel('Filter').fill('GET /a')

    await choice.selectOption({label: 'Blog (1,200)'})
    await expect(page).toHaveURL('/routes?app=2&period=7d')
    await expect(page).toHaveTitle('Routes · Blog · Veille')
    await expect(page.locator('tbody tr')).toContainText(['GET /articles'])
    // What was typed for the other one is gone.
    await expect(page.getByLabel('Filter')).toHaveValue('')
    await expect(page.getByRole('link', {name: 'Issues'}).locator('small')).toHaveText('1')
    await expect(choice).toBeFocused()

    api.asked.length = 0
    await page.getByRole('link', {name: 'Issues'}).click()
    await page.getByRole('link', {name: 'Unreadable'}).click()
    await expect(page).toHaveURL('/issues/3?app=2&period=7d')
    await settled(page)
    await page.getByRole('button', {name: 'Resolve'}).click()
    await expect(page.getByText('Resolved', {exact: true})).toBeVisible()
    expect(api.changes).toEqual([{id: '3?app=2', state: {state: 'resolved'}}])
    await page.getByRole('link', {name: 'Back'}).click()
    await page.getByRole('link', {name: 'Errors'}).click()
    await expect(page.getByRole('link', {name: 'Alpha'})).toHaveAttribute('href', '/issues/3?app=2&period=7d')
    await page.getByRole('link', {name: 'Log', exact: true}).click()
    await page.getByRole('button', {name: 'Show older lines'}).click()
    await expect(page.locator('tbody tr')).toHaveCount(6)
    await expect(page.locator('tbody a').last()).toHaveAttribute('href', '/traces/7?app=2&period=7d')
    expect(api.asked.filter(path => !path.includes('app=2'))).toEqual([])
  })

  test('an issue leads to the list of the other application, where the same number is another issue', async ({
    page
  }) => {
    await page.goto('/issues/3?app=2')
    await settled(page)
    const held = Promise.withResolvers<Route>()
    await page.route('**/api/issues/3?app=2', route => held.resolve(route))
    await page.getByRole('button', {name: 'Resolve'}).click()
    await expect(page.getByRole('link', {name: 'Back'})).toHaveAttribute('href', '/issues?app=2')
    await page.getByRole(menu).getByRole('combobox', {name: 'Application'}).selectOption('1')
    await expect(page).toHaveURL('/issues')
    const first = page.locator('tbody tr').first()
    await expect(first).toContainText(issues.exception.exception_class)
    // Even when the answer comes that late.
    const counted = page.waitForResponse('**/api/traffic')
    await (await held.promise).fulfill({status: 204})
    await counted
    await expect(first.getByRole('button')).toHaveText(['Resolve', 'Ignore'])
  })

  test('another link cancels a choice still waiting for its answer', async ({page}) => {
    await page.goto('/issues')
    await settled(page)
    const choice = page.getByRole(menu).getByRole('combobox', {name: 'Application'})
    const held = Promise.withResolvers<Route>()
    await page.route('**/api/issues?app=2*', route => held.resolve(route))
    await choice.selectOption('2')
    const route = await held.promise
    await expect(choice).toHaveValue('2')
    await page.getByRole('link', {name: 'Routes'}).click()
    await expect(page).toHaveTitle('Routes · Shop · Veille')
    await expect(choice).toHaveValue('1')
    // The late answer does not take the keyboard from where it is now.
    const filter = page.getByLabel('Filter')
    await filter.focus()
    await route.fallback()
    await (await route.request().response())?.finished()
    await expect(filter).toBeFocused()
  })

  test('an application that is gone leaves the choice of another one', async ({page, api}) => {
    api.failures['issues'] = 404
    await page.goto('/issues?app=9')
    await expect(page.getByRole('alert')).toBeVisible()
    delete api.failures['issues']
    await page.getByRole(menu).getByRole('combobox', {name: 'Application'}).selectOption('1')
    await expect(page.locator('tbody tr')).toHaveCount(5)
  })

  test('the choice stays after a failed reading', async ({page, api}) => {
    await page.goto('/issues?app=2')
    await settled(page)
    api.failures['applications'] = 500
    const read = page.waitForResponse('**/api/applications?app=2')
    await page.clock.runFor(60_000)
    await read
    await settled(page)
    await expect(page.getByRole(menu).getByRole('combobox')).toHaveValue('2')
    await expect(page).toHaveTitle('Issues · Blog · Veille')
  })

  test('the live screen says that it counts them all', async ({page}) => {
    await page.goto('/live?app=2')
    await expect(page.getByText('all applications together')).toBeVisible()
  })

  test('the choice can be read by everyone', async ({page}) => {
    await page.goto('/issues?app=2')
    await checkAccessibility(page)
  })

  test.describe('on a phone', () => {
    test.use({viewport: {width: 360, height: 740}, hasTouch: true, isMobile: true})

    test('the choice is above the title', async ({page}) => {
      await page.goto('/issues')
      const choice = page.getByRole('main').getByRole('combobox', {name: 'Application'})
      await expect(choice).toBeInViewport({ratio: 1})
      await choice.selectOption('2')
      await expect(page).toHaveURL('/issues?app=2')
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360)
    })
  })
})
