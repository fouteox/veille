import {m} from '#lib/paraglide/messages.js'
import type {Chart, Issue, IssueState, Occurrence} from './api/schemas.ts'
import {instant} from './chart.ts'
import {SEPARATOR, origin, outcome, spent} from './entries.ts'
import {users} from './format.ts'
import {reason, summary, title, typeName} from './issues.ts'
import {USERS_LIMIT} from './limits.ts'
import {stepName, type Period} from './period.ts'

/** Steps of the chart quoted at most: enough to see whether the issue speeds up. */
const STEPS = 12

const states: Record<IssueState, () => string> = {
  todo: m.report_todo,
  resolved: m.report_resolved,
  ignored: m.report_ignored
}

/** A code block. Without it, a ticket would read `*`, `_` or `<` as formatting. */
function quoted(code: string): string {
  const longest = Math.max(2, ...(code.match(/`+/g) ?? []).map(run => run.length))
  const fence = '`'.repeat(longest + 1)
  return [fence, code, fence].join('\n')
}

const seen = (at: string, release: string) => {
  const date = m.date_full({at})
  return release ? m.report_seen_in_release({date, release}) : date
}

interface Report {
  issue: Issue
  occurrences: Occurrence[]
  chart: Chart | null
  period: Period
  /** The address of the issue. */
  address: string
}

/**
 * An issue as plain text, for a colleague, a ticket or an assistant. Nothing that is not already on the screen:
 * the values are masked in the same way.
 */
export function report({issue, occurrences, chart, period, address}: Report): string {
  const steps = (chart?.points ?? [])
    .slice(-STEPS)
    .map(([at, count]) => m.report_step({date: m.date_minute({at: instant(at)}), count}))
  const latest = occurrences.map(occurrence =>
    [
      m.date_second({at: occurrence.occurred_at}),
      occurrence.label,
      outcome(occurrence),
      spent(occurrence),
      occurrence.message === issue.message ? '' : occurrence.message,
      ...origin(occurrence)
    ]
      .filter(Boolean)
      .join(SEPARATOR)
  )
  const facts = [
    typeName(issue),
    m.times({count: issue.hits}),
    issue.users ? users(issue.users, USERS_LIMIT) : '',
    issue.state === 'todo' && issue.reopened ? m.report_came_back() : states[issue.state]()
  ]
  const parts = [
    // An exception says what happened, the reason why this entry is an issue.
    [title(issue), summary(issue), issue.exception_class && reason(issue)],
    [
      facts.filter(Boolean).join(', '),
      m.report_first({date: seen(issue.first_seen, issue.first_release)}),
      m.report_last({date: seen(issue.last_seen, issue.last_release), label: issue.label})
    ],
    issue.query ? [m.report_query(), quoted(issue.query)] : [],
    // The stack of the last occurrence explains neither a slow route nor an N+1.
    issue.exception_class ? [m.report_stack(), quoted(issue.stack)] : [],
    steps.length ? [m.report_steps({step: stepName[period]()}), ...steps] : [],
    latest.length ? [m.report_latest(), ...latest] : [],
    [address]
  ]
  return parts
    .map(lines => lines.filter(Boolean).join('\n'))
    .filter(Boolean)
    .join('\n\n')
}
