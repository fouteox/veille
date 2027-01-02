import type {Page} from '@playwright/test'
import {before, issues, listed, logged, occurrence} from './data.ts'
import {expect, settled, test, texts} from './fixtures.ts'

const panel = (page: Page) => page.locator('.issue')
const rows = (page: Page) => page.locator('tbody tr')

/** Keeps what the page copies, or refuses it. */
const clipboard = (page: Page, allowed: boolean) =>
  page.evaluate(works => {
    navigator.clipboard.writeText = async text => {
      if (!works) throw new Error('refused')
      document.documentElement.dataset['copied'] = text
    }
  }, allowed)
const copied = async (page: Page) => (await page.locator('html').getAttribute('data-copied')) ?? ''

test('an issue shows what it is, its chart over seven days and its occurrences', async ({page, api}) => {
  await page.goto('/issues')
  await settled(page)
  api.asked.length = 0
  await page.getByRole('link', {name: 'Refusal'}).click()
  await expect(page.getByRole('heading', {name: 'Refusal', level: 1})).toBeVisible()
  await expect(page).toHaveURL('/issues/3?period=7d')
  await expect(page.getByText('Occurrences per 2 hours')).toBeVisible()
  expect(api.asked.toSorted()).toEqual(['charts/issues?period=7d&key=3', 'issues/3?period=7d', 'losses?period=7d'])
  await expect(page.getByRole('navigation', {name: 'Screens'}).locator('[aria-current]')).toContainText('Issues')
  await expect(page.getByRole('navigation', {name: 'Views'})).toHaveCount(0)
  await expect(panel(page)).toContainText('Came back')
  await expect(panel(page)).toContainText('balance')
  // Even without an occurrence in the period, it says where to look.
  await expect(panel(page)).toContainText('Last seen in GET /a')
  expect(await texts(panel(page).locator('.figures > div'))).toEqual([
    'Occurrences 1,234 more than 100 users',
    'First 2d ago version v1',
    'Last 12h ago version v2'
  ])
  const stack = panel(page).getByRole('button', {name: 'stack'})
  await expect(stack).toHaveText('Show the stack, 2 lines')
  await expect(stack).toHaveAttribute('aria-expanded', 'false')
  await stack.click()
  await expect(stack).toHaveAttribute('aria-expanded', 'true')
  // The lines of the application stand out.
  await expect(panel(page).locator('.stack span')).toHaveText(['app/A.php:1', 'vendor/a.php:2'])
  await expect(panel(page).locator('.stack .own')).toHaveText('app/A.php:1')
  // Only a message that differs from that of the issue is repeated.
  await expect(rows(page).first()).not.toContainText('balance')
  await expect(rows(page).last()).toContainText('another')
  expect((await texts(rows(page).last().getByRole('cell'))).slice(1)).toEqual(['Failed for good', '1.5ms', '—'])
  await expect(rows(page).locator('.red')).toHaveText(['500', 'Failed for good'])
})

test('an error comes with what the log said just before', async ({page, api}) => {
  await page.goto('/issues/3')
  const lines = panel(page).getByRole('listitem')
  await expect(panel(page).getByRole('heading', {name: 'Log before the last error'})).toBeVisible()
  expect(await texts(lines)).toEqual([
    '00:12:09.000 info Order received',
    '00:12:09.000 info Card read',
    '00:12:09.000 info Address checked',
    '00:12:09.000 notice Bank called again order=290255…',
    '00:12:09.000 warning Stock is low, one left…'
  ])
  await expect(lines.locator('.warned')).toHaveText('warning')
  await panel(page).getByRole('button', {name: 'Show the 6 lines'}).click()
  await expect(lines).toHaveCount(6)
  await expect(lines.first()).toContainText('Cart opened')
  await panel(page).getByRole('button', {name: 'Show the last lines only', expanded: true}).press('Enter')
  await expect(lines).toHaveCount(5)

  api.answers['issues/6'] = {issue: issues.repeated, occurrences: [], log: [before(logged('Alone', 'info', 1))]}
  await page.goto('/issues/6')
  await expect(lines).toHaveText(/Alone/)
  await expect(panel(page).getByRole('button', {name: /lines/})).toHaveCount(0)

  await page.goto('/issues/4')
  await expect(panel(page)).toContainText('api.test answered 503')
  await expect(panel(page).getByRole('list')).toHaveCount(0)
})

