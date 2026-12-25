import {readFileSync, readdirSync} from 'node:fs'
import type {Page} from '@playwright/test'
import {expect, settled, test} from './fixtures.ts'

// The contrasts axe does not measure: borders, focus, charts. Each color of the style says here where it serves.

// WCAG 2.2 AA: 4.5 for a text (1.4.3), 3 for what marks out a control or carries a number (1.4.11).
// The main text aims at AAA.
const READING = 7
const TEXT = 4.5
const SHAPE = 3
const pairs: [front: string, back: string, least: number][] = [
  ...['page', 'menu', 'soft', 'selected'].flatMap((back): [string, string, number][] => [
    ['text', back, READING],
    ['muted', back, TEXT]
  ]),
  // A chosen tab swaps the text and the background.
  ['page', 'text', READING],
  ['danger', 'page', TEXT],
  ['danger', 'soft', TEXT],
  ['danger', 'selected', TEXT],
  ['text', 'warning-soft', READING],
  ['muted', 'warning-soft', TEXT],
  ['warning', 'page', TEXT],
  ['warning', 'soft', TEXT],
  ['warning', 'warning-soft', TEXT],
  ['field', 'page', SHAPE],
  ['field', 'menu', SHAPE],
  ['bars', 'page', SHAPE],
  ['bars', 'soft', SHAPE],
  ['bars', 'selected', SHAPE],
  ['call', 'page', SHAPE],
  ['call', 'soft', SHAPE]
]
// Nothing is lost when they are not seen: a line between two rows, and the light of the lamp, whose level is read from
// its rays and its word.
const decorative = ['line', 'lamp']

type Color = [red: number, green: number, blue: number]

const channel = (value: number) => {
  const share = value / 255
  return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4
}
const luminance = ([red, green, blue]: Color) =>
  0.2126 * channel(red) + 0.7152 * channel(green) + 0.0722 * channel(blue)
function contrast(one: Color, other: Color): number {
  const [dark = 0, light = 0] = [luminance(one), luminance(other)].toSorted((a, b) => a - b)
  return (light + 0.05) / (dark + 0.05)
}
function rgb(text: string): Color {
  const [red = NaN, green = NaN, blue = NaN] = (text.match(/[\d.]+/g) ?? []).map(Number)
  return [red, green, blue]
}

const src = new URL('../src/', import.meta.url)
const style = readFileSync(new URL('app.css', src), 'utf8')
const palette = /:root \{\s*color-scheme[^}]*\}/.exec(style)?.[0] ?? ''
const names = [...palette.matchAll(/--([\w-]+):/g)].map(([, name = '']) => name)

const computed = (page: Page, selector: string, property: string, pseudo = '') =>
  page
    .locator(selector)
    .first()
    .evaluate((node, [name = '', part]) => getComputedStyle(node, part).getPropertyValue(name), [property, pseudo])

test('every color says where it serves, and none is written elsewhere', () => {
  expect(contrast([0, 0, 0], [255, 255, 255])).toBeCloseTo(21)
  expect([...names].toSorted()).toEqual(
    [...new Set([...pairs.flatMap(([front, back]) => [front, back]), ...decorative])].toSorted()
  )
  const files = readdirSync(src, {recursive: true, encoding: 'utf8'}).filter(name => /\.(svelte|css|html)$/.test(name))
  for (const name of files) {
    const source = readFileSync(new URL(encodeURI(name), src), 'utf8').replace(palette, '')
    const stray = source.match(/(?<![\w&])#[0-9a-f]{3,8}\b(?=[;",)\s])|\b(?:rgb|hsl|oklch|light-dark|color-mix)\(/g)
    expect(stray, name).toBeNull()
  }
})

for (const colorScheme of ['light', 'dark'] as const)
  test(`contrasts in ${colorScheme}`, async ({page}) => {
    await page.emulateMedia({colorScheme, reducedMotion: 'reduce'})
    await page.goto('/issues')
    await settled(page)
    const colors = new Map(
      await page.evaluate(
        list =>
          list.map((name): [string, string] => {
            const probe = document.body.appendChild(document.createElement('i'))
            probe.style.color = `var(--${name})`
            const {color} = getComputedStyle(probe)
            probe.remove()
            return [name, color]
          }),
        names
      )
    )
    const color = (name: string) => rgb(colors.get(name) ?? '')
    for (const [front, back, least] of pairs)
      expect(contrast(color(front), color(back)), `${front} on ${back}`).toBeGreaterThanOrEqual(least)

    // The right colors in the right places.
    expect(rgb(await computed(page, 'input', 'border-top-color'))).toEqual(color('field'))
    expect(rgb(await computed(page, 'input', 'color', '::placeholder'))).toEqual(color('muted'))
    expect(await computed(page, 'input', 'opacity', '::placeholder')).toBe('1')

    // At the keyboard, a line of two pixels in the color of the text.
    for (const selector of [
      'nav a',
      '.actions button',
      'input',
      '.brand button',
      '.tabs a',
      '.tabs [aria-current]',
      '.lamp'
    ]) {
      // The browser only shows the focus after a key.
      await page.keyboard.press('Shift')
      await page.locator(selector).first().focus()
      expect(await computed(page, selector, 'outline-style'), selector).toBe('solid')
      expect(await computed(page, selector, 'outline-width'), selector).toBe('2px')
      expect(await computed(page, selector, 'outline-color'), selector).toBe(await computed(page, selector, 'color'))
    }

    // During a refresh, the text fades without becoming unreadable.
    await page.route('**/api/issues?*', () => undefined)
    await page.getByRole('button', {name: 'Refresh'}).click()
    await expect(page.locator('.busy')).toHaveCSS('opacity', '0.8')
    for (const front of ['text', 'muted', 'danger', 'warning']) {
      const faded = color(front).map((value, index) => 0.8 * value + 0.2 * (color('page')[index] ?? NaN))
      expect(contrast(rgb(faded.join(' ')), color('page')), front).toBeGreaterThanOrEqual(TEXT)
    }

    // The errors of a chart are red, and those of a list.
    await page.goto('/routes')
    await settled(page)
    expect(rgb(await computed(page, 'td.red', 'color'))).toEqual(color('danger'))
    expect(rgb(await computed(page, '.chart .failed', 'fill'))).toEqual(color('danger'))
    expect(rgb(await computed(page, '.chart text', 'fill'))).toEqual(color('muted'))
  })
