<script lang="ts">
  import Erase from '#lib/components/Erase.svelte'
  import Figure from '#lib/components/Figure.svelte'
  import More from '#lib/components/More.svelte'
  import Note from '#lib/components/Note.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import {has, hasFailed, outcome, spent} from '#lib/entries.ts'
  import {duration, number} from '#lib/format.ts'
  import {PAGE_SIZE, TRACE_LIMIT} from '#lib/limits.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {entries, foremost} from '#lib/trace.ts'
  import {trail} from '#lib/trail.svelte.ts'
  import type {PageProps} from './$types'
  import TraceEntry from './TraceEntry.svelte'

  let {data}: PageProps = $props()
  // `data` is another object every minute, with the traffic. Its events are not: what the reader unfolded stays open.
  let events = $derived(data.events)
  let list = $derived(entries(events.slice(0, TRACE_LIMIT)))
  let main = $derived(foremost(list)?.summary)
  let began = $derived(list[0]?.start ?? 0)
  /** Almost always one: a request and its jobs are those of the same person. */
  let users = $derived([...new Set(list.flatMap(({summary}) => summary?.user ?? []))])
  let shown = $state(PAGE_SIZE)
</script>

<Screen title={main?.label ?? m.trace_title()} back={trail.back}>
  {#if main}
    <div class="panel">
      <dl class="figures">
        <Figure title={m.column_duration()}>{spent(main)}</Figure>
        <Figure title={main.kind === 'request' ? m.column_status() : m.column_outcome()} red={hasFailed(main)}>
          {outcome(main)}
        </Figure>
        <Figure title={m.trace_queries()}>{number(main.query_count)} <small>{duration(main.query_us)}</small></Figure>
        {#if main.http_count}
          <Figure title={m.trace_calls()}>{number(main.http_count)} <small>{duration(main.http_us)}</small></Figure>
        {/if}
      </dl>
      {#each users as user (user)}
        <div class="user">
          {m.trace_user({user})}
          <Erase
            what="users/{user}"
            title={m.trace_erase_title({user})}
            about={m.trace_erase_about()}
            next={trail.screen}
          />
        </div>
      {/each}
    </div>
  {/if}
  {#if list.length}
    <h2>{m.trace_timeline()} <span>{m.date_full({at: began / 1000})}</span></h2>
    {#if events.length > TRACE_LIMIT}<p class="warning">{m.trace_cut({count: TRACE_LIMIT})}</p>{/if}
    {#each list.slice(0, shown) as entry (entry.id)}
      {const {summary, lines, missing, received} = $derived(entry)}
      <!-- Lines written outside any request or job have a trace of their own, and nothing else is missing. -->
      {#if !summary}
        {#if list.length > 1 || lines.some(({first}) => first.kind !== 'log')}
          <p class="warning">
            {m.trace_no_summary()}
          </p>
        {/if}
      {:else if missing}
        <p class="warning">
          {summary === main
            ? m.trace_truncated_queries({shown: received, total: summary.query_count})
            : m.trace_truncated_queries_of({shown: received, total: summary.query_count, label: summary.label})}
        </p>
      {:else if has(summary.flags, 'missing_details')}
        <p class="warning">{m.trace_truncated()}</p>
      {/if}
      <TraceEntry {entry} {began} applications={data.applications} />
    {/each}
    <More left={list.length - shown} more={() => (shown += PAGE_SIZE)} />
    <Note text={m.trace_note()} />
  {:else}
    <p role="status">{m.trace_none()}</p>
  {/if}
</Screen>

<style>
  .user {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 8px;
    color: var(--muted);
  }
  h2 span {
    margin-left: 8px;
    font-size: 13px;
    font-weight: 400;
    color: var(--muted);
  }
  .warning:not(:first-of-type) {
    margin-top: 18px;
  }
</style>
