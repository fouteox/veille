import type {Page, Route} from '@playwright/test'
import {issue, listed, traffic} from './data.ts'
import {expect, hide, settled, test, texts} from './fixtures.ts'

const rows = (page: Page) => page.locator('tbody tr')
const count = (page: Page) => page.getByRole('navigation', {name: 'Screens'}).getByRole('link').first().locator('small')
const minute = 60_000

test('the first screen gathers what is to do, without a period or a chart', async ({page}) => {
  await page.goto('/')
  await expect(page).toHaveURL('/issues')
  await expect(page).toHaveTitle('Issues · Veille')
  expect(await texts(rows(page).locator('.type'))).toEqual([
    'Error Came back',
    'Failure',
    'Slow route',
    'N+1',
    'Missed task'
  ])
  // What only slows things down is not in red.
  await expect(rows(page).locator('.type.red')).toHaveText([/^ ?Error/, 'Failure', 'Missed task'])
  const list = await texts(rows(page))
  expect(list[1]).toContain('Status 502, api.test answered 503')
  expect(list[2]).toContain('1.54s last time, threshold 1s')
  // The line to fix is read without opening anything.
  expect(list[3]).toContain('select 9 GET /a · 12 times in the last request, app/Blog.php:14')
  expect(list[4]).toContain('Due on Dec 22, 00:12:09, the scheduler was stopped')
  expect(list[1]).not.toContain('user')
  await expect(rows(page).first().getByRole('time').last()).toHaveAttribute(
    'title',
    'December 22, 2026 at 00:12:09 GMT+1'
  )
  await expect(page.getByRole('link', {name: 'View the trace'})).toHaveCount(3)
  await expect(page.getByRole('group', {name: 'Period'})).toHaveCount(0)
})

test('a screen asks for each thing once', async ({page, api}) => {
  await page.goto('/issues')
  await settled(page)
  expect(api.asked.toSorted()).toEqual(['applications', 'issues?state=todo', 'losses?period=24h', 'traffic'])
})

test('the keyboard can skip the menu', async ({page}) => {
  await page.goto('/issues')
  await settled(page)
  await page.keyboard.press('Tab')
  await expect(page.getByRole('link', {name: 'Skip to content'})).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page.getByRole('main')).toBeFocused()
})

test('a decision keeps the issue in place and can be taken back', async ({page, api}) => {
  await page.goto('/issues')
  const first = rows(page).first()
  await expect(count(page)).toHaveText('5')
  // A failure leaves it as it was.
  api.failures['issues/3'] = 403
  await first.getByRole('button', {name: 'Resolve'}).click()
  await expect(first.getByRole('status')).toContainText('must send the Host header')
  await expect(first.getByRole('button', {name: 'Resolve'})).toBeInViewport({ratio: 1})
  // Nor does its end go out of the cell.
  expect(await first.getByRole('status').evaluate(({scrollWidth, clientWidth}) => scrollWidth - clientWidth)).toBe(0)
  delete api.failures['issues/3']
  // The menu does not wait for the next minute to count one less.
  api.answers['traffic'] = {...traffic, todo: [4, 5, 6, 7]}
  await first.getByRole('button', {name: 'Resolve'}).click()
  await expect(first.getByRole('status')).toHaveText('Resolved')
  await expect(count(page)).toHaveText('4')
  await expect(rows(page)).toHaveCount(5)
  // The filter takes the row away then brings it back, with what was decided.
  const filter = page.getByLabel('Filter')
  await filter.fill('select 9')
  await expect(rows(page)).toHaveCount(1)
  await filter.fill('')
  await expect(rows(page)).toHaveCount(5)
  await expect(first.getByRole('status')).toHaveText('Resolved')
  await first.getByRole('button', {name: 'Reopen'}).click()
  await expect(first.getByRole('button', {name: 'Ignore'})).toBeVisible()
  expect(api.changes).toEqual([
    {id: '3', state: {state: 'resolved'}},
    {id: '3', state: {state: 'resolved'}},
    {id: '3', state: {state: 'todo'}}
  ])
})

test('a double click decides once', async ({page}) => {
  await page.goto('/issues')
  const held: Route[] = []
  await page.route('**/api/issues/3', route => held.push(route))
  const first = rows(page).first()
  await first.getByRole('button', {name: 'Resolve'}).dblclick()
  await expect(first.getByRole('button', {name: 'Resolve'})).toBeDisabled()
  await Promise.all(held.map(route => route.fulfill({status: 204})))
  await expect(first.getByRole('button', {name: 'Reopen'})).toBeVisible()
  expect(held).toHaveLength(1)
})

