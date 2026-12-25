import {m} from '#lib/paraglide/messages.js'
import type {Chart, Decision, Issue, LogLine, Occurrence} from './api/schemas.ts'
import {instant} from './chart.ts'
import {query, type CodeLinks, type Issues} from './code.ts'
import {SEPARATOR, levelName, origin, outcome, spent} from './entries.ts'
import {users} from './format.ts'
import {faultyLine, reason, summary, title, typeName} from './issues.ts'
import {USERS_LIMIT} from './limits.ts'
import {stepName, type Period} from './period.ts'

/** Steps of the chart quoted at most: enough to see whether the issue speeds up. */
const STEPS = 12

const states: Record<Decision, () => string> = {
  todo: m.report_todo,
  resolved: m.report_resolved,
  next_deployment: m.report_next_deployment,
  ignored: m.report_ignored
}

/**
 * Nobody sees these characters before sending the text, and an assistant that reads it does. The four others join
 * letters or choose the look of an emoji: see `is_hidden` in assistants.rs.
 */
const HIDDEN = /(?!\u200c|\u200d|\ufe0e|\ufe0f)[\p{Default_Ignorable_Code_Point}\ufff9-\ufffb]/gu

/** The length of the longest run of backticks. */
const longestRun = (text: string) => Math.max(0, ...(text.match(/`+/g) ?? []).map(run => run.length))

/** A code block. Without it, a ticket would read `*`, `_` or `<` as formatting. */
function quoted(text: string): string {
  // Before the fence is chosen: a hidden character can split a longer run of backticks.
  const code = text.replace(HIDDEN, '')
  const fence = '`'.repeat(Math.max(3, longestRun(code) + 1))
  return [fence, code, fence].join('\n')
}

const seen = (at: string, release: string) => {
  const date = m.date_full({at})
  return release ? m.report_seen_in_release({date, release}) : date
}

interface Report {
  issue: Issue
  occurrences: Occurrence[]
  /** The last lines of the log before the last error. */
  log: LogLine[]
  chart: Chart | null
  period: Period
  /** The address of the issue. */
  address: string
}

type Lines = (string | false)[]

/** Paragraphs, without what is empty, nor what is hidden. */
const joined = (parts: Lines[]): string =>
  parts
    .map(lines => lines.filter(Boolean).join('\n'))
    .filter(Boolean)
    .join('\n\n')
    .replace(HIDDEN, '')

/** What happened, how often, and what shows it. */
function describe(issue: Issue): {event: Lines; facts: Lines; evidence: Lines[]} {
  const facts = [
    typeName(issue),
    m.times({count: issue.hits}),
    issue.users ? users(issue.users, USERS_LIMIT) : '',
    issue.state === 'todo' && issue.reopened ? m.report_came_back() : states[issue.state]()
  ]
  return {
    // An exception says what happened, the reason why this entry is an issue.
    event: [title(issue), summary(issue), issue.exception_class && reason(issue)],
    facts: [
      facts.filter(Boolean).join(', '),
      m.report_first({date: seen(issue.first_seen, issue.first_release)}),
      m.report_last({date: seen(issue.last_seen, issue.last_release), label: issue.label})
    ],
    evidence: [
      issue.query ? [m.report_query(), quoted(issue.query)] : [],
      // The stack of the last occurrence explains neither a slow route nor an N+1.
      issue.exception_class && issue.stack ? [m.report_stack(), quoted(issue.stack)] : []
    ]
  }
}

/**
 * An issue as plain text, for a colleague, a ticket or an assistant. Nothing that is not already on the screen:
 * the values are masked in the same way.
 */
export function report({issue, occurrences, log, chart, period, address}: Report): string {
  const {event, facts, evidence} = describe(issue)
  const lines = log.map(({start_us, level, message, cut}) =>
    [m.date_clock({at: start_us / 1000}), levelName(level), cut ? `${message}…` : message].join(' ')
  )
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
  return joined([
    event,
    facts,
    ...evidence,
    lines.length ? [m.report_log(), quoted(lines.join('\n'))] : [],
    steps.length ? [m.report_steps({step: stepName[period]()}), ...steps] : [],
    latest.length ? [m.report_latest(), ...latest] : [],
    [address]
  ])
}

/** GitLab refuses more than 255 characters, GitHub more than 256. */
const LONGEST_TITLE = 200

// The parts of the longest address that the title and the path of a file can take, in the worst case: the text around
// them has its place in the form.
const TITLE_PART = 0.4
const FILE_PART = 1 / 6

/** How many characters a text takes in the parameters of an address. */
const cost = (text: string) => query({'': text}).length - 1

/** The start of a text, up to this cost: its encoded form is cut, then read again without the half of a character. */
function start(text: string, room: number): string {
  const kept = query({'': text}).slice(1, Math.max(0, room) + 1)
  return (new URLSearchParams(`=${kept.replace(/%.?$/, '')}`).get('') ?? '').replace(/\ufffd$/, '')
}

/** The start of a text, once it takes too much room. A code block is closed again. */
function fit(text: string, room: number): string {
  if (cost(text) <= room) return text
  const kept = start(text, room - cost(`\n…\n${'`'.repeat(longestRun(text))}`))
  let fence = ''
  for (const line of kept.split('\n')) if (fence ? line === fence : /^`{3,}$/.test(line)) fence = fence ? '' : line
  return [kept, '…', fence].filter(Boolean).join('\n')
}

type NewIssue = Pick<Report, 'issue' | 'address'> & Pick<CodeLinks, 'lineOf'> & {issues: Issues}

/**
 * The form of a new issue, already filled in. The person reads it again there and sends it, or not. It says less than
 * the report: a repository can be public, and the address of the issue leads to the rest.
 */
export function newIssue({issue, address, lineOf, issues}: NewIssue): string {
  const {event, facts, evidence} = describe(issue)
  // A type says little without its message. A message already in the name needs nothing more.
  const name = [title(issue), title(issue) === issue.exception_class && issue.message].filter(Boolean).join(': ')
  const file = lineOf(faultyLine(issue))
  const links = joined([[file.length <= issues.longest * FILE_PART && file, address]])
  // In a code block, an `@name` sent by the application calls nobody.
  const body = joined([[quoted(joined([event, facts]))], ...evidence])
  const [firstLine = ''] = name.replace(HIDDEN, '').split('\n', 1)
  const short = start(Array.from(firstLine).slice(0, LONGEST_TITLE).join(''), issues.longest * TITLE_PART)
  const form = (content: string) => issues.form(short, content)
  const room = issues.longest - form(`\n\n${links}`).length
  return form(joined([[fit(body, room)], [links]]))
}
