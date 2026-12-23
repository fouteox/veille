<script lang="ts">
  import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point'
  import type {Loss} from '#lib/api/schemas.ts'
  import {number} from '#lib/format.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {periodName, type Period} from '#lib/period.ts'
  import {recall, remember} from '#lib/storage.ts'
  import TimeAgo from './TimeAgo.svelte'

  interface Props {
    /** Null when their reading failed. */
    losses: Loss[] | null
    period: Period
    /** Show even the losses already dismissed. */
    always: boolean
    ondismiss: () => void
  }
  let {losses, period, always, ondismiss}: Props = $props()

  interface Reason {
    title: () => string
    help: () => string
  }
  // One for each loss of the protocol, whose names the server sends.
  const reasons: Record<string, Reason | undefined> = {
    agent: {title: m.loss_agent, help: m.loss_agent_help},
    invalid: {title: m.loss_invalid, help: m.loss_invalid_help},
    relay: {title: m.loss_relay, help: m.loss_relay_help},
    refused: {title: m.loss_refused, help: m.loss_refused_help},
    storage: {title: m.loss_storage, help: m.loss_storage_help}
  } satisfies Record<keyof (typeof import('../../../../protocol/v1.json'))['losses'], Reason>

  let total = $derived((losses ?? []).reduce((sum, {events}) => sum + events, 0))
  // The date of the last loss dismissed, kept by the browser: a later loss shows up again.
  const DISMISSED = 'veille.losses.dismissed'
  let latest = $derived((losses ?? []).reduce((last, {last_seen: at}) => (at > last ? at : last), ''))
  let dismissed = $state(recall(DISMISSED))

  function dismiss() {
    dismissed = latest
    remember(DISMISSED, latest)
    ondismiss()
  }
</script>

{#if !losses}
  <p class="losses"><TriangleAlert />{m.losses_unknown()}</p>
{:else if total > 0 && (always || latest > dismissed)}
  <div class="losses">
    <TriangleAlert />
    <details>
      <summary>
        <strong>{m.losses_count({count: total})}</strong>
        {m.losses_period({period: periodName[period]()})}
      </summary>
      <dl>
        {#each losses as { reason, events, last_seen } (reason)}
          <dt>{reasons[reason]?.title() ?? reason}<span>{number(events)}</span></dt>
          <dd>{reasons[reason]?.help()} {m.losses_last()} <TimeAgo at={last_seen} /></dd>
        {/each}
      </dl>
    </details>
    {#if !always}<button class="plain" onclick={dismiss}>{m.losses_dismiss()}</button>{/if}
  </div>
{/if}

<style>
  .losses {
    display: flex;
    align-items: start;
    gap: 8px;
    margin: 0 0 14px;
    padding: 7px 12px;
    border-radius: 6px;
    color: var(--text);
    background: var(--warning-soft);
    font-size: 13px;
  }
  .losses > :global(svg) {
    margin-top: 1px;
    color: var(--warning);
  }
  details {
    flex: 1;
  }
  summary {
    cursor: pointer;
  }
  button {
    height: 24px;
    margin: -3px -6px -3px 0;
  }
  dl {
    max-width: 75ch;
    margin: 12px 0 4px;
  }
  dt {
    margin-top: 10px;
    font-weight: 600;
  }
  dt span {
    float: right;
  }
  dd {
    color: var(--muted);
  }
</style>