test('the copied report can be read on its own', async ({page, baseURL}) => {
  await page.goto('/issues/3?period=7d')
  await settled(page)
  await clipboard(page, true)
  // The place reached in the page is not part of the address.
  await page.getByRole('link', {name: 'Skip to content'}).press('Enter')
  await expect(page).toHaveURL('/issues/3?period=7d#content')
  await panel(page).getByRole('button', {name: 'Copy'}).click()
  await expect(panel(page).getByRole('status').filter({hasText: 'Copied'})).toBeVisible()
  const report = await copied(page)
  expect(report).toMatch(/^```\nRefusal\nbalance\n\nError, 1,234 times/)
  expect(report).toContain('vendor/a.php:2')
  expect(report).toContain('App\\Jobs\\Send · Failed for good')
  expect(report).toContain('Recent occurrences per 2 hours')
  // Without the data, which only the page shows.
  expect(report).toMatch(/ Bank called again$/m)
  expect(report.endsWith(`\n\n${baseURL}/issues/3?period=7d`)).toBe(true)
  // What was just decided is in the next copy.
  await panel(page).getByRole('button', {name: 'Resolve', exact: true}).click()
  await expect(panel(page).getByRole('status').filter({hasText: 'Resolved'})).toBeVisible()
  await panel(page).getByRole('button', {name: 'Copy'}).click()
  await expect.poll(() => copied(page)).toMatch(/^Error, 1,234 times, .*, resolved$/m)
})

test('without a clipboard, the text is ready to be copied by hand', async ({page}) => {
  await page.goto('/issues/3?period=7d')
  await settled(page)
  await clipboard(page, false)
  await panel(page).getByRole('button', {name: 'Copy'}).click()
  await expect(page.getByRole('textbox')).toBeFocused()
  expect(await page.evaluate(() => String(getSelection()))).toMatch(/^```\nRefusal\nbalance/)
  await expect(page.getByRole('textbox')).toHaveValue(/^```\nRefusal\nbalance/)
})

test('a trace goes back to the issue, the issue to its list, and the menu to its own period', async ({page}) => {
  await page.goto('/issues?period=1h')
  await page.getByRole('link', {name: 'Refusal'}).click()
  await rows(page).first().getByRole('link', {name: 'View →'}).click()
  await expect(page.getByRole('heading', {name: 'Timeline'})).toBeVisible()
  await page.reload()
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/issues/3?period=7d')
  await expect(page.getByRole('link', {name: 'Routes'})).toHaveAttribute('href', '/routes?period=1h')
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/issues?period=1h')
  await expect(rows(page)).toHaveCount(5)
})

test('what is said about an issue does not follow to another one', async ({page, api}) => {
  await page.goto('/issues/3')
  await page.getByRole('link', {name: '← Back'}).click()
  await rows(page).nth(1).getByRole('link').first().click()
  await expect(panel(page)).toContainText('Failure')
  api.failures['issues/4'] = 403
  await panel(page).getByRole('button', {name: 'Resolve', exact: true}).click()
  await expect(panel(page)).toContainText('Refused.')
  await page.evaluate(() => history.go(-2))
  await expect(panel(page)).toContainText('balance')
  await expect(panel(page)).not.toContainText('Refused.')
})

test('what is no longer kept leads back to where it was opened', async ({page, api}) => {
  api.failures['issues/3'] = 404
  api.failures['traces'] = 404
  const gone = page.getByRole('alert').filter({hasText: 'This is no longer kept.'})
  await page.goto('/issues?period=1h')
  await page.getByRole('link', {name: 'Refusal'}).click()
  await expect(gone).toBeVisible()
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/issues?period=1h')
  await page.getByRole('link', {name: 'Routes'}).click()
  await page.getByRole('link', {name: 'View →'}).click()
  await expect(gone).toBeVisible()
  await page.getByRole('link', {name: '← Back'}).click()
  await expect(page).toHaveURL('/routes?period=1h')
})

test('the other issues say what they are about', async ({page, api}) => {
  api.answers['issues/6'] = {
    issue: issues.repeated,
    occurrences: [occurrence('', {repeats: 12, status: 200, flags: 1})],
    log: []
  }
  await page.goto('/issues/6')
  await expect(page.getByRole('heading', {name: 'N+1 in GET /a', level: 1})).toBeVisible()
  await expect(panel(page).locator('> p')).toHaveText('12 times in the last request')
  await expect(panel(page)).toContainText('select 9')
  await expect(panel(page).locator('.stack')).toHaveText('app/Blog.php:14')
  await expect(rows(page).first()).toContainText('12 times')

  // An exception of an HTTP client: its message, then the service that caused it.
  const refused = {...issues.exception, cause_host: 'api.test', cause_status: 503}
  api.answers['issues/3'] = {issue: refused, occurrences: [], log: []}
  await page.goto('/issues/3')
  await expect(panel(page).locator('> p')).toHaveText(['balance', 'api.test answered 503', 'Last seen in GET /a'])
})

test('an issue that is no longer to do says so', async ({page, api}) => {
  for (const [state, text] of [
    ['resolved', 'Resolved'],
    ['next_deployment', 'Waiting for a version after v3'],
    ['ignored', 'Ignored']
  ] as const) {
    api.answers['issues/3'] = {issue: {...issues.exception, state}, occurrences: [], log: []}
    await page.goto('/issues/3')
    await expect(panel(page).locator('.actions')).toHaveText(new RegExp(`Reopen\\s*${text}$`))
  }
})

test('an issue can be resolved at the next deployment, once its version is known', async ({page, api}) => {
  const buttons = panel(page).locator('.actions').getByRole('button')
  await page.goto('/issues/3?period=7d')
  await expect(buttons).toHaveText(['Resolve', 'Resolve at next deployment', 'Ignore'])
  await buttons.nth(1).click()
  await expect(buttons).toHaveText(['Reopen'])
  await expect(buttons).toBeFocused()
  await expect(panel(page).locator('.actions').getByRole('status')).toHaveText('Waiting for a version after v3')
  expect(api.changes).toEqual([{id: '3', state: {state: 'next_deployment'}}])

  // The list of the resolved ones tells those that wait.
  api.answers['issues?state=resolved'] = listed([
    {...issues.exception, state: 'next_deployment'},
    {...issues.failure, state: 'resolved'}
  ])
  await page.goto('/issues?state=resolved')
  await expect(rows(page).getByRole('status')).toHaveText(['Waiting for a version after v3', ''])

  api.answers['issues/3'] = {issue: {...issues.exception, last_release: ''}, occurrences: [], log: []}
  await page.goto('/issues/3?period=7d')
  await expect(buttons).toHaveText(['Resolve', 'Ignore'])
})

test('an issue is erased once the reader confirms it', async ({page, api}) => {
  const dialog = page.getByRole('dialog', {name: 'Erase this issue for good?'})
  const erase = panel(page).getByRole('button', {name: 'Erase', exact: true}).first()
  await page.goto('/issues?app=2&period=1h')
  await page.getByRole('link', {name: 'Refusal'}).click()
  await erase.click()
  await expect(dialog.getByRole('button', {name: 'Cancel'})).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(dialog).toBeHidden()
  await expect(erase).toBeFocused()
  expect(api.erased).toEqual([])

  api.failures['issues/3'] = 500
  await erase.click()
  await dialog.getByRole('button', {name: 'Erase'}).click()
  await expect(dialog.getByRole('status')).toContainText('The storage does not answer.')
  await expect(page).toHaveURL(/\/issues\/3\?/)
  delete api.failures['issues/3']
  await dialog.getByRole('button', {name: 'Erase'}).click()
  await expect(page).toHaveURL('/issues?app=2&period=1h')
  expect(api.erased).toEqual(['issues/3?app=2', 'issues/3?app=2'])
  // The page of what is gone is not behind the button of the browser.
  await page.goBack()
  await expect(page).toHaveURL('/issues?app=2&period=1h')
})

test('a long erasure is asked once, tells its failure even once closed, and never goes back to a trace', async ({
  page,
  api
}) => {
  const dialog = page.getByRole('dialog')
  const confirm = dialog.getByRole('button', {name: 'Erase'})
  const answers: (() => void)[] = []
  await page.route('**/api/issues/3', async route => {
    if (route.request().method() === 'DELETE') await new Promise<void>(resolve => answers.push(resolve))
    await route.fallback()
  })
  await page.goto('/traces/8')
  await page.getByRole('main').locator('a[href*="/issues/3"]').first().click()
  await panel(page).getByRole('button', {name: 'Erase'}).click()
  api.failures['issues/3'] = 500
  await confirm.click()
  await expect(confirm).toHaveAttribute('aria-disabled', 'true')
  await confirm.click({force: true})
  await dialog.getByRole('button', {name: 'Cancel'}).click()
  await expect(dialog).toBeHidden()
  answers.pop()?.()
  await expect(dialog.getByRole('status')).toContainText('The storage does not answer.')
  expect(api.erased).toEqual(['issues/3'])

  delete api.failures['issues/3']
  const counted = api.asked.filter(path => path === 'traffic').length
  await confirm.click()
  await expect.poll(() => answers.length).toBe(1)
  answers.pop()?.()
  await expect(page).toHaveURL('/issues')
  await expect.poll(() => api.asked.filter(path => path === 'traffic').length).toBeGreaterThan(counted)
})

test('with a repository, an issue leads to its code and to the form of a new issue', async ({page, api}) => {
  const link = panel(page).getByRole('link', {name: 'Create a GitHub issue'})
  await page.goto('/issues/3?period=7d')
  await settled(page)
  await expect(link).toHaveCount(0)
  await expect(panel(page).locator('.stack a')).toHaveCount(0)

  const shop = {service: 'github', address: 'https://github.com/acme/shop', folder: ''}
  const application = {id: 1, name: 'Shop', todo: 5, received: true, repository: shop}
  const other = {...application, id: 2, name: 'Blog', repository: {...shop, address: 'https://github.com/acme/blog'}}
  api.answers['applications'] = [other, application]
  await page.goto('/issues/3?period=7d')
  await expect(panel(page).locator('.stack a')).toHaveAttribute(
    'href',
    'https://github.com/acme/shop/blob/v2/app/A.php#L1'
  )
  await panel(page).getByRole('button', {name: 'stack'}).click()
  // The code of a dependency is not in the repository.
  await expect(panel(page).locator('.stack a')).toHaveText(['app/A.php:1'])
  const form = new URL((await link.getAttribute('href')) ?? '')
  expect(form.origin + form.pathname).toBe('https://github.com/acme/shop/issues/new')
  expect(form.searchParams.get('title')).toBe('Refusal: balance')
  expect(form.searchParams.get('body')).toMatch(/#L1\nhttp:.*\/issues\/3\?period=7d$/)
  // So does the line that repeats a query.
  api.answers['issues/6'] = {issue: issues.repeated, occurrences: [], log: []}
  await page.goto('/issues/6')
  await expect(panel(page).locator('.stack a')).toHaveAttribute('href', `${shop.address}/blob/HEAD/app/Blog.php#L14`)

  // Bitbucket has no issues.
  const bitbucket = {...shop, service: 'bitbucket', address: 'https://bitbucket.org/acme/shop'}
  api.answers['applications'] = [{...application, repository: bitbucket}]
  await page.goto('/issues/3?period=7d')
  await expect(panel(page).locator('.stack a')).toHaveAttribute('href', `${bitbucket.address}/src/v2/app/A.php#lines-1`)
  await expect(link).toHaveCount(0)
})
