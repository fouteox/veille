import Activity from '@lucide/svelte/icons/activity'
import ArrowUpRight from '@lucide/svelte/icons/arrow-up-right'
import Database from '@lucide/svelte/icons/database'
import Layers from '@lucide/svelte/icons/layers'
import ScrollText from '@lucide/svelte/icons/scroll-text'
import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal'
import SquareCheckBig from '@lucide/svelte/icons/square-check-big'
import type {Component} from 'svelte'
import {pathOf} from '#lib/links.ts'
import {m} from '#lib/paraglide/messages.js'

/** An entry of the menu. */
interface Section {
  path: string
  title: () => string
  /** The title that fits in the menu of a phone. */
  short?: () => string
  icon: Component
  /** The screens this entry gathers, when there are several. */
  views?: {path: string; title: () => string}[]
  /** Another path that belongs here, opened from the list of this one. */
  details?: string
}

export const sections: Section[] = [
  {
    path: '/issues',
    title: m.issues_title,
    icon: SquareCheckBig,
    views: [
      {path: '/issues', title: m.issues_all},
      {path: '/exceptions', title: m.exceptions_title},
      {path: '/n-plus-one', title: m.repeats_title}
    ]
  },
  {
    path: '/routes',
    title: m.routes_title,
    icon: SlidersHorizontal,
    views: [
      {path: '/routes', title: m.routes_heading},
      {path: '/slow-requests', title: m.slow_title}
    ]
  },
  {path: '/jobs', title: m.jobs_title, short: m.jobs_short, icon: Layers, details: '/runs'},
  {path: '/queries', title: m.queries_title, icon: Database},
  {path: '/outgoing-requests', title: m.outgoing_title, short: m.outgoing_short, icon: ArrowUpRight},
  {path: '/log', title: m.logs_title, icon: ScrollText},
  {path: '/live', title: m.live_title, short: m.live_short, icon: Activity}
]

/** The entry of the menu that leads to an address. */
export function sectionOf(address: string): Section | undefined {
  const top = `/${pathOf(address).split(/[/?]/, 2)[1]}`
  return sections.find(({path, views, details}) =>
    [path, details, ...(views ?? []).map(view => view.path)].includes(top)
  )
}
