import {fallback, parse} from 'valibot'
import {Id} from './api/schemas.ts'
import {DEFAULT_PERIOD, type Period} from './period.ts'

type Search = {period?: Period} & {[name in 'key' | 'order' | 'state']?: string}

/** The address of a screen, with only the parameters that say something. `from`: the parameters to start with. */
export function link(path: string, changes: Search, from: string = ''): string {
  const search = new URLSearchParams(from)
  for (const [name, value] of Object.entries(changes))
    if (value === '' || value === DEFAULT_PERIOD) search.delete(name)
    else search.set(name, value)
  return search.size ? `${path}?${search}` : path
}

/** The same screen, with another period, order, line or state. */
export const change = (url: Pick<URL, 'pathname' | 'search'>, changes: Search): string =>
  link(url.pathname, changes, url.search)

/** The line of the list whose chart is asked for. Empty: the whole list. */
export const keyOf = (url: {searchParams: Pick<URLSearchParams, 'get'>}): string =>
  parse(fallback(Id, ''), url.searchParams.get('key'))
