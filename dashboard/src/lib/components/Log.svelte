<script lang="ts">
  import type {LineBefore} from '#lib/api/schemas.ts'
  import {m} from '#lib/paraglide/messages.js'
  import Level from './Level.svelte'
  import Sql from './Sql.svelte'

  // The closest to the error say the most.
  const LAST = 5

  let {lines}: {lines: LineBefore[]} = $props()
  let whole = $state(false)

  function textOf(line: LineBefore) {
    const {message: text, cut} = line.whole ?? line
    return {text, cut}
  }
</script>

<div>
  <h2>{m.log_title()}</h2>
  <ol>
    {#each whole ? lines : lines.slice(-LAST) as line (line)}
      <li>
        <span>{m.date_clock({at: line.start_us / 1000})}</span>
        <Level level={line.level} />
        <div><Sql {...textOf(line)} /></div>
      </li>
    {/each}
  </ol>
  {#if lines.length > LAST}
    <button class="link" aria-expanded={whole} onclick={() => (whole = !whole)}>
      {whole ? m.log_less() : m.log_more({count: lines.length})}
    </button>
  {/if}
</div>

<style>
  h2 {
    margin-bottom: 4px;
  }
  ol {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr);
    gap: 2px 12px;
    align-items: baseline;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: contents;
  }
  span {
    font-size: 12px;
    color: var(--muted);
  }
  button {
    margin-top: 4px;
  }
  @media (max-width: 640px) {
    /* The time and the level, then the message below them. */
    ol {
      grid-template-columns: auto minmax(0, 1fr);
    }
    li div {
      grid-column: 1 / -1;
      margin-bottom: 6px;
    }
  }
</style>
