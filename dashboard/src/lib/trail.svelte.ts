import {FIRST_APP, ROOT, appOf, link} from './links.ts'
import {DEFAULT_PERIOD, periodOf, type Period} from './period.ts'

/** Where the reader comes from: a trace goes back to the last screen, an issue to the last list of issues. */
class Trail {
  app = $state(FIRST_APP)
  screen = $state(`${ROOT}issues`)
  issues = $state(`${ROOT}issues`)
  /** An issue has its own period: the menu keeps the one chosen before it. */
  period = $state<Period>(DEFAULT_PERIOD)

  /** Remembers the screen just opened. */
  visit(route: string | null, url: URL): void {
    if (route === null) return
    // Nothing goes back to another application.
    const app = appOf(url)
    if (app !== this.app) {
      this.app = app
      this.screen = this.issues = link(url, '/issues')
    }
    if (route.includes('/traces/')) return
    this.screen = url.pathname + url.search
    if (route.endsWith('/issues')) this.issues = this.screen
    if (!route.includes('/issues/')) this.period = periodOf(url)
  }
}

export const trail = new Trail()
