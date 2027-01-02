<script lang="ts">
  import IssueLink from '#lib/components/IssueLink.svelte'
  import Level from '#lib/components/Level.svelte'
  import Sql from '#lib/components/Sql.svelte'
  import {SEPARATOR, answer, has, hasFailed, isRed, kindName, origin, outcome, spent} from '#lib/entries.ts'
  import {duration} from '#lib/format.ts'
  import {typeName} from '#lib/issues.ts'
  import {m} from '#lib/paraglide/messages.js'
  import type {TraceEvent} from '#lib/api/schemas.ts'
  import type {Entry, Line} from '#lib/trace.ts'

  interface Props {
    entry: Entry
    /** The start of the trace. */
    began: number
    line: Line
    /** One run of the repeated query above. */
    nested?: boolean
    /** The runs of this repeated query are shown below. */
    open?: boolean
    ontoggle?: () => void
  }
  let {entry, began, line, nested = false, open = false, ontoggle}: Props = $props()

  let event = $derived(line.first)
  let count = $derived(line.runs.length)
  let detail = $derived(has(event.flags, 'detail'))
  let clock = $derived(m.date_clock({at: event.start_us / 1000}))
  // Rejected by the database.
  let rejected = $derived(event.kind === 'query' && hasFailed(event))
  let times = $derived(entry.times.get(event.key) ?? 0)
  let total = $derived(line.runs.reduce((sum, run) => sum + run.duration_us, 0))
  // The user is only an opaque number: it helps to recognize the same person, not to name them.
  let about = $derived(
    [
      ...origin(event),
      event.waited_us ? m.origin_waited({duration: duration(event.waited_us)}) : '',
      event.user ? m.origin_user({user: event.user}) : ''
    ]
      .filter(Boolean)
      .join(SEPARATOR)
  )

  const offset = (us: number, from: number) => `+${duration(Math.max(0, us - from))}`
  // A bar stays visible at 0.4%, and never leaves the scale of its entry.
  function place({start_us, duration_us}: TraceEvent) {
    const width = Math.min(100, Math.max(0.4, (duration_us / entry.span) * 100))
    return {width, x: Math.min(100 - width, Math.max(0, ((start_us - entry.start) / entry.span) * 100))}
  }
</script>

<tr class={{entry: !detail, nested}}>
  <td class="time" title={clock}>
    {#if detail}
      {offset(event.start_us, entry.start)}
    {:else}
      {clock}
      {#if event.start_us > began}<small>{offset(event.start_us, began)}</small>{/if}
    {/if}
  </td>
  <td class="text">
    <em>{kindName[event.kind]()}</em>
    {#if nested}
      <span>{m.trace_same_query()}</span>
    {:else}
      <Sql text={event.label || m.trace_no_text()} cut={event.cut ?? false} />
    {/if}
    {#if !detail}
      <span class={['outcome', {red: isRed(event)}]}>{outcome(event)}</span><small>{about}</small>
      {#if event.issues.length}
        <div class="issues">
          {#each event.issues as {id, type} (id)}
            <IssueLink {id}>
              {m.trace_issue({type: typeName({type, exception_class: event.exception_class})})}
            </IssueLink>
          {/each}
        </div>
      {/if}
    {:else if event.kind === 'log'}
      <span class="outcome"><Level level={event.status} /></span>
    {:else if event.kind === 'http'}
      <span class={['outcome', {red: isRed(event)}]}>{answer(event.status)}</span>
    {/if}
    {#if line.repeated}
      <span class="times">
        <mark>
          {entry.missing && event.key !== entry.summary?.repeat_key
            ? m.trace_repeated_at_least({count: times})
            : m.trace_repeated({count: times})}
        </mark>
        {#if count > 1}
          <button class="link" aria-expanded={open} onclick={ontoggle}>
            {#if open}
              {m.text_less()}
            {:else}
              {entry.missing ? m.trace_runs_received({count}) : m.trace_runs({count})}
            {/if}
          </button>
        {/if}
      </span>
    {/if}
  </td>
  <td class="bars">
    <svg width="100%" height="10" aria-hidden="true">
      {#each line.runs as run (run)}
        {const {x, width} = $derived(place(run))}
        <rect class={run.kind} x="{x}%" width="{width}%" height="10" rx="2">
          <title>
            {run.kind === 'log'
              ? offset(run.start_us, entry.start)
              : m.trace_bar({offset: offset(run.start_us, entry.start), duration: duration(run.duration_us)})}
          </title>
        </rect>
      {/each}
    </svg>
  </td>
  <td class={{red: rejected}}>
    {#if rejected}{m.trace_refused()}{:else if event.kind !== 'log'}{count > 1 ? duration(total) : spent(event)}{/if}
    {#if count > 1}<small>{entry.missing ? m.trace_at_least() : m.trace_in_total()}</small>{/if}
  </td>
</tr>

<style>
  td {
    height: 38px;
  }
  .time {
    color: var(--muted);
  }
  .text,
  td:last-child {
    white-space: normal;
  }
  .text {
    min-width: 0;
    padding-block: 4px;
  }
  .entry {
    background: var(--soft);
  }
  .nested td {
    height: 30px;
  }
  .nested .text {
    padding-left: 58px;
    color: var(--muted);
  }
  .outcome {
    display: inline-block;
    margin-left: 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--muted);
  }
  .outcome.red {
    color: var(--danger);
  }
  .issues {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 16px;
    font-weight: 600;
    color: var(--text);
  }
  .times {
    white-space: nowrap;
  }
  .times button {
    margin-left: 4px;
  }
  .bars {
    text-align: left;
  }
  svg {
    display: block;
  }
  rect {
    fill: var(--text);
  }
  .query {
    fill: var(--bars);
  }
  .http {
    fill: var(--call);
  }
  @media (max-width: 640px) {
    tr td {
      height: auto;
    }
    .text {
      order: -1;
      padding-block: 0;
    }
    td:first-child {
      flex: none;
    }
    td:last-child {
      flex: 0 0 84px;
      text-align: right;
    }
    .nested .text {
      padding-left: 20px;
    }
  }
</style>
