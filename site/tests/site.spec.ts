import {AxeBuilder} from '@axe-core/playwright'
import {expect, test} from '@playwright/test'
import {existsSync, readdirSync} from 'node:fs'
import {demo} from '../src/links.ts'

const english = {
  home: '/',
  docs: '/docs/',
  menu: 'Main',
  search: 'Search',
  found: / results? for /,
  headings: {installation: 'Installation', configuration: 'Configuration'},
  levels: {busy: 'Busy', exceptional: 'Exceptional'}
}
const french: typeof english = {
  home: '/fr/',
  docs: '/fr/docs/',
  menu: 'principale',
  search: 'Rechercher',
  found: / résultats? pour /,
  headings: {installation: 'Installation', configuration: 'Configuration'},
  levels: {busy: 'Fort', exceptional: 'Exceptionnel'}
}
const languages = {en: english, fr: french}

const guides = readdirSync('../docs')
  .filter(file => file.endsWith('.md'))
  .map(file => `${file.replace('.md', '')}/`)
const documentation = (docs: string): string[] => guides.map(guide => docs + guide)
const pages = [
  '/404.html',
  '/fr/404/',
  ...Object.values(languages).flatMap(({home, docs}) => [home, ...documentation(docs)])
]
for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`${colorScheme} theme`, () => {
    test.use({colorScheme})
    for (const page of pages) {
      test(`everyone can read ${page}`, async ({page: browser}) => {
        await browser.goto(page)
        await expect(browser.locator('html')).toHaveAttribute('data-theme', colorScheme)
        const {violations} = await new AxeBuilder({page: browser}).analyze()
        expect(violations).toEqual([])
      })
    }
  })
}

for (const page of pages) {
  test(`${page} fits on a phone, and asks nothing of another site`, async ({page: browser, baseURL}) => {
    const elsewhere: string[] = []
    browser.on('request', request => {
      if (!request.url().startsWith(baseURL ?? '')) elsewhere.push(request.url())
    })
    await browser.setViewportSize({width: 360, height: 740})
    await browser.goto(page, {waitUntil: 'networkidle'})
    expect(await browser.evaluate(() => document.documentElement.scrollWidth)).toBe(360)
    expect(elsewhere).toEqual([])
  })
}

for (const [language, {home, docs, menu, search, found, headings, levels}] of Object.entries(languages)) {
  test.describe(`in ${language}`, () => {
    test('each page of the documentation is in the menu, under its own title', async ({page}) => {
      await page.goto(`${docs}installation/`)
      await expect(page.locator('html')).toHaveAttribute('lang', language)
      const links = await page.getByRole('navigation', {name: menu}).getByRole('link').all()
      const targets = await Promise.all(links.map(link => link.getAttribute('href')))
      expect(new Set(targets)).toEqual(new Set(documentation(docs)))
      await expect(page.getByRole('heading', {level: 1})).toHaveText(headings.installation)
    })

    test('the search finds a setting, in the language of the page', async ({page}) => {
      await page.goto(home)
      await page.getByRole('button', {name: search}).click()
      await page.getByRole('textbox', {name: search}).fill('VEILLE_RETENTION_DAYS')
      await expect(page.getByText(found)).toBeVisible()
      const setting = page.getByRole('link', {name: headings.configuration}).first()
      await expect(setting).toHaveAttribute('href', new RegExp(`^${docs}configuration/`))
    })

    test('the home page gives the command of each framework, next to its guide', async ({page}) => {
      await page.goto(home)
      const frameworks = page.locator('.hero li')
      await expect(frameworks).toHaveText([/composer require/, /go get/, /cargo add/, /composer require/])
      const guide = frameworks.getByRole('link')
      const targets = await guide.evaluateAll(links => links.map(link => link.getAttribute('href')))
      expect(targets).toEqual(['laravel/', 'laravel-go/', 'laravel-rust/', 'symfony/'].map(name => docs + name))
      // The guide says the same one.
      const commands = await frameworks.locator('code').allInnerTexts()
      for (const [index, target] of targets.entries()) {
        await page.goto(target ?? '')
        await expect(page.getByText(commands[index]?.trim() ?? '', {exact: true}).first()).toBeVisible()
      }
    })

    test('a visitor lights the lamp with the keyboard', async ({page}) => {
      await page.goto(home)
      const busy = page.getByRole('radio', {name: levels.busy})
      await expect(busy).toBeChecked()
      await busy.focus()
      await page.keyboard.press('ArrowRight')
      await expect(page.getByRole('radio', {name: levels.exceptional})).toBeChecked()
    })

    test('the screens follow the colors of the system', async ({page}) => {
      await page.goto(home)
      const screen = page.locator('.home').getByRole('img').first()
      await screen.scrollIntoViewIfNeeded()
      for (const colorScheme of ['light', 'dark'] as const) {
        await page.emulateMedia({colorScheme})
        await expect(page.locator('html')).toHaveAttribute('data-theme', colorScheme)
        const shown = () => screen.evaluate((image: HTMLImageElement) => image.currentSrc)
        await expect.poll(shown).toContain(`issues-${colorScheme}`)
      }
    })

    test('a page of the documentation keeps its diagram, its links and its source', async ({page}) => {
      // The address without a page leads to the first one.
      await page.goto(docs)
      await expect(page).toHaveURL(`${docs}installation/`)
      await page.goto(`${docs}architecture/`)
      await expect(page.locator('.diagram').getByText('SQLite').first()).toBeVisible()
      await page.goto(`${docs}alerts/`)
      // The build only checks the titles that the links still name.
      await expect(page.getByRole('main').locator(`a[href^="${docs}configuration/#"]`).first()).toBeVisible()
      const source = await page.locator('footer a[href*="/edit/main/"]').getAttribute('href')
      expect(existsSync(`..${source?.split('/edit/main')[1]}`), source ?? '').toBe(true)
    })

    // The build checks the links of the documentation only, and image.spec.ts opens the demo.
    test('the links of the home page lead to a page of its language', async ({page, request}) => {
      await page.goto(home)
      const links = await page.locator('.home a, .hero a, header a, footer a').all()
      const targets = await Promise.all(links.map(async link => (await link.getAttribute('href')) ?? ''))
      const opened = `${demo}?lang=${language}`
      expect(targets).toContain(opened)
      const internal = targets.filter(target => target.startsWith('/') && target !== opened)
      expect(internal.length).toBeGreaterThan(10)
      for (const target of internal) {
        const [address = '', anchor = ''] = target.split('#')
        expect(address.startsWith(docs) || address === home, target).toBe(true)
        const answer = await request.get(address)
        expect(answer.status(), address).toBe(200)
        expect(await answer.text()).toContain(anchor && `id="${anchor}"`)
      }
    })
  })
}

