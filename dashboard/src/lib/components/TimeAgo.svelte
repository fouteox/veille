<script module lang="ts">
  import {createSubscriber} from 'svelte/reactivity'

  // One clock for the whole page, stopped when no date is shown.
  const ticking = createSubscriber(update => {
    const timer = setInterval(update, 30_000)
    return () => clearInterval(timer)
  })
  const now = () => {
    ticking()
    return Date.now()
  }
</script>

<script lang="ts">
  import {ago} from '#lib/format.ts'
  import {m} from '#lib/paraglide/messages.js'

  let {at}: {at: string} = $props()
</script>

<time datetime={at} title={m.date_full({at})}>{ago(at, now())}</time>
