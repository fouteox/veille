import {m} from '#lib/paraglide/messages.js'
import type {Issue, IssueState, ListedIssue} from './api/schemas.ts'
import {statuses} from '../../../protocol/v1.json' with {type: 'json'}
import {SEPARATOR} from './entries.ts'
import {nameAndRest} from './errors.ts'
import {duration} from './format.ts'
import {firstCall} from './stack.ts'

/** What each state is called in the list, and what the list says when it is empty. */
export const states: Record<IssueState, {title: () => string; empty: () => string}> = {
  todo: {title: m.issues_todo, empty: m.issues_none_todo},
  resolved: {title: m.issues_resolved, empty: m.issues_none_resolved},
  ignored: {title: m.issues_ignored, empty: m.issues_none_ignored}
}

const types: Record<Issue['type'], () => string> = {
  exception: m.type_exception,
  failure: m.type_failure,
  slow_request: m.type_slow_request,
  n_plus_one: m.type_n_plus_one,
  missed_task: m.type_missed_task
}

/** The agent calls `Log::error` what the application logged without an exception. */
export const typeName = ({type, exception_class}: Pick<Issue, 'type' | 'exception_class'>): string =>
  type === 'exception' && exception_class.startsWith('Log::') ? m.type_logged() : types[type]()

/** Only slows things down. An exception that happened in the same request does not explain it. */
export const isSlowdown = ({type}: Pick<Issue, 'type'>): boolean => type === 'slow_request' || type === 'n_plus_one'

/** The name of an issue: that of its error, else the route, job or task at fault. */
export function title(issue: Pick<Issue, 'type' | 'exception_class' | 'message' | 'label'>): string {
  if (issue.exception_class) return nameAndRest(issue)[0]
  return issue.type === 'n_plus_one' ? m.issue_n_plus_one_in({label: issue.label}) : issue.label
}

type Facts = Pick<
  Issue,
  | 'type'
  | 'entry_kind'
  | 'status'
  | 'duration_us'
  | 'repeats'
  | 'limit'
  | 'cause_host'
  | 'cause_status'
  | 'query_location'
>

/** What makes this entry an issue, from its last occurrence. Empty when the rest of the line already says it. */
export function reason(issue: Facts): string {
  const {type, entry_kind, status, cause_host: host, cause_status} = issue
  const parts = []
  if (type === 'failure' && entry_kind === 'request') parts.push(m.reason_status({status}))
  if (host)
    parts.push(
      cause_status === statuses.no_answer ? m.reason_no_answer({host}) : m.reason_answered({host, status: cause_status})
    )
  if (type === 'slow_request')
    parts.push(m.reason_slow({duration: duration(issue.duration_us), limit: duration(issue.limit)}))
  if (type === 'n_plus_one') {
    const repeats = entry_kind === 'request' ? m.reason_repeats_request : m.reason_repeats_run
    parts.push(repeats({count: issue.repeats}))
  }
  // The line to fix, when it is known.
  if (issue.query_location) parts.push(issue.query_location)
  return parts.join(', ')
}

/** The line of code to open first. Empty when nobody knows it. */
export const faultyLine = (issue: Issue): string =>
  issue.exception_class ? firstCall(issue.stack) : issue.query_location

/** What happened, in one sentence. */
export function summary(issue: ListedIssue): string {
  if (issue.exception_class) return nameAndRest(issue)[1]
  if (issue.type !== 'missed_task') return reason(issue)
  const missed = m.reason_missed({date: m.date_second({at: issue.scheduled_at ?? issue.last_seen})})
  return issue.next_run_at === null
    ? missed
    : `${missed}, ${m.reason_next({date: m.date_second({at: issue.next_run_at})})}`
}

/** What the list says below an issue: where it happened, unless its name already says it, then what happened. */
export function line(issue: ListedIssue): string {
  const place = issue.exception_class || issue.type === 'n_plus_one' ? issue.label : ''
  return [place, summary(issue)].filter(Boolean).join(SEPARATOR)
}