test('the keyboard stays on the issue it decided', async ({page, api}) => {
  await page.goto('/issues')
  const second = rows(page).nth(1)
  await second.getByRole('button', {name: 'Ignore'}).focus()
  await page.keyboard.press('Enter')
  await expect(second.getByRole('button', {name: 'Reopen'})).toBeFocused()
  await expect(second.getByRole('status')).toHaveText('Ignored')
  await page.keyboard.press('Enter')
  await expect(second.getByRole('button', {name: 'Resolve'})).toBeFocused()
  expect(api.changes.map(({state}) => state)).toEqual([{state: 'ignored'}, {state: 'todo'}])

  // Gone elsewhere before the answer, it stays there.
  const held = Promise.withResolvers<Route>()
  await page.route('**/api/issues/4', route => held.resolve(route))
  await second.getByRole('button', {name: 'Ignore'}).click()
  await page.getByLabel('Filter').focus()
  await (await held.promise).fulfill({status: 204})
  await expect(second.getByRole('button', {name: 'Reopen'})).toBeVisible()
  await expect(page.getByLabel('Filter')).toBeFocused()
})

test('a decision made during a refresh is not lost', async ({page}) => {
  await page.goto('/issues')
  const third = rows(page).nth(2)
  await expect(third).toBeVisible()
  const held = Promise.withResolvers<Route>()
  await page.route('**/api/issues?*', route => held.resolve(route))
  await page.getByRole('button', {name: 'Refresh'}).click()
  const route = await held.promise
  await third.getByRole('button', {name: 'Ignore'}).click()
  await expect(third.getByRole('button', {name: 'Reopen'})).toBeVisible()
  // The answer does not know about it yet.
  await route.fallback()
  await settled(page)
  await expect(third.getByRole('button', {name: 'Reopen'})).toBeVisible()
})

test('a decision that arrives late only changes its own issue', async ({page}) => {
  await page.goto('/issues/3?period=7d')
  const held = Promise.withResolvers<Route>()
  await page.route('**/api/issues/3', route =>
    route.request().method() === 'PATCH' ? held.resolve(route) : route.fallback()
  )
  await page.getByRole('button', {name: 'Ignore'}).click()
  await page.getByRole('link', {name: '← Back'}).click()
  await rows(page).nth(1).getByRole('link', {name: 'GET /a'}).click()
  await expect(page.locator('.issue')).toContainText('503')
  const counted = page.waitForResponse('**/api/traffic')
  await (await held.promise).fulfill({status: 204})
  await counted
  await expect(page.locator('.issue').getByRole('button', {name: 'Ignore'})).toBeVisible()
})

test('the lists of resolved and ignored issues have an address', async ({page}) => {
  await page.goto('/issues')
  await expect(rows(page)).toHaveCount(5)
  // A screen reader only says what arrives in a place that it already knows.
  const known = await page.getByRole('main').getByRole('status').last().elementHandle()
  await page.getByRole('link', {name: 'Ignored'}).click()
  await expect(page.getByText('No ignored issues.')).toBeVisible()
  expect(await known?.innerText()).toBe('No ignored issues.')
  await expect(page).toHaveURL('/issues?state=ignored')
  await page.getByRole('link', {name: 'Resolved'}).click()
  await expect(page.getByText('No resolved issues.')).toBeVisible()
  await page.getByRole('link', {name: 'To do'}).click()
  await expect(page).toHaveURL('/issues')
  await expect(rows(page)).toHaveCount(5)
})

test('the menu counts the issues of the list just opened', async ({page, api}) => {
  await page.goto('/routes')
  await expect(count(page)).toHaveText('5')
  api.answers['traffic'] = {...traffic, todo: [3, 4]}
  await page.getByRole('link', {name: 'Issues'}).click()
  await expect(count(page)).toHaveText('2')
})

test('new issues are announced without moving the list', async ({page, api}) => {
  await page.goto('/issues')
  const news = page.getByRole('button', {name: 'refresh', exact: false}).filter({hasText: 'new issue'})
  await expect(rows(page)).toHaveCount(5)
  await expect(news).toHaveCount(0)
  // An issue resolved here that came back is a new one.
  await rows(page).nth(1).getByRole('button', {name: 'Resolve'}).click()
  await expect(rows(page).nth(1).getByRole('status')).toHaveText('Resolved')
  api.answers['traffic'] = {...traffic, todo: [3, 4, 5, 6, 7, 8, 9]}
  await page.clock.runFor(minute)
  await expect(news).toHaveText('3 new issues, refresh')
  await expect(rows(page)).toHaveCount(5)
  // Somebody else resolved the last one meanwhile: the list knows it before the menu.
  api.answers['issues?state=todo'] = listed([3, 4, 5, 6, 7, 8].map(id => issue(id, 'failure', {label: `GET /${id}`})))
  await news.focus()
  await page.keyboard.press('Enter')
  await expect(rows(page)).toHaveCount(6)
  await expect(news).toHaveCount(0)
  // The button is gone: the keyboard does not fall back to the top of the page.
  await expect(page.getByRole('heading', {level: 1})).toBeFocused()
})

