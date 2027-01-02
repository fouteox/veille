<script lang="ts">
  import CircleDot from '@lucide/svelte/icons/circle-dot'
  import {page} from '$app/state'
  import type {Occurrence} from '#lib/api/schemas.ts'
  import {codeOf} from '#lib/code.ts'
  import ChartPanel from '#lib/components/ChartPanel.svelte'
  import CopyButton from '#lib/components/CopyButton.svelte'
  import Erase from '#lib/components/Erase.svelte'
  import Figure from '#lib/components/Figure.svelte'
  import IssueActions from '#lib/components/IssueActions.svelte'
  import IssueType from '#lib/components/IssueType.svelte'
  import List from '#lib/components/List.svelte'
  import Log from '#lib/components/Log.svelte'
  import RequestName from '#lib/components/RequestName.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import Sql from '#lib/components/Sql.svelte'
  import Stack from '#lib/components/Stack.svelte'
  import TimeAgo from '#lib/components/TimeAgo.svelte'
  import TraceCell from '#lib/components/TraceCell.svelte'
  import {decisions} from '#lib/decisions.svelte.ts'
  import {SEPARATOR, isRed, kindName, origin, outcome, spent} from '#lib/entries.ts'
  import {number, users} from '#lib/format.ts'
  import {reason, summary, title} from '#lib/issues.ts'
  import {USERS_LIMIT} from '#lib/limits.ts'
  import {appOf, link} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {newIssue, report} from '#lib/report.ts'
  import {trail} from '#lib/trail.svelte.ts'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()
  let {issue, occurrences, log, chart, period, readAt} = $derived(data)
  let app = $derived(appOf(page.url))
  let current = $derived({...issue, state: decisions.stateOf(app, issue, readAt)})
  let address = $derived(location.origin + link(page.url, `/issues/${issue.id}`, {period}))
  const text = () => report({issue: current, occurrences, log, chart, period, address})

  // The line to fix has its own place, below the query.
  let said = $derived(summary({...issue, query_location: ''}))

  // What is shown of the code comes from the last occurrence.
  let code = $derived(codeOf(data.applications, app, issue.last_release))
</script>

{#snippet seen(name: string, at: string, release: string)}
  <Figure title={name}>
    <TimeAgo {at} />
    {#if release}<small>{m.origin_release({release})}</small>{/if}
  </Figure>
{/snippet}
{#snippet cells(occurrence: Occurrence)}
  <td class="text">
    <span class="when">{m.date_second({at: occurrence.occurred_at})}</span>
    {#if occurrence.kind === 'request'}
      <RequestName label={occurrence.label} />
    {:else}
      <em>
        {kindName[occurrence.kind]()}
      </em>
      <code>{occurrence.label}</code>
    {/if}
    {#if occurrence.message !== issue.message}<p>{occurrence.message}</p>{/if}
    <small>{origin(occurrence).join(SEPARATOR)}</small>
  </td>
  <td class={{red: isRed(occurrence)}}>
    {outcome(occurrence)}
    {#if issue.type === 'n_plus_one'}<small>{m.times({count: occurrence.repeats})}</small>{/if}
  </td>
  <td>{spent(occurrence)}</td>
  <TraceCell id={occurrence.trace_id} />
{/snippet}
<Screen title={title(issue)} back={trail.back} periods>
  <div class="panel issue">
    <div>
      <IssueType {issue} />
      <CopyButton {text} />
      {#if code?.issues}
        <a
          class="button plain"
          href={newIssue({issue: current, address, ...code, issues: code.issues})}
          target="_blank"
        >
          <CircleDot />{m.new_issue({service: code.issues.service})}
        </a>
      {/if}
      <IssueActions {issue} {readAt} alone />
      <Erase what="issues/{issue.id}" title={m.issue_erase_title()} about={m.issue_erase_about()} next={trail.issues} />
    </div>
    {#if said}<p>{said}</p>{/if}
    {#if issue.exception_class}
      {#if reason(issue)}<p>{reason(issue)}</p>{/if}
      <p>{m.issue_last_in()} <code>{issue.label}</code></p>
    {/if}
    {#if issue.query}
      <div class="query"><Sql text={issue.query} /></div>
    {/if}
    {#if issue.exception_class && issue.stack}
      <Stack text={issue.stack} address={code?.lineOf} />
    {:else if issue.query_location}
      <Stack text={issue.query_location} address={code?.lineOf} />
    {/if}
    {#if log.length}<Log lines={log} />{/if}
    <dl class="figures">
      <Figure title={m.issue_occurrences()}>
        {number(issue.hits)}
        {#if issue.users}<small>{users(issue.users, USERS_LIMIT)}</small>{/if}
      </Figure>
      {@render seen(m.issue_first(), issue.first_seen, issue.first_release)}
      {@render seen(m.issue_last(), issue.last_seen, issue.last_release)}
    </dl>
  </div>
  <ChartPanel {chart} {period} title={m.issue_occurrences()} single />
  <List
    heading={m.issue_latest()}
    titled
    rows={occurrences}
    columns={[m.issue_occurrence(), m.column_outcome(), m.column_duration(), m.column_trace()]}
    empty={m.issue_none()}
    {cells}
  />
</Screen>

<style>
  /* Its type and its buttons, what it says, then its numbers. */
  .issue {
    margin-bottom: 14px;
  }
  .issue > div:first-child {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
  }
  .issue :global(.type) {
    margin-right: auto;
    font-size: 13px;
  }
  /* Its state next to its button, rather than below it. */
  .issue :global(.actions) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    row-gap: 4px;
  }
  .issue :global(.actions [role='status']:not(:empty)) {
    margin-left: 20px;
  }
  /* Without a word, it would still take a line of its own before the next button. */
  .issue :global(.actions [role='status']:empty) {
    position: absolute;
  }
  .issue p {
    margin: 0;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .query {
    font-size: 12px;
    color: var(--muted);
  }
  .issue :global(.stack) {
    margin: 0;
  }
  .issue :global(.stack + .link) {
    justify-self: start;
    margin-top: -8px;
  }
  .figures :global(dd) {
    font-size: 16px;
  }
  .figures small {
    margin-left: 4px;
  }
  /* The date of an occurrence, aligned from one line to the next. */
  .when {
    display: inline-block;
    min-width: 118px;
    padding-right: 6px;
  }
  @media (max-width: 640px) {
    .issue > div:first-child,
    .issue :global(.actions) {
      gap: 8px;
    }
  }
</style>
