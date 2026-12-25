import {FIRST_APP, ROOT, appOf, link} from './links.ts'
import {DEFAULT_PERIOD, periodOf, type Period} from './period.ts'

const pathOf = (address: string) => address.split('?', 1).join('')

/** The screens that led here: a list, then the issues and the traces, which lead to one another. */
class Trail {
  app = $state(FIRST_APP)
  steps = $state.raw<string[]>([])
  /** An issue has its own period: the menu keeps the one chosen before it. */
  period = $state<Period>(DEFAULT_PERIOD)

  /** Where an issue or a trace goes back. */
  back = $derived(this.steps.at(-2) ?? link({searchParams: new URLSearchParams({app: this.app})}, '/issues'))
  /** A trace belongs to the screen it was opened from. */
  screen = $derived(this.steps.findLast(step => !step.startsWith(`${ROOT}traces/`)) ?? `${ROOT}issues`)

  /** Remembers the screen just opened. */
  visit(route: string | null, url: URL): void {
    if (route === null) return
    const app = appOf(url)
    const isList = !route.endsWith('/[id=id]')
    // Nothing goes back to another application.
    if (isList || app !== this.app) this.steps = []
    this.app = app
    if (isList) this.period = periodOf(url)
    // Seen again, even with another period, a screen forgets what followed it: "Back" never goes round in circles.
    const seen = this.steps.findIndex(step => pathOf(step) === url.pathname)
    this.steps = [...this.steps.slice(0, seen < 0 ? undefined : seen), url.pathname + url.search]
  }
}

export const trail = new Trail()
