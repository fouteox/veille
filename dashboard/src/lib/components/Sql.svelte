<script lang="ts">
  import {m} from '#lib/paraglide/messages.js'
  import IssueLink from './IssueLink.svelte'

  // A query can reach 12 KB. Beyond a few lines, it is folded.
  const LONG = 300

  // `cut`: the agent already cut this text. `issue`: the one it leads to.
  let {text, cut = false, issue = null}: {text: string; cut?: boolean; issue?: number | null} = $props()
  let whole = $state(false)
  let long = $derived(text.length > LONG)
  let folded = $derived(long && !whole)
</script>

<IssueLink id={issue}><code>{folded ? text.slice(0, LONG) : text}{cut || folded ? '…' : ''}</code></IssueLink>
{#if long}
  <button class="link" aria-expanded={whole} onclick={() => (whole = !whole)}>
    {whole ? m.text_less() : m.text_more()}
  </button>
{/if}
