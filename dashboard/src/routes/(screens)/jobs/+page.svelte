<script lang="ts">
  import {page} from '$app/state'
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import FailuresCell from '#lib/components/FailuresCell.svelte'
  import List from '#lib/components/List.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {kindName} from '#lib/entries.ts'
  import {duration, number} from '#lib/format.ts'
  import {TOTALS_LIMIT} from '#lib/limits.ts'
  import {link} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {arrange} from '#lib/sorting.ts'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
</script>

{#snippet cells(job: PageProps['data']['rows'][number])}
  <td class="text">
    <a href={link(page.url, `/runs/${job.kind}/${job.key}`, {period: data.period})} title={m.jobs_open()}>
      <em>{kindName[job.kind]()}</em> <code>{job.label}</code>
    </a>
  </td>
  <td>{number(job.hits)}</td>
  <FailuresCell count={job.failures} />
  <td>{duration(job.mean_us)}</td>
  <td>{duration(job.p95_us)}</td>
  <TraceCell id={job.trace_id} />
{/snippet}
<Screen title={m.jobs_title()} periods>
  <ChartPanel chart={data.chart} period={data.period} title={m.jobs_runs()} counted={data.rows} />
  {#if data.queues.length}
    <h2>{m.queues_heading()}</h2>
    <div class="table">
      <table aria-label={m.queues_label()}>
        <thead>
          <tr>
            <th>{m.queues_queue()}</th>
            <th>{m.queues_attempts()}</th>
            <th>{m.column_errors()}</th>
            <th>{m.queues_mean_wait()}</th>
            <th>{m.queues_p95_wait()}</th>
          </tr>
        </thead>
        <tbody>
          {#each data.queues as queue (queue.key)}
            <tr>
              <td><code>{queue.label}</code></td>
              <td>{number(queue.hits)}</td>
              <FailuresCell count={queue.failures} />
              <td>{duration(queue.mean_us)}</td>
              <td>{duration(queue.p95_us)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
  <List
    heading={m.jobs_heading()}
    rows={data.rows}
    limit={TOTALS_LIMIT}
    columns={[
      m.jobs_name(),
      m.jobs_runs(),
      m.column_errors(),
      m.column_mean(),
      m.column_p95(),
      m.column_latest_trace()
    ]}
    empty={m.jobs_none()}
    note={`${m.jobs_note()} ${m.note_p95()}`}
    texts={({label}) => [label]}
    orders={[
      {name: '', text: m.jobs_order_runs()},
      {name: 'errors', text: m.order_errors()},
      {name: 'longest', text: m.jobs_order_longest()}
    ]}
    sort={arrange}
    {cells}
  />
</Screen>
