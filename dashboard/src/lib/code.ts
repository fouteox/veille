import type {Application, Repository} from './api/schemas.ts'
import {placeOf} from './stack.ts'

/** The links of an application to its code. An empty one leads nowhere. */
export interface CodeLinks {
  /** The line of a stack, as it was in this version of the application. */
  lineOf: (line: string) => string
  /** Undefined when the service has no issues. */
  issues: Issues | undefined
}

export interface Issues {
  service: string
  /** The form of a new issue. */
  form: (title: string, body: string) => string
  /** The longest address that the service accepts. */
  longest: number
}

/** Its addresses start after that of the repository. */
interface Format {
  /** A file. `release`: a commit, a tag or a branch, else the default branch. Empty when the service cannot open it. */
  file: (path: string, release: string) => string
  /** What comes before the number of a line. */
  line: string
  issues?: Issues
}

/** In an address, these would leave the folder, and even the repository. */
const DOTS = /(^|\/)\.\.?(\/|$)/

const encoded = (path: string) => path.split('/').map(encodeURIComponent).join('/')

/** The parameters of an address. GitLab writes `*` in its longer form: its cost has to be known. */
export const query = (fields: Record<string, string>): string =>
  new URLSearchParams(fields).toString().replaceAll('*', '%2A')

// GitHub refuses an address of more than 8 KB, and a sign-in on the way makes it longer. GitLab repeats the address in a
// redirect, for which its own web server keeps 4 KB.
const formats: Record<Repository['service'], Format> = {
  github: {
    file: (path, release) => `/blob/${encoded(release || 'HEAD')}/${path}`,
    line: '#L',
    issues: {
      service: 'GitHub',
      form: (title, body) => `/issues/new?${query({title, body})}`,
      longest: 6000
    }
  },
  gitlab: {
    file: (path, release) => `/-/blob/${encoded(release || 'HEAD')}/${path}`,
    line: '#L',
    issues: {
      service: 'GitLab',
      // GitLab reads a title as it reads a text: outside of a code span, an `@name` sent by the application calls someone.
      form: (title, body) =>
        `/-/issues/new?${query({'issue[title]': `\`${title.replaceAll('`', "'")}\``, 'issue[description]': body})}`,
      longest: 3000
    }
  },
  // Bitbucket removed its issues in August 2026.
  bitbucket: {
    // It has no page for a tag or a branch with a `/`, encoded or not.
    file: (path, release) => (release.includes('/') ? '' : `/src/${encodeURIComponent(release || 'HEAD')}/${path}`),
    line: '#lines-'
  },
  bitbucket_data_center: {
    file: (path, release) => `/browse/${path}${release && `?at=${encodeURIComponent(release)}`}`,
    line: '#'
  }
}

export function codeLinks({service, address, folder}: Repository, release: string): CodeLinks {
  const {file, line: anchor, issues} = formats[service]
  return {
    lineOf(line) {
      const place = placeOf(line)
      if (!place || DOTS.test(place.path) || DOTS.test(release)) return ''
      // The folder comes from an address: it is already encoded.
      const path = [folder, encoded(place.path)].filter(Boolean).join('/')
      const page = file(path, release)
      return page && address + page + (place.line && anchor + place.line)
    },
    issues: issues && {...issues, form: (title, body) => address + issues.form(title, body)}
  }
}

/** The links of the application on the screen, when its package says where its code is. */
export function codeOf(applications: Application[], app: string, release: string): CodeLinks | undefined {
  const repository = applications.find(({id}) => String(id) === app)?.repository
  return repository ? codeLinks(repository, release) : undefined
}
