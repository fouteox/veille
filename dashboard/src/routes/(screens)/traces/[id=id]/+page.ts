import {read} from '#lib/api/client.ts'
import {Trace} from '#lib/api/schemas.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async event => ({
  events: await read(event, Trace, `traces/${event.params.id}`)
})
