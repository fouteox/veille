<script lang="ts">
  import {m} from '#lib/paraglide/messages.js'

  // A query can reach 12 KB. Beyond a few lines, it is folded.
  const LONG = 300

  // `cut`: the agent already cut this text.
  let {text, cut = false}: {text: string; cut?: boolean} = $props()
  let whole = $state(false)
  let long = $derived(text.length > LONG)
  let folded = $derived(long && !whole)
</script>

<code>{folded ? text.slice(0, LONG) : text}{cut || folded ? '…' : ''}</code>
{#if long}
  <button class="link" aria-expanded={whole} onclick={() => (whole = !whole)}>
    {whole ? m.text_less() : m.text_more()}
  </button>
{/if}
