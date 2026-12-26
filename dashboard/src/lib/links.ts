import {fallback, parse, pipe, regex, string} from 'valibot'
import {Id} from './api/schemas.ts'
import {DEFAULT_PERIOD, type Period} from './period.ts'

type Search = {period?: Period} & {[name in 'app' | 'key' | 'level' | 'order' | 'q' | 'state']?: string}
type Asked = {searchParams: Pick<URLSearchParams, 'get'>}

/** Where the dashboard is served: "/", or the folder of the demo. */
export const ROOT = import.meta.env.BASE_URL

/** An address without the folder where the dashboard is served. */
export const pathOf = (whole: string): string => `/${whole.slice(ROOT.length)}`

/** The application of an address that names none. */
export const FIRST_APP = '1'
const App = fallback(pipe(string(), regex(/^[1-9]\d{0,9}$/)), FIRST_APP)

/** The number of the application on the screen. */
export const appOf = (url: Asked): string => parse(App, url.searchParams.get('app'))

/** What an address does not say. */
const defaults = new Map([
  ['app', FIRST_APP],
  ['period', DEFAULT_PERIOD]
])

/** An address with only the parameters that say something. `from`: the parameters to start with. */
function address(path: string, changes: Search, from: string = ''): string {
  const search = new URLSearchParams(from)
  for (const [name, value] of Object.entries(changes))
    if (value === '' || value === defaults.get(name)) search.delete(name)
    else search.set(name, value)
  return search.size ? `${path}?${search}` : path
}

/** Another screen, about the same application unless the changes say otherwise. */
export const link = (url: Asked, path: string, changes: Search = {}): string =>
  address(ROOT + path.slice(1), {app: appOf(url), ...changes})

/** The same screen, with another period, order, line, state or search. */
export const change = (url: Pick<URL, 'pathname' | 'search'>, changes: Search): string =>
  address(url.pathname, changes, url.search)

/** The line of the list whose chart is asked for. Empty: the whole list. */
export const keyOf = (url: Asked): string => parse(fallback(Id, ''), url.searchParams.get('key'))
