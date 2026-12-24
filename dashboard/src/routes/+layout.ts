import {read} from '#lib/api/client.ts'
import {Applications, Traffic, type Application} from '#lib/api/schemas.ts'
import type {LayoutLoad} from './$types'

// The server only sends files: the page is built in the browser.
export const ssr = false

let applicationsRead: Application[] = []

export const load: LayoutLoad = async event => {
  event.depends('app:traffic')
  const trafficReadAt = performance.now()
  const [traffic, applications] = await Promise.all([
    read(event, Traffic, 'traffic').catch(() => null),
    read(event, Applications, 'applications').catch(() => null)
  ])
  // The choice of an application does not go away with one failed reading.
  if (applications) applicationsRead = applications
  return {trafficReadAt, traffic, applications: applicationsRead}
}
