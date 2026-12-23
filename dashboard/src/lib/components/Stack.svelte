<script lang="ts">
  import {m} from '#lib/paraglide/messages.js'
  import {digest, isOwn} from '#lib/stack.ts'

  let {text}: {text: string} = $props()
  let whole = $state(false)
  let lines = $derived(text.split('\n'))
</script>

<code class="stack">
  {#if whole}
    {#each lines as line}<span class={{own: isOwn(line)}}>{line}</span>{/each}
  {:else}
    {#each digest(text) as line}<span class="own">{line}</span>{/each}
  {/if}
</code>
{#if lines.length > 1}
  <button class="link" aria-expanded={whole} onclick={() => (whole = !whole)}>
    {whole ? m.stack_less() : m.stack_more({count: lines.length})}
  </button>
{/if}

<style>
  .stack {
    display: block;
    margin-top: 10px;
    font-size: 12px;
    color: var(--muted);
  }
  span {
    display: block;
  }
  .own {
    color: var(--text);
    font-weight: 600;
  }
</style>
