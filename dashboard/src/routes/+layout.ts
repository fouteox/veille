import {read} from '#lib/api/client.ts'
import {Applications, Traffic} from '#lib/api/schemas.ts'
import type {LayoutLoad} from './$types'

// The server only sends files: the page is built in the browser.
export const ssr = false

export const load: LayoutLoad = async event => {
  event.depends('app:traffic')
  const trafficReadAt = performance.now()
  const [traffic, applications] = await Promise.all([
    read(event, Traffic, 'traffic').catch(() => null),
    // Without them, there is no choice to offer.
    read(event, Applications, 'applications').catch(() => [])
  ])
  return {trafficReadAt, traffic, applications}
}
