<script lang="ts">
  import {page} from '$app/state'
  import type {Cost} from '#lib/api/schemas.ts'
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import List from '#lib/components/List.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import Sql from '#lib/components/Sql.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {duration, number, percent} from '#lib/format.ts'
  import {change} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
</script>

{#snippet cells(query: Cost)}
  <td class="text">
    <Sql text={query.label ?? m.sql_missing()} />
    <div><a href={change(page.url, {key: query.key})}>{m.costs_chart()}</a></div>
  </td>
  <td>
    {duration(query.total_us)}<small>{m.costs_share({share: percent(query.total_us, query.overall_us)})}</small>
  </td>
  <td>{number(query.hits)}</td>
  <td>{duration(query.mean_us)}</td>
  <td>{duration(query.p95_us)}</td>
  <TraceCell id={query.trace_id} />
{/snippet}
<Screen title={m.queries_title()} periods>
  <ChartPanel
    chart={data.chart}
    period={data.period}
    title={m.queries_time()}
    format={duration}
    all={data.key ? change(page.url, {key: ''}) : undefined}
    sql
  />
  <List
    heading={m.queries_heading()}
    rows={data.rows}
    key={({key}) => key}
    columns={[
      m.queries_query(),
      m.column_total_time(),
      m.column_calls(),
      m.column_mean(),
      m.column_p95(),
      m.column_latest_trace()
    ]}
    empty={m.queries_none()}
    note={`${m.queries_note()} ${m.note_p95()}`}
    texts={({label}) => [label]}
    chosen={data.rows.find(({key}) => key === data.key)}
    {cells}
  />
</Screen>
