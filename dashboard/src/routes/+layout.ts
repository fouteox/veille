import {read} from '#lib/api/client.ts'
import {Traffic} from '#lib/api/schemas.ts'
import type {LayoutLoad} from './$types'

// The server only sends files: the page is built in the browser.
export const ssr = false

export const load: LayoutLoad = async ({fetch, depends}) => {
  depends('app:traffic')
  const trafficReadAt = performance.now()
  return {trafficReadAt, traffic: await read(fetch, Traffic, 'traffic').catch(() => null)}
}
