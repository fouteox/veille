import {placeOf} from './stack.ts'

/** The links of an application to its code. An empty one leads nowhere. */
export interface CodeLinks {
  /** The line of a stack, as it was in this version of the application. */
  lineOf: (line: string) => string
  /** The form of a new issue. */
  newIssue: (content: {title: string; body: string}) => string
}

/** In an address, these would leave the folder, and even the repository. */
const DOTS = /(^|\/)\.\.?(\/|$)/

const encoded = (path: string) => path.split('/').map(encodeURIComponent).join('/')

/**
 * The server gives the address of a repository, then the folder of the application when it is not at the root:
 * `https://github.com/acme/shop/apps/api`. `release`: a commit, a tag or a branch, else the default branch.
 */
export function codeLinks(repository: string, release: string): CodeLinks {
  const [scheme, , host, owner, name, ...folder] = repository.split('/')
  const root = [scheme, '', host, owner, name].join('/')
  return {
    lineOf(line) {
      const place = placeOf(line)
      if (!place || DOTS.test(place.path) || DOTS.test(release)) return ''
      const file = [root, 'blob', encoded(release || 'HEAD'), ...folder, encoded(place.path)].join('/')
      return place.line ? `${file}#L${place.line}` : file
    },
    newIssue: content => `${root}/issues/new?${new URLSearchParams(content)}`
  }
}
