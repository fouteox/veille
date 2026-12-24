<script lang="ts">
  import type {Traffic} from '#lib/api/schemas.ts'
  import {describe, levels} from '#lib/traffic.ts'

  // Null when its reading failed.
  let {traffic}: {traffic: Traffic | null} = $props()
  let told = $derived(describe(traffic))
  // Off, the lamp is dashed: "calm" and "nothing received" do not look alike.
  let light = $derived(told.light ?? -1)
  // On a phone, the lamp steps aside while the reader goes down a list, and comes back on the way up.
  let last = 0
  let away = $state(false)
  const follow = () => {
    away = scrollY > last && scrollY > 0
    last = scrollY
  }
  // One more ray on each side at each level: the shape is enough, without the color.
  const RAYS = ['M5 12.5l-3-1M27 12.5l3-1', 'M8 5.5 6 3M24 5.5l2-2.5', 'M16 3.7v-3']
  const SHADE = 'M11 7.5h10l4.5 11h-19z'
</script>

<svelte:window onscroll={follow} />
<button class={['lamp', {away}]} popovertarget="traffic">
  <svg viewBox="0 0 32 32" aria-hidden="true">
    <radialGradient id="glow">
      <stop offset="0" stop-color="var(--lamp)" />
      <stop offset=".45" stop-color="var(--lamp)" stop-opacity=".45" />
      <stop offset="1" stop-color="var(--lamp)" stop-opacity="0" />
    </radialGradient>
    <circle
      cx="16"
      cy="13"
      r={[9, 13, 16, 19][light] ?? 9}
      fill="url(#glow)"
      opacity={[0.1, 0.3, 0.5, 0.75][light] ?? 0}
    />
    <path d={SHADE} fill="var(--lamp)" opacity={[0.2, 0.5, 0.8, 1][light] ?? 0} />
    <g stroke="currentColor">
      <path d={SHADE} stroke-dasharray={light < 0 ? '2.4 3.2' : undefined} />
      <path d="M16 18.5v10M10.5 29h11" />
      {#each RAYS as d, index (d)}<path {d} opacity={light > index ? 1 : 0} />{/each}
    </g>
  </svg>
  <span>{told.title}</span>
</button>
<div id="traffic" popover>
  <strong>{told.title}</strong>
  <p>{told.text}</p>
  {#if told.level !== null}
    <ol>
      {#each levels as { name }, index (index)}
        <li aria-current={index === told.level ? 'true' : undefined}>{name()}</li>
      {/each}
    </ol>
  {/if}
</div>

<style>
  .lamp {
    flex: none;
    flex-direction: column;
    gap: 12px;
    height: auto;
    margin-top: auto;
    padding: 28px 0 14px;
    background: none;
    border-color: transparent;
    border-radius: 8px;
    font-weight: 600;
  }
  .lamp:hover {
    background: var(--soft);
  }
  svg {
    width: 124px;
    overflow: visible;
    fill: none;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  circle,
  path {
    transition:
      opacity 0.8s,
      r 0.8s;
  }
  [popover] {
    inset: auto auto 20px 228px;
    width: 320px;
    max-width: calc(100vw - 32px);
    max-height: calc(100vh - 36px);
    margin: 0;
    padding: 14px 16px;
    color: var(--text);
    background: var(--page);
    border: 1px solid var(--field);
    border-radius: 8px;
  }
  p {
    margin: 4px 0 0;
  }
  ol {
    display: grid;
    grid-template-columns: repeat(4, auto);
    gap: 4px;
    margin: 14px 0 0;
    padding: 0;
    font-size: 12px;
    color: var(--muted);
    list-style: none;
  }
  li {
    padding-top: 5px;
    border-top: 4px solid var(--selected);
  }
  [aria-current] {
    color: var(--text);
    border-color: var(--text);
    font-weight: 600;
  }
  @media (max-width: 940px) {
    .lamp {
      position: fixed;
      right: 16px;
      bottom: 77px;
      width: 68px;
      height: 68px;
      padding: 0;
      justify-content: center;
      background: var(--page);
      border-color: var(--field);
      border-radius: 50%;
      transition: translate 0.2s;
    }
    .away:not(:focus-visible),
    :global(.app:has(main :focus-visible)) .lamp {
      translate: 100px;
    }
    svg {
      width: 44px;
    }
    /* Out of sight, still read aloud. */
    span {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
    [popover] {
      inset: auto 16px 157px auto;
      max-height: calc(100vh - 173px);
    }
  }
  /* A phone on its side, or a page enlarged four times: the text goes over the lamp, rather than out of the screen. */
  @media (max-width: 940px) and (max-height: 400px) {
    [popover] {
      inset: 16px 16px auto auto;
      max-height: calc(100vh - 32px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .lamp,
    .lamp * {
      transition: none;
    }
  }
</style>
