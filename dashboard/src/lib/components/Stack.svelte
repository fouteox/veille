<script lang="ts">
  import {m} from '#lib/paraglide/messages.js'
  import {digest, isOwn} from '#lib/stack.ts'

  // `address`: that of a line in the code, or an empty text.
  let {text, address = () => ''}: {text: string; address?: ((line: string) => string) | undefined} = $props()
  let whole = $state(false)
  let lines = $derived(text.split('\n'))
</script>

{#snippet call(line: string)}
  {let href = $derived(address(line))}
  {#if href}<a {href} target="_blank">{line}</a>{:else}{line}{/if}
{/snippet}
<code class="stack">
  {#if whole}
    {#each lines as line}<span class={{own: isOwn(line)}}>{@render call(line)}</span>{/each}
  {:else}
    {#each digest(text) as line}<span class="own">{@render call(line)}</span>{/each}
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
  a {
    text-decoration: underline;
    text-decoration-color: var(--field);
    text-underline-offset: 3px;
  }
  a:hover {
    text-decoration-color: currentColor;
  }
  .own {
    color: var(--text);
    font-weight: 600;
  }
</style>
