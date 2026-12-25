import {m} from '#lib/paraglide/messages.js'
import type {Chart, Decision, Issue, LogLine, Occurrence} from './api/schemas.ts'
import {instant} from './chart.ts'
import {SEPARATOR, levelName, origin, outcome, spent} from './entries.ts'
import {users} from './format.ts'
import type {CodeLinks} from './github.ts'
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

/** A code block. Without it, a ticket would read `*`, `_` or `<` as formatting. */
function quoted(text: string): string {
  // Before the fence is chosen: a hidden character can split a longer run of backticks.
  const code = text.replace(HIDDEN, '')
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

/** GitHub refuses an address of more than 8 KB, and a sign-in on the way makes it longer. */
const LONGEST_LINK = 6000
/** GitHub refuses more than 256. */
const LONGEST_TITLE = 200

/** The path of a file is shorter: beyond, the text around it has its place in the form. */
const LONGEST_FILE_LINK = 1000

/** How many characters a text takes in the parameters of an address. */
const cost = (text: string) => new URLSearchParams({'': text}).toString().length - 1

/** The start of a text, once it takes too much room. A code block is closed again. */
function fit(text: string, room: number): string {
  if (cost(text) <= room) return text
  let left = room - cost('\n…\n````')
  let kept = ''
  for (const character of text) {
    left -= cost(character)
    if (left < 0) break
    kept += character
  }
  let fence = ''
  for (const line of kept.split('\n')) if (fence ? line === fence : /^`{3,}$/.test(line)) fence = fence ? '' : line
  return [kept, '…', fence].filter(Boolean).join('\n')
}

/**
 * The form of a new issue on GitHub, already filled in. The person reads it again there and sends it, or not. It says
 * less than the report: a repository can be public, and the address of the issue leads to the rest.
 */
export function newIssue({issue, address, code}: Pick<Report, 'issue' | 'address'> & {code: CodeLinks}): string {
  const {event, facts, evidence} = describe(issue)
  // A type says little without its message. A message already in the name needs nothing more.
  const name = [title(issue), title(issue) === issue.exception_class && issue.message].filter(Boolean).join(': ')
  const file = code.lineOf(faultyLine(issue))
  const links = joined([[file.length <= LONGEST_FILE_LINK && file, address]])
  // In a code block, an `@name` sent by the application calls nobody.
  const body = joined([[quoted(joined([event, facts]))], ...evidence])
  const [firstLine = ''] = name.replace(HIDDEN, '').split('\n', 1)
  const short = Array.from(firstLine).slice(0, LONGEST_TITLE).join('')
  const form = (content: string) => code.newIssue({title: short, body: content})
  const room = LONGEST_LINK - form(`\n\n${links}`).length
  return form(joined([[fit(body, room)], [links]]))
}
