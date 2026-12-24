<script lang="ts" generics="Row extends object">
  import {tick, type Snippet} from 'svelte'
  import {snapshot} from '$app/navigation'
  import {page} from '$app/state'
  import {LIST_LIMIT, PAGE_SIZE} from '#lib/limits.ts'
  import {m} from '#lib/paraglide/messages.js'
  import type {Order} from '#lib/sorting.ts'
  import More from './More.svelte'
  import Note from './Note.svelte'
  import Tabs from './Tabs.svelte'

  interface Props {
    heading: string
    /** Shows the heading, which is otherwise only read aloud, in place of the number of rows. */
    titled?: boolean
    rows: Row[]
    /** What makes a row the same one after a refresh: it then stays as the reader left it. */
    key?: (row: Row) => unknown
    /** The server sends no more rows than this. */
    limit?: number
    columns: string[]
    /** The cells of a row. */
    cells: Snippet<[Row]>
    empty: string
    note?: string
    /** The texts of a row that the filter reads. Without it, no filter. */
    texts?: (row: Row) => (string | null)[]
    /** The orders offered, the first one being that of the server. */
    orders?: {name: Order; text: string}[]
    /** Sorts the rows here. Without it, the server does. */
    sort?: (rows: Row[], order: Order) => Row[]
    /** The row whose chart is shown above. */
    chosen?: Row | undefined
    /** More controls, after the heading. */
    controls?: Snippet
  }
  let {
    heading,
    titled = false,
    rows: read,
    key = row => row,
    limit = LIST_LIMIT,
    columns,
    cells,
    empty,
    note,
    texts,
    orders = [],
    sort,
    chosen,
    controls
  }: Props = $props()

  // The page passes the same rows every minute, with the traffic: nothing is sorted or folded again.
  let rows = $derived(read)
  // The server only sends the start of a long list. Sorting it would hide that the worst may be elsewhere.
  let partial = $derived(rows.length === limit)
  let offered = $derived(sort && (partial || !rows.length) ? [] : orders)
  let order = $derived(offered.find(({name}) => name === page.url.searchParams.get('order'))?.name ?? '')
  let ordered = $derived(sort && order ? sort(rows, order) : rows)

  let filter = $state('')
  let wanted = $derived(filter.toLowerCase())
  let matching = $derived(
    texts && wanted ? ordered.filter(row => texts(row).join(' ').toLowerCase().includes(wanted)) : ordered
  )
  // Starts again from the first page when the list or the filter changes.
  let shown = $derived.by(() => {
    void matching
    return PAGE_SIZE
  })
  // The button "back" of the browser finds the list as it was left. SvelteKit scrolls before these rows are drawn.
  snapshot({
    capture: () => ({filter, shown, y: scrollY}),
    restore: async left => {
      filter = left.filter
      shown = left.shown
      await tick()
      scrollTo(0, left.y)
    }
  })
  let told = $derived.by(() => {
    if (!partial) return m.list_rows({count: matching.length})
    if (filter) return m.list_matching_first({matching: m.list_rows({count: matching.length}), count: rows.length})
    return m.list_first({count: rows.length})
  })
  let none = $derived.by(() => {
    if (filter) return partial ? m.list_no_match_first({count: rows.length}) : m.list_no_match()
    return order === 'client_errors' ? m.list_no_client_errors() : m.list_no_errors()
  })
</script>

<div class="tools">
  <h2 class={{hidden: !titled}}>{heading}</h2>
  {@render controls?.()}
  {#if offered.length}
    <Tabs
      label={m.order()}
      tabs={offered.map(({name, text}) => ({text, changes: {order: name}, current: name === order}))}
    />
  {/if}
  {#if rows.length && !titled}
    <span role="status">{told}</span>
    {#if texts}<input aria-label={m.list_filter()} placeholder={m.list_filter()} bind:value={filter} />{/if}
  {/if}
</div>
{#if rows.length}
  <div class="table">
    <table>
      <thead>
        <tr>
          {#each columns as column (column)}<th>{column}</th>{/each}
        </tr>
      </thead>
      <tbody>
        {#each matching.slice(0, shown) as row (key(row))}
          <tr class={{chosen: row === chosen}}>{@render cells(row)}</tr>
        {/each}
      </tbody>
    </table>
  </div>
  <More left={matching.length - shown} more={() => (shown += PAGE_SIZE)} />
{/if}
<div role="status">
  {#if !matching.length}<p>{rows.length ? none : empty}</p>{/if}
</div>
{#if rows.length && note}<Note text={note} />{/if}

<style>
  .tools {
    display: flex;
    align-items: center;
    gap: 16px;
    flex-wrap: wrap;
    min-height: 32px;
    margin: 20px 0 6px;
  }
  h2 {
    margin: 0;
  }
  span {
    margin-left: auto;
    font-size: 12px;
    color: var(--muted);
  }
  .chosen {
    background: var(--soft);
  }
  @media (max-width: 640px) {
    input {
      flex: 1;
      height: 44px;
      /* Below 16 pixels, an iPhone zooms in on the page when the field is touched. */
      font-size: 16px;
    }
    span {
      order: 1;
    }
  }
</style>
