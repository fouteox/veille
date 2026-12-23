<script lang="ts">
  import {onMount} from 'svelte'
  import {page} from '$app/state'
  import Figure from '#lib/components/Figure.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import {UNKNOWN, number} from '#lib/format.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {Feed} from './feed.svelte.ts'

  const feed = new Feed()
  let counts = $derived(feed.counts)
  let several = $derived((page.data.applications ?? []).length > 1)
  let missing = $derived(counts ? counts.lost + counts.failed : 0)
  let peak = $derived(Math.max(0, ...feed.seconds))
  const said = {
    connecting: m.live_connecting,
    online: m.live_online,
    lost: m.live_lost,
    refused: m.live_refused
  }

  // A hidden tab gives its place back: the server only has eight.
  function follow() {
    feed.stop()
    if (!document.hidden) feed.start()
  }
  onMount(() => {
    follow()
    return () => feed.stop()
  })
</script>

<svelte:document onvisibilitychange={follow} />
<Screen title={m.live_title()} about={several ? m.live_since_all() : m.live_since()} allLosses>
  {#if feed.failure}<p role="alert">{feed.failure}</p>{:else}<p role="status">{said[feed.connection]()}</p>{/if}
  <div class="panel">
    <dl class="figures">
      <Figure title={m.live_accepted()}>{counts ? number(counts.accepted) : UNKNOWN}</Figure>
      <Figure title={m.live_stored()}>{counts ? number(counts.stored) : UNKNOWN}</Figure>
      <Figure title={m.live_waiting()}>
        {counts ? number(counts.accepted - counts.stored - counts.failed) : UNKNOWN}
      </Figure>
      <Figure title={m.live_missing()} red={missing > 0}>{counts ? number(missing) : UNKNOWN}</Figure>
    </dl>
    <div>
      <h2>
        {m.live_per_second()}{#if peak}<span>{m.live_peak({count: peak})}</span>{/if}
      </h2>
      <svg
        width="100%"
        height="160"
        viewBox="0 0 {feed.seconds.length} 1"
        preserveAspectRatio="none"
        role="img"
        aria-label={m.live_chart()}
      >
        {#each feed.seconds as events, x (x)}
          <rect x={x + 0.1} width=".8" y={1 - events / (peak || 1)} height={events / (peak || 1)} />
        {/each}
      </svg>
      <div class="axis">
        <span>{m.duration_s({value: -60})}</span><span>{m.duration_s({value: -30})}</span><span>{m.live_now()}</span>
      </div>
    </div>
  </div>
</Screen>

<style>
  h2 {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 16px;
    min-height: 18px;
    margin: 0 0 12px;
    font-size: 12px;
    font-weight: 400;
    color: var(--muted);
  }
  h2 span {
    margin-left: auto;
  }
  svg {
    display: block;
  }
  rect {
    fill: var(--text);
  }
  .axis {
    display: flex;
    justify-content: space-between;
    margin-top: 6px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
