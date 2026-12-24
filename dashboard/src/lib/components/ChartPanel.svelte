<script lang="ts">
  import {tick} from 'svelte'
  import {MediaQuery} from 'svelte/reactivity'
  import type {Chart} from '#lib/api/schemas.ts'
  import {gap} from '#lib/chart.ts'
  import {number, percent} from '#lib/format.ts'
  import {m} from '#lib/paraglide/messages.js'
  import type {Period} from '#lib/period.ts'
  import Figure from './Figure.svelte'
  import Sql from './Sql.svelte'
  import TimeChart from './TimeChart.svelte'

  interface Totals {
    hits: number
    failures: number
    client_errors: number
  }
  interface Props {
    /** Null when its reading failed. */
    chart: Chart | null
    period: Period
    title: string
    format?: (value: number) => string
    /** Set when the chart is about one line of the list: the address that shows them all again. */
    all?: string | undefined
    /** That line is an SQL query. */
    sql?: boolean
    /** The chart is about one thing only, which the title of the screen already names. */
    single?: boolean
    /** The list below shows runs. */
    runs?: boolean
    /** What the chart counts. */
    counted?: Totals[]
    /** Also counts the client errors. */
    clientErrors?: boolean
  }
  let {
    chart,
    period,
    title,
    format = number,
    all,
    sql = false,
    single = false,
    runs = false,
    counted = [],
    clientErrors = false
  }: Props = $props()

  const sum = (name: keyof Totals) => counted.reduce((total, row) => total + row[name], 0)
  let hits = $derived(sum('hits'))
  // On a phone, the chart of the whole list would push the list below the screen.
  const phone = new MediaQuery('max-width: 640px')
  let unfolded = $state(false)
  let folded = $derived(phone.current && all === undefined && !single && !unfolded)
  let panel = $state<HTMLElement>()
  async function unfold() {
    unfolded = true
    await tick()
    // The button is gone: the keyboard goes on with the chart.
    panel?.querySelector('input')?.focus()
  }
  let missing = $derived(chart ? gap(chart, runs) : '')
  // Without a name, either nothing was received, or the event that carried it was lost.
  let unnamed = $derived.by(() => {
    if (!chart?.points.length) return m.chart_nothing()
    return sql ? m.sql_missing() : m.name_missing()
  })
</script>

{#snippet share(count: number)}
  {number(count)}
  {#if count && count < hits}<small>{percent(count, hits)}</small>{/if}
{/snippet}
{#if !chart}
  <p class="warning">{m.chart_missing()}</p>
{:else if all !== undefined}
  <h2>
    {#if sql && chart.label !== null}<Sql text={chart.label} />{:else}{chart.label ?? unnamed}{/if}
    <a href={all}>{m.list_all()}</a>
  </h2>
  {#if chart.label !== null && !chart.points.length}<p>{m.chart_nothing()}</p>{/if}
{/if}
{#if counted.length || chart?.points.length}
  <div class="panel" bind:this={panel}>
    {#if counted.length}
      <dl class="figures">
        <Figure {title}>{@render share(hits)}</Figure>
        <Figure title={m.column_errors()} red={sum('failures') > 0}>{@render share(sum('failures'))}</Figure>
        {#if clientErrors}
          <Figure title={m.column_client_errors()}>{@render share(sum('client_errors'))}</Figure>
        {/if}
      </dl>
    {/if}
    {#if chart?.points.length}
      {#if folded}
        <button class="link" onclick={unfold}>{m.chart_show()}</button>
      {:else}
        <TimeChart {chart} {period} {title} {format} />
      {/if}
    {/if}
  </div>
{/if}
{#if missing}<p>{missing}</p>{/if}

<style>
  /* What the chart is about: a route, a query, a job. */
  h2 {
    margin: 0 0 14px;
    font-size: 14px;
    overflow-wrap: anywhere;
  }
  a {
    margin-left: 10px;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  button {
    justify-self: start;
  }
</style>
