import {docsLoader} from '@astrojs/starlight/loaders'
import {docsSchema} from '@astrojs/starlight/schema'
import type {Loader} from 'astro/loaders'
import {defineCollection} from 'astro:content'
import {readFile} from 'node:fs/promises'
import {basename} from 'node:path'
import {repository} from './links.ts'

const files = docsLoader()

// src/content/docs/docs is a link to the docs/ folder of the repository, written to be read on GitHub too: the title of a
// page is its first heading, not a front matter.
const documentation: Loader = {
  name: 'documentation',
  load: context =>
    files.load({
      ...context,
      parseData: async entry => {
        const file = entry.filePath ?? ''
        const title = /^# (.+)$/m.exec(await readFile(file, 'utf8'))?.[1]
        const editUrl = `${repository}/edit/main/docs/${basename(file)}`
        return context.parseData({...entry, data: {...entry.data, title, editUrl}})
      }
    })
}

export const collections = {docs: defineCollection({loader: documentation, schema: docsSchema()})}
