import {fallback, parse} from 'valibot'
import {read} from '#lib/api/client.ts'
import {IssueState, Issues} from '#lib/api/schemas.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async event => {
  event.depends('app:issues')
  const state = parse(fallback(IssueState, 'todo'), event.url.searchParams.get('state'))
  const readAt = performance.now()
  return {state, readAt, issues: await read(event, Issues, 'issues', {state})}
}
