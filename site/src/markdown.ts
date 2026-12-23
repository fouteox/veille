import {render} from 'pele'
import {defineMdastPlugin} from 'satteri'
import {repository} from './links.ts'

// What GitHub does by itself with the files of docs/.
export const githubMarkdown = defineMdastPlugin({
  name: 'github-markdown',
  // The page already shows its title.
  heading(node, context) {
    if (node.depth === 1) context.removeNode(node)
  },
  link(node, context) {
    const page = /^([\w-]+)\.md(#.*)?$/.exec(node.url)
    if (page) context.setField(node, 'url', `/docs/${page[1]}/${page[2] ?? ''}`)
    if (node.url.startsWith('../')) context.setField(node, 'url', `${repository}/blob/HEAD/${node.url.slice(3)}`)
  },
  // As tall as needed, so that its text can be read in the column of the page, on a phone too.
  code(node, context) {
    if (node.lang === 'mermaid') {
      context.replaceNode(node, {
        type: 'html',
        value: `<figure class="diagram">${render(node.value, {maxWidth: 632}).svg}</figure>`
      })
    }
  }
})
