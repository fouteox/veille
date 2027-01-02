<script lang="ts">
  import type {Chart} from '#lib/api/schemas.ts'
  import {instant, longest, marks, steps} from '#lib/chart.ts'
  import {SEPARATOR} from '#lib/entries.ts'
  import {duration} from '#lib/format.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {stepName, type Period} from '#lib/period.ts'

  interface Props {
    chart: Chart
    period: Period
    title: string
    /** Writes a value of the chart. */
    format: (value: number) => string
  }
  let {chart, period, title, format}: Props = $props()

  // Two charts one above the other, never two scales on the same one.
  const VOLUME = {y: 20, height: 96}
  const DELAY = {y: 146, height: 60}
  const AXIS = 26

  let values = $derived(steps(chart))
  let last = $derived(values.length - 1)
  let width = $derived(100 / values.length)
  let measured = $derived(values.some(({p95}) => p95 !== null))
  let failed = $derived(values.some(({errors}) => errors > 0))
  let top = $derived(longest(values.map(({value}) => value)))
  let slowest = $derived(longest(values.map(({p95}) => p95)))
  let bottom = $derived(measured ? DELAY.y + DELAY.height : VOLUME.y + VOLUME.height)
  // In percent of the width.
  let unknown = $derived(((chart.retained_since - chart.start) / chart.step) * width)

  // One unit wide per step, a hundred high. A small value stays visible.
  let viewBox = $derived(`0 0 ${values.length} 100`)
  const height = (value: number, scale: number) => Math.max(1.5, (value / scale) * 100)
  const known = (step?: {p95: number | null}) => (step?.p95 ?? null) !== null
  // A line through the middle of each step, which stops where nothing was measured. A measure alone is as wide as its bar.
  let delay = $derived(
    values
      .map(({p95}, x) => {
        if (p95 === null) return ''
        const y = 100 - height(p95, slowest)
        if (known(values[x - 1])) return `L${x + 0.5} ${y}`
        return known(values[x + 1]) ? `M${x + 0.5} ${y}` : `M${x + 0.1} ${y}h.8`
      })
      .join('')
  )

  // The step under the mouse, the finger or the cursor of the keyboard. Without any, the cursor waits on the last one.
  let pointed = $state<number>()
  let at = $derived(Math.min(pointed ?? last, last))
  let reading = $derived.by(() => {
    const step = values[at]
    if (!step) return ''
    const from = chart.start + at * chart.step
    const until = from + chart.step
    const range = m.chart_range({
      from: m.date_minute({at: instant(from)}),
      to: at === last ? m.chart_now() : m.date_time({at: instant(until)})
    })
    if (until <= chart.retained_since) return [range, m.chart_unknown()].join(SEPARATOR)
    const parts = [range, format(step.value)]
    if (failed) parts.push(m.chart_errors({count: step.errors}))
    if (measured) parts.push(m.chart_reading_p95({duration: duration(step.p95)}))
    return parts.join(SEPARATOR)
  })

  function point(event: PointerEvent & {currentTarget: Element}) {
    const box = event.currentTarget.getBoundingClientRect()
    pointed = Math.max(0, Math.floor(((event.clientX - box.left) / box.width) * values.length))
  }
  const leave = () => {
    pointed = undefined
  }
</script>

