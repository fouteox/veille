<script lang="ts">
  import {SvelteSet} from 'svelte/reactivity'
  import ErrorIcon from '#lib/components/ErrorIcon.svelte'
  import More from '#lib/components/More.svelte'
  import Stack from '#lib/components/Stack.svelte'
  import {nameAndRest} from '#lib/errors.ts'
  import {PAGE_SIZE} from '#lib/limits.ts'
  import {m} from '#lib/paraglide/messages.js'
  import type {Entry, Line} from '#lib/trace.ts'
  import TraceLine from './TraceLine.svelte'

  // `began`: the start of the trace.
  let {entry, began}: {entry: Entry; began: number} = $props()
  let summary = $derived(entry.summary)
  let shown = $state(PAGE_SIZE)
  /** The repeated queries whose runs are shown one by one. */
  const unfolded = new SvelteSet<Line>()
  const alone = (event: Line['first']): Line => ({first: event, runs: [event], repeated: false})
  const toggle = (line: Line) => {
    if (!unfolded.delete(line)) unfolded.add(line)
  }
</script>

<div class="table">
  {#if summary?.exception_class}
    {const [name, rest] = $derived(nameAndRest(summary))}
    <div class="panel">
      <strong class="red"><ErrorIcon /> {name}</strong>
      <p>{rest}</p>
      {#if summary.stack}<Stack text={summary.stack} />{/if}
    </div>
  {/if}
  <table class="flow">
    <thead>
      <tr>
        <th>{m.trace_start()}</th>
        <th class="text">{m.trace_operation()}</th>
        <th class="bars">{m.trace_chart()}</th>
        <th>{m.column_duration()}</th>
      </tr>
    </thead>
    <tbody>
      {#if summary}<TraceLine {entry} {began} line={alone(summary)} />{/if}
      {#each entry.lines.slice(0, shown) as line (line)}
        {const open = $derived(unfolded.has(line))}
        <TraceLine {entry} {began} {line} {open} ontoggle={() => toggle(line)} />
        {#if open}
          {#each line.runs as run (run)}<TraceLine {entry} {began} line={alone(run)} nested />{/each}
        {/if}
      {/each}
    </tbody>
  </table>
</div>
<More left={entry.lines.length - shown} more={() => (shown += PAGE_SIZE)} />

<style>
  :global(.table) ~ .table {
    margin-top: 18px;
  }
  .panel {
    gap: 4px;
    margin: 0 12px 14px;
  }
  .panel p {
    margin: 0;
  }
  .panel :global(.link) {
    justify-self: start;
  }
  .panel :global(.stack) {
    margin: 6px 0;
    padding: 10px 14px;
    border-radius: 6px;
    background: var(--soft);
  }
  table {
    table-layout: fixed;
  }
  th:first-child {
    width: 116px;
  }
  .bars {
    width: 36%;
    text-align: left;
  }
  th:last-child {
    width: 112px;
  }
  @media (max-width: 940px) {
    table {
      min-width: 640px;
    }
  }
  @media (max-width: 640px) {
    table {
      min-width: 0;
    }
    .table {
      overflow: hidden;
    }
    .panel {
      margin-inline: 0;
    }
    thead {
      position: absolute;
      clip-path: inset(50%);
    }
  }
</style>
