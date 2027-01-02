<script lang="ts">
  import {page} from '$app/state'
  import type {Total} from '#lib/api/schemas.ts'
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import FailuresCell from '#lib/components/FailuresCell.svelte'
  import List from '#lib/components/List.svelte'
  import RequestName from '#lib/components/RequestName.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {duration, number} from '#lib/format.ts'
  import {TOTALS_LIMIT} from '#lib/limits.ts'
  import {change} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {arrange} from '#lib/sorting.ts'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
  let chosen = $derived(data.rows.find(({key}) => key === data.key))
  // The totals above the chart are about the same thing as the chart: the whole list, or the route chosen.
  let counted = $derived(data.key ? [chosen].filter(route => route !== undefined) : data.rows)

  const MOST = 3
  /** The 4xx statuses of a route, the most frequent first. Their number only when there are several. */
  function statuses(counts: Record<string, number>): string {
    const list = Object.entries(counts).toSorted(([, a], [, b]) => b - a)
    if (list.length < 2) return list.map(([status]) => status).join('')
    const most = list.slice(0, MOST).map(([status, count]) => `${number(count)}\u00a0×\u00a0${status}`)
    return [...most, ...(list.length > MOST ? ['…'] : [])].join(', ')
  }
</script>

{#snippet cells(route: Total)}
  <td>
    <a href={change(page.url, {key: route.key})} title={m.routes_chart()}><RequestName label={route.label} /></a>
  </td>
  <td>{number(route.hits)}</td>
  <FailuresCell count={route.failures} />
  <td class={{none: !route.client_errors}}>
    {number(route.client_errors)}{#if route.client_errors}<small>{statuses(route.client_errors_by_status)}</small>{/if}
  </td>
  <td>{duration(route.p95_us)}</td>
  <TraceCell id={route.trace_id} />
{/snippet}
<Screen title={m.routes_title()} periods>
  <ChartPanel
    chart={data.chart}
    period={data.period}
    title={m.column_calls()}
    all={data.key ? change(page.url, {key: ''}) : undefined}
    {counted}
    clientErrors
  />
  <List
    heading={m.routes_heading()}
    rows={data.rows}
    limit={TOTALS_LIMIT}
    columns={[
      m.routes_route(),
      m.column_calls(),
      m.column_errors(),
      m.column_client_errors(),
      m.column_p95(),
      m.column_latest_trace()
    ]}
    empty={m.routes_none()}
    note={`${m.routes_note()} ${m.note_p95()}`}
    texts={({label}) => [label]}
    orders={[
      {name: '', text: m.routes_order_calls()},
      {name: 'errors', text: m.order_errors()},
      {name: 'client_errors', text: m.order_client_errors()},
      {name: 'longest', text: m.routes_order_longest()}
    ]}
    sort={arrange}
    {chosen}
    {cells}
  />
</Screen>