test('an issue just decided is not a new one, while the menu counts again', async ({page, api}) => {
  // Opened from another screen, the list is read before the traffic.
  await page.goto('/routes')
  await page.getByRole('link', {name: 'Issues'}).click()
  await expect(rows(page)).toHaveCount(5)
  await settled(page)
  const held = Promise.withResolvers<Route>()
  await page.route('**/api/traffic', route => held.resolve(route))
  await rows(page).first().getByRole('button', {name: 'Resolve'}).click()
  const route = await held.promise
  await expect(rows(page).first().getByRole('status')).toHaveText('Resolved')
  await expect(page.getByText('new issue')).toHaveCount(0)
  // One that arrived meanwhile is announced.
  api.answers['traffic'] = {...traffic, todo: [4, 5, 6, 7, 8]}
  await route.fallback()
  await expect(page.getByText('1 new issue, refresh')).toBeVisible()
})

test('every issue can be read, searched and announced, however many there are', async ({page, api}) => {
  const ids = Array.from({length: 450}, (_, index) => index + 1)
  api.answers['issues?state=todo'] = listed(ids.map(id => issue(id, 'failure', {label: `GET /${id}`})))
  api.answers['traffic'] = {...traffic, todo: ids}
  await page.goto('/issues')
  await expect(page.getByText('450 rows', {exact: true})).toBeVisible()
  // They are drawn while scrolling.
  await expect(rows(page)).toHaveCount(100)
  await rows(page).last().scrollIntoViewIfNeeded()
  await expect(rows(page)).toHaveCount(200)
  await page.getByLabel('Filter').fill('/449')
  await expect(rows(page)).toHaveCount(1)
  await expect(page.getByText('1 row', {exact: true})).toBeVisible()
  api.answers['traffic'] = {...traffic, todo: [...ids, 451]}
  await page.clock.runFor(minute)
  await expect(page.getByRole('button', {name: '1 new issue, refresh'})).toBeVisible()
})

test('an issue missing from a list is not always a new one', async ({page, api}) => {
  const ids = Array.from({length: 101}, (_, index) => index + 1)
  api.answers['issues?state=todo'] = listed(
    ids.slice(1).map(id => issue(id, 'failure')),
    true
  )
  api.answers['traffic'] = {...traffic, todo: ids}
  await page.goto('/issues')
  await expect(page.getByText('First 100 results only')).toBeVisible()
  await expect(count(page)).toHaveText('101')
  // Only what is read after the list can announce something.
  api.answers['traffic'] = {...traffic, todo: [...ids, 102]}
  await page.clock.runFor(minute)
  await expect(count(page)).toHaveText('102')
  await expect(page.getByText('new issue')).toHaveCount(0)
  // The filter only reads these ones, and says how many it keeps.
  await page.getByLabel('Filter').fill('get')
  await expect(page.getByText('100 rows among the first 100', {exact: true})).toBeVisible()
  // Nor are the issues to do, in the list of the ignored ones.
  api.answers['issues?state=ignored'] = listed([issue(9, 'failure', {state: 'ignored'})])
  await page.getByRole('link', {name: 'Ignored'}).click()
  await expect(rows(page)).toHaveCount(1)
  api.answers['traffic'] = {...traffic, todo: [3, 4]}
  await page.clock.runFor(minute)
  await expect(count(page)).toHaveText('2')
  await expect(page.getByText('new issue')).toHaveCount(0)
})

test('a list is only good news once something was received', async ({page, api}) => {
  const shop = {id: 1, name: '', todo: 0, repository: null}
  api.answers['issues?state=todo'] = listed([])
  api.answers['traffic'] = {...traffic, todo: []}
  api.answers['applications'] = [{...shop, received: false}]
  await page.goto('/issues')
  await expect(page.getByText('Nothing received yet.')).toBeVisible()
  await expect(count(page)).toHaveCount(0)
  api.answers['applications'] = [
    {...shop, received: true},
    {...shop, id: 2, received: false}
  ]
  await page.clock.runFor(minute)
  await expect(page.getByText('Nothing to do.')).toBeVisible()
})

test('without its list, the screen does not offer a period, which it does not have', async ({page, api}) => {
  api.failures['issues'] = 500
  await page.goto('/issues')
  await expect(page.getByRole('alert')).toContainText('The storage does not answer.')
  await expect(page.getByRole('group', {name: 'Period'})).toHaveCount(0)
})

test('an empty list fills itself, except in a hidden tab', async ({page, api}) => {
  api.answers['issues?state=todo'] = listed([])
  api.answers['traffic'] = {...traffic, todo: []}
  await page.goto('/issues')
  await expect(page.getByText('Nothing to do.')).toBeVisible()
  await hide(page, true)
  api.answers['issues?state=todo'] = listed([issue(8, 'failure')])
  api.answers['traffic'] = {...traffic, todo: [8]}
  const asked = api.asked.length
  await page.clock.runFor(2 * minute)
  expect(api.asked).toHaveLength(asked)
  await expect(rows(page)).toHaveCount(0)
  await hide(page, false)
  await expect(rows(page)).toHaveCount(1)
})
