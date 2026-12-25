<script lang="ts">
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import IssueLink from '#lib/components/IssueLink.svelte'
  import List from '#lib/components/List.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import Stack from '#lib/components/Stack.svelte'
  import TimeAgo from '#lib/components/TimeAgo.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {nameAndRest} from '#lib/errors.ts'
  import {number, users} from '#lib/format.ts'
  import {m} from '#lib/paraglide/messages.js'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
</script>

{#snippet cells(exception: PageProps['data']['rows'][number])}
  {const [name, rest] = $derived(nameAndRest(exception))}
  <td class="text">
    <IssueLink id={exception.issue}><strong>{name}</strong></IssueLink>
    <p>{rest}</p>
    {#if exception.distinct_messages > 1}
      <div>{m.exceptions_messages({count: exception.distinct_messages})}</div>
    {/if}
    <Stack text={exception.stack} />
  </td>
  <td>
    {number(exception.hits)}{#if exception.users}<small>{users(exception.users)}</small>{/if}
  </td>
  <td><TimeAgo at={exception.last_seen} /></td>
  <TraceCell id={exception.trace_id} />
{/snippet}
<Screen title={m.exceptions_title()} periods>
  <ChartPanel chart={data.chart} period={data.period} title={m.exceptions_title()} />
  <List
    heading={m.exceptions_heading()}
    rows={data.rows}
    key={({exception_class, stack}) => `${exception_class}\n${stack}`}
    columns={[m.exceptions_exception(), m.exceptions_hits(), m.column_last_seen(), m.column_trace()]}
    empty={m.exceptions_none()}
    texts={({exception_class, message}) => [exception_class, message]}
    {cells}
  />
</Screen>