test('the search finds a word that French writes after an apostrophe', async ({page}) => {
  await page.goto(french.home)
  await page.getByRole('button', {name: french.search}).click()
  await page.getByRole('textbox', {name: french.search}).fill('échantillonnage')
  await expect(page.getByRole('dialog').getByRole('link', {name: 'Limites connues'}).first()).toBeVisible()
})

test('a shared link shows the issues in the language of its page', async ({page, request, baseURL}) => {
  const images = []
  for (const {home} of Object.values(languages)) {
    await page.goto(home)
    const image = (await page.locator('meta[property="og:image"]').getAttribute('content')) ?? ''
    expect((await request.get(new URL(new URL(image).pathname, baseURL).href)).status()).toBe(200)
    images.push(image)
  }
  expect(new Set(images).size).toBe(images.length)
})

for (const width of [360, 1280]) {
  test(`what each setting does can be read without scrolling its table, ${width} px wide`, async ({page}) => {
    await page.setViewportSize({width, height: 740})
    await page.goto('/docs/configuration/')
    const cut = await page
      .getByRole('table')
      .evaluateAll(tables => tables.filter(e => e.scrollWidth > e.clientWidth).length)
    expect(cut).toBe(0)
  })
}

test('the search finds N+1, whose sign it would drop by itself', async ({page}) => {
  await page.goto('/')
  await page.getByRole('button', {name: 'Search'}).click()
  await page.getByRole('textbox', {name: 'Search'}).fill('N+1')
  await expect(page.getByRole('dialog').getByRole('link', {name: 'Alerts'}).first()).toBeVisible()
})

test('a phone can change the language from the home page', async ({page}) => {
  await page.setViewportSize({width: 360, height: 740})
  await page.goto('/')
  const screen = page.locator('.home').getByRole('img').first()
  const before = await screen.getAttribute('src')
  await page.getByRole('combobox', {name: 'Select language'}).selectOption('Français')
  await expect(page).toHaveURL('/fr/')
  await expect(screen).not.toHaveAttribute('src', before ?? '')
})

test('a visitor changes the language and stays on the same page', async ({page}) => {
  await page.goto('/docs/alerts/')
  await page.getByRole('combobox', {name: 'Select language'}).selectOption('Français')
  await expect(page).toHaveURL('/fr/docs/alerts/')
  await expect(page.getByRole('heading', {level: 1})).toHaveText('Alertes')
})
