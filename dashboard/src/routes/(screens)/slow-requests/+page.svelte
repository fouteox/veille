<script lang="ts">
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import List from '#lib/components/List.svelte'
  import RequestName from '#lib/components/RequestName.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import TimeAgo from '#lib/components/TimeAgo.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {hasFailed} from '#lib/entries.ts'
  import {duration} from '#lib/format.ts'
  import {thresholds} from '../../../../../protocol/v1.json'
  import {m} from '#lib/paraglide/messages.js'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
</script>

{#snippet cells(request: PageProps['data']['rows'][number])}
  <td><RequestName label={request.label} /></td>
  <td><TimeAgo at={request.occurred_at} /></td>
  <td class={{red: hasFailed(request)}}>{request.status}</td>
  <td>{duration(request.duration_us)}</td>
  <TraceCell id={request.trace_id} />
{/snippet}
<Screen title={m.slow_title()} periods>
  <ChartPanel chart={data.chart} period={data.period} title={m.slow_title()} />
  <List
    heading={m.slow_heading({duration: duration(thresholds.slow_us)})}
    rows={data.rows}
    columns={[m.slow_request(), m.slow_time(), m.column_status(), m.column_duration(), m.column_trace()]}
    empty={m.slow_none({duration: duration(thresholds.slow_us)})}
    texts={({label}) => [label]}
    {cells}
  />
</Screen>
