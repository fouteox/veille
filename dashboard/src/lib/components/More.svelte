<script lang="ts">
  import type {Attachment} from 'svelte/attachments'
  import {m} from '#lib/paraglide/messages.js'

  let {left, more}: {left: number; more: () => void} = $props()

  // The rest of a long list shows up when its end comes near.
  const near: Attachment = button => {
    const observer = new IntersectionObserver(
      // A busy browser delivers several changes at once: the last one says where the button is now.
      changes => {
        if (changes.at(-1)?.isIntersecting === true) more()
      },
      {rootMargin: '800px'}
    )
    observer.observe(button)
    return () => observer.disconnect()
  }
</script>

<!-- A new button each time: the observer only speaks when it starts or when something changes. -->
{#key left}
  {#if left > 0}<button {@attach near} onclick={more}>{m.list_more({count: left})}</button>{/if}
{/key}

<style>
  button {
    margin: 18px auto 0;
  }
</style>
