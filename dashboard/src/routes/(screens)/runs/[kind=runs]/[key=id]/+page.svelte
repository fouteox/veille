<script lang="ts">
  import {page} from '$app/state'
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import List from '#lib/components/List.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {SEPARATOR, isRed, origin, outcome, spent} from '#lib/entries.ts'
  import {duration, number} from '#lib/format.ts'
  import {link} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
  type Run = PageProps['data']['runs'][number]
  // It went well, with an error reported by the application.
  const result = (run: Run) =>
    isRed(run) && run.status < 500 ? m.outcome_reported({outcome: outcome(run)}) : outcome(run)
</script>

{#snippet cells(run: Run)}
  <td>{m.date_second({at: run.started_at})}<small>{origin(run).join(SEPARATOR)}</small></td>
  <td class={{red: isRed(run)}}>{result(run)}</td>
  <td>{duration(run.waited_us || null)}</td>
  <td>{spent(run)}</td>
  <td>{number(run.query_count)}</td>
  <td>{duration(run.query_us)}</td>
  <TraceCell id={run.trace_id} />
{/snippet}
<Screen title={m.jobs_title()} periods>
  <ChartPanel
    chart={data.chart}
    period={data.period}
    title={m.runs_heading()}
    all={link(page.url, '/jobs', {period: data.period})}
    runs
  />
  <List
    heading={m.runs_heading()}
    rows={data.runs}
    columns={[
      m.runs_started(),
      m.column_outcome(),
      m.runs_wait(),
      m.column_duration(),
      m.runs_queries(),
      m.runs_query_time(),
      m.column_trace()
    ]}
    empty={m.runs_none()}
    orders={[
      {name: '', text: m.runs_order_latest()},
      {name: 'errors', text: m.order_errors()},
      {name: 'longest', text: m.runs_order_longest()}
    ]}
    {cells}
  />
</Screen>
