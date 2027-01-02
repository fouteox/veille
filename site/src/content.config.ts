import {i18nLoader} from '@astrojs/starlight/loaders'
import {docsSchema, i18nSchema} from '@astrojs/starlight/schema'
import {glob, type Loader} from 'astro/loaders'
import {defineCollection} from 'astro:content'
import {readFile, realpath} from 'node:fs/promises'
import {basename, relative} from 'node:path'
import {descriptions, titles} from './descriptions.ts'
import {repository} from './links.ts'

// Two links lead to the docs/ folder of the repository: docs/ in English, fr/docs/ to its French pages.
const files = glob({base: './src/content/docs', pattern: ['**/*.md', '!docs/fr/**']})

// These pages are written to be read on GitHub too: the title of a page is its first heading, not a front matter.
const documentation: Loader = {
  name: 'documentation',
  load: context =>
    files.load({
      ...context,
      parseData: async entry => {
        const file = await realpath(entry.filePath ?? '')
        const title = /^# (.+)$/m.exec(await readFile(file, 'utf8'))?.[1]
        const editUrl = `${repository}/edit/main/${relative('..', file)}`
        const language = entry.id.startsWith('fr/') ? 'fr' : 'en'
        const name = basename(file, '.md')
        const description = descriptions[name]?.[language]
        const found = titles[name]?.[language]
        const head =
          found === undefined
            ? []
            : [
                {tag: 'title', content: `${found} | Veille`},
                {tag: 'meta', attrs: {property: 'og:title', content: found}}
              ]
        return context.parseData({...entry, data: {...entry.data, title, description, head, editUrl}})
      }
    })
}

export const collections = {
  docs: defineCollection({loader: documentation, schema: docsSchema()}),
  i18n: defineCollection({loader: i18nLoader(), schema: i18nSchema()})
}