{#snippet frame({y, height}: typeof VOLUME, label: string)}
  <line x2="100%" y1={y} y2={y} />
  <line x2="100%" y1={y + height} y2={y + height} />
  <text y={y - 6}>{label}</text>
{/snippet}
{#snippet bar(x: number, value: number, failed: boolean)}
  {#if value}
    {const size = $derived(height(value, top))}
    <rect class={{failed}} x={x + 0.1} y={100 - size} width=".8" height={size} />
  {/if}
{/snippet}
<div class="chart">
  <h2>
    {title}
    {stepName[period]()}
    {#if failed}<small>{m.chart_failed()}</small>{/if}
    <span class="reading" aria-hidden="true">{pointed === undefined ? '' : reading}</span>
  </h2>
  <div class="drawing">
    <input
      style:--step="{width}%"
      type="range"
      max={last}
      value={at}
      aria-label={m.chart_cursor({title})}
      aria-valuetext={reading}
      onpointermove={point}
      onpointerdown={point}
      onpointerleave={({pointerType}) => {
        if (pointerType === 'mouse') leave()
      }}
      oninput={({currentTarget}) => (pointed = currentTarget.valueAsNumber)}
      onfocus={({currentTarget}) => {
        if (currentTarget.matches(':focus-visible')) pointed = at
      }}
      onblur={leave}
    />
    <svg width="100%" height={bottom + AXIS} aria-hidden="true">
      {#if unknown > 0}<rect class="unknown" width="{unknown}%" height={bottom} />{/if}
      {#if pointed !== undefined}<rect class="pointed" x="{at * width}%" width="{width}%" height={bottom} />{/if}
      {@render frame(VOLUME, format(top))}
      <svg y={VOLUME.y} height={VOLUME.height} width="100%" {viewBox} preserveAspectRatio="none">
        {#each values as { value }, x (x)}{@render bar(x, value, false)}{/each}
        {#each values as { errors }, x (x)}{@render bar(x, errors, true)}{/each}
      </svg>
      {#if measured}
        {@render frame(DELAY, m.chart_p95({duration: duration(slowest)}))}
        <svg y={DELAY.y} height={DELAY.height} width="100%" {viewBox} preserveAspectRatio="none">
          <path d={delay} />
        </svg>
      {/if}
      <g class={['dates', {days: period === '7d'}]}>
        {#each marks(chart, period) as { x, text } (x)}
          <text x="{x}%" y={bottom + 20} text-anchor="middle">{text}</text>
        {/each}
      </g>
    </svg>
  </div>
</div>

<style>
  small {
    font-size: inherit;
  }
  small::before {
    content: '';
    display: inline-block;
    width: 10px;
    height: 10px;
    border-radius: 3px;
    margin-right: 6px;
    background: var(--danger);
  }
  .reading {
    margin-left: auto;
    font-weight: 600;
    color: var(--text);
  }
  .drawing {
    position: relative;
  }
  /* Out of sight, the cursor covers the drawing: a finger that explores the screen with a reader finds it. */
  input {
    position: absolute;
    width: 100%;
    height: 100%;
    margin: 0;
    padding: 0;
    border: 0;
    appearance: none;
    opacity: 0;
    touch-action: pan-y;
    cursor: crosshair;
  }
  /* As wide as a step: the browser then finds the same step as `point`. */
  input::-webkit-slider-thumb {
    appearance: none;
    width: var(--step);
  }
  input::-moz-range-thumb {
    width: var(--step);
    border: 0;
  }
  .drawing:has(:focus-visible) {
    outline: 2px solid;
    outline-offset: 2px;
  }
  svg {
    display: block;
  }
  text {
    font-size: 12px;
    fill: var(--muted);
  }
  /* A date for each day does not fit there: one in two. */
  @media (max-width: 400px) {
    .days :nth-of-type(even) {
      display: none;
    }
  }
  line {
    stroke: var(--line);
  }
  rect {
    fill: var(--bars);
  }
  /* Red and gray look alike without colors: an edging of the background keeps them apart. */
  .failed {
    fill: var(--danger);
    stroke: var(--page);
    stroke-width: 3;
    vector-effect: non-scaling-stroke;
    paint-order: stroke;
  }
  path {
    fill: none;
    stroke: var(--text);
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
    vector-effect: non-scaling-stroke;
  }
  .unknown {
    fill: var(--soft);
  }
  .pointed {
    fill: var(--selected);
  }
  @media (forced-colors: active) {
    small::before {
      forced-color-adjust: none;
    }
  }
</style>
