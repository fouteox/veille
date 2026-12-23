import {expect, test} from '@playwright/test'
import {execFileSync} from 'node:child_process'
import {existsSync, readdirSync, readFileSync} from 'node:fs'

const pages = (folder: string): string[] => readdirSync(folder).filter(file => file.endsWith('.md'))

// The documentation can be that of a release without any French page.
if (existsSync('../docs/fr')) {
  test('each English page has its French one', () => {
    expect(pages('../docs/fr')).toEqual(pages('../docs'))
  })

  // Git names the content of a file: the French page keeps the name of the English text that it translates.
  for (const file of pages('../docs/fr')) {
    test(`docs/fr/${file} translates the present docs/${file}`, () => {
      const current = execFileSync('git', ['hash-object', `../docs/${file}`], {encoding: 'utf8'}).trim()
      const [comment = ''] = readFileSync(`../docs/fr/${file}`, 'utf8').split('\n', 1)
      const translated = /git blob (\w+)/.exec(comment)?.[1]
      expect(
        comment,
        `docs/${file} has changed. See what to translate with "git diff ${translated} ${current}" once it is committed.`
      ).toBe(`<!-- Translated from docs/${file}, git blob ${current} -->`)
    })
  }
}
