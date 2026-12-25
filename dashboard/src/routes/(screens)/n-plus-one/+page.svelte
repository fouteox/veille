<script lang="ts">
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import List from '#lib/components/List.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import Sql from '#lib/components/Sql.svelte'
  import Stack from '#lib/components/Stack.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {kindName} from '#lib/entries.ts'
  import {number} from '#lib/format.ts'
  import {thresholds} from '../../../../../protocol/v1.json'
  import {m} from '#lib/paraglide/messages.js'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
</script>

{#snippet cells(repeated: PageProps['data']['rows'][number])}
  <td class="text">
    <Sql text={repeated.query ?? m.sql_missing()} issue={repeated.issue} />
    <div><em>{kindName[repeated.kind]()}</em> {repeated.label}</div>
    {#if repeated.query_location}<Stack text={repeated.query_location} />{/if}
  </td>
  <td>{number(repeated.entries)}</td>
  <td>{number(repeated.median)}</td>
  <td>{number(repeated.max)}</td>
  <td>{number(repeated.total)}</td>
  <TraceCell id={repeated.trace_id} />
{/snippet}
<Screen title={m.repeats_title()} periods>
  <ChartPanel chart={data.chart} period={data.period} title={m.repeats_entries()} />
  <List
    heading={m.repeats_heading({count: thresholds.repeats})}
    rows={data.rows}
    columns={[
      m.repeats_query(),
      m.repeats_entries(),
      m.repeats_median(),
      m.repeats_max(),
      m.column_total(),
      m.column_trace()
    ]}
    empty={m.repeats_none({count: thresholds.repeats})}
    note={m.repeats_note()}
    texts={({label, query, query_location}) => [label, query, query_location]}
    {cells}
  />
</Screen>
