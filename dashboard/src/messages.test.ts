import {globSync, readFileSync} from 'node:fs'
import {parse} from 'svelte/compiler'
import * as v from 'valibot'
import {expect, test} from 'vite-plus/test'
import en from '../messages/en.json' with {type: 'json'}
import fr from '../messages/fr.json' with {type: 'json'}

test('every message has its translation, and every translation its message', () => {
  expect(Object.keys(fr)).toEqual(Object.keys(en))
})

test('a line never starts with the punctuation of a French sentence', () => {
  expect(JSON.stringify(fr).match(/« | [:;!?»%]/g)).toBeNull()
})

/** The attributes that are shown or read aloud. The others are for the machine. */
const Silent = v.object({
  type: v.literal('Attribute'),
  name: v.pipe(
    v.string(),
    v.regex(/^(?!title$|alt$|placeholder$|label$|aria-(label|valuetext|description|roledescription)$)/)
  )
})
const Text = v.object({type: v.literal('Text'), data: v.string()})

test('no text is written in a component', () => {
  const written: string[] = []
  for (const file of globSync('src/**/*.svelte'))
    // Goes through the whole tree of the component, without the attributes left out.
    JSON.stringify(parse(readFileSync(file, 'utf8'), {modern: true}).fragment, (_, node: unknown) => {
      if (v.is(Silent, node)) return undefined
      // The name of the product is the same in every language.
      if (v.is(Text, node) && /\p{L}/u.test(node.data.replace('Veille', ''))) written.push(`${file}: ${node.data}`)
      return node
    })
  expect(written).toEqual([])
})
