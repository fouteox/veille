<script lang="ts">
  import {page} from '$app/state'
  import type {Cost} from '#lib/api/schemas.ts'
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import FailuresCell from '#lib/components/FailuresCell.svelte'
  import List from '#lib/components/List.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {duration, number, percent} from '#lib/format.ts'
  import {change} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {arrange} from '#lib/sorting.ts'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
</script>

{#snippet cells(service: Cost)}
  <td class="text">
    <code>{service.label ?? m.name_missing()}</code>
    <div><a href={change(page.url, {key: service.key})}>{m.costs_chart()}</a></div>
  </td>
  <td>
    {duration(service.total_us)}<small>{m.costs_share({share: percent(service.total_us, service.overall_us)})}</small>
  </td>
  <td>{number(service.hits)}</td>
  <FailuresCell count={service.failures} />
  <td>{duration(service.mean_us)}</td>
  <td>{duration(service.p95_us)}</td>
  <TraceCell id={service.trace_id} />
{/snippet}
<Screen title={m.outgoing_title()} periods>
  <ChartPanel
    chart={data.chart}
    period={data.period}
    title={m.outgoing_time()}
    format={duration}
    all={data.key ? change(page.url, {key: ''}) : undefined}
  />
  <List
    heading={m.outgoing_heading()}
    rows={data.rows}
    columns={[
      m.outgoing_service(),
      m.column_total_time(),
      m.column_calls(),
      m.column_errors(),
      m.column_mean(),
      m.column_p95(),
      m.column_latest_trace()
    ]}
    empty={m.outgoing_none()}
    note={`${m.outgoing_note()} ${m.note_p95()}`}
    texts={({label}) => [label]}
    orders={[
      {name: '', text: m.outgoing_order_time()},
      {name: 'errors', text: m.order_errors()},
      {name: 'longest', text: m.outgoing_order_longest()}
    ]}
    sort={arrange}
    chosen={data.rows.find(({key}) => key === data.key)}
    {cells}
  />
</Screen>
