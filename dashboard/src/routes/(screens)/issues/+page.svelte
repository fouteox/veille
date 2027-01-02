<script lang="ts">
  import {afterNavigate, invalidate} from '$app/navigation'
  import {page} from '$app/state'
  import {IssueState, type ListedIssue} from '#lib/api/schemas.ts'
  import IssueActions from '#lib/components/IssueActions.svelte'
  import IssueType from '#lib/components/IssueType.svelte'
  import List from '#lib/components/List.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import Tabs from '#lib/components/Tabs.svelte'
  import TimeAgo from '#lib/components/TimeAgo.svelte'
  import {decisions} from '#lib/decisions.svelte.ts'
  import {number, users} from '#lib/format.ts'
  import {line, states, title} from '#lib/issues.ts'
  import {USERS_LIMIT} from '#lib/limits.ts'
  import {appOf, link} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {ISSUE_PERIOD} from '#lib/period.ts'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()

  // Without any data, "nothing to do" would wrongly reassure.
  let unheard = $derived(data.applications.some(({id, received}) => String(id) === appOf(page.url) && !received))

  // The issues that appeared since the list was read. It does not move by itself under the mouse.
  let news = $derived.by(() => {
    const {state, issues, more, readAt, traffic, trafficReadAt} = data
    const app = appOf(page.url)
    // An issue missing from a list cut by the server is not always new.
    if (state !== 'todo' || !traffic || trafficReadAt < readAt || more) return 0
    // An issue decided here before the traffic was read, and still counted in it, came back: it is a new one.
    const known = issues.filter(
      issue => decisions.stateOf(app, issue, readAt) === decisions.stateOf(app, issue, trafficReadAt)
    )
    const ids = new Set(known.map(({id}) => id))
    return traffic.todo.filter(id => !ids.has(id)).length
  })
  // The menu counts the issues to do: it agrees with the list just read.
  afterNavigate(({type}) => {
    if (type !== 'enter') void invalidate('app:traffic')
  })
  const refresh = () => invalidate('app:issues')
  $effect(() => {
    // Nothing on the screen, nothing to move.
    if (news && !data.issues.length) void refresh()
  })
  // The button goes away with the news: the keyboard starts again from the title.
  async function renew() {
    document.querySelector('h1')?.focus()
    await refresh()
  }
</script>

{#snippet release(name: string)}
  {#if name}<small>{m.origin_release({release: name})}</small>{/if}
{/snippet}
{#snippet cells(issue: ListedIssue)}
  <td class="text">
    <a href={link(page.url, `/issues/${issue.id}`, {period: ISSUE_PERIOD})}>
      {#if issue.exception_class}
        <strong>{title(issue)}</strong>
      {:else}
        <code>
          {issue.type === 'n_plus_one' ? issue.query || m.sql_missing() : issue.label}
        </code>
      {/if}
    </a>
    <p>{line(issue)}</p>
  </td>
  <td><IssueType {issue} /></td>
  <td>
    {number(issue.hits)}{#if issue.users}<small>{users(issue.users, USERS_LIMIT)}</small>{/if}
  </td>
  <td><TimeAgo at={issue.first_seen} />{@render release(issue.first_release)}</td>
  <td>
    {#if issue.trace_id === null}
      <TimeAgo at={issue.last_seen} />
    {:else}
      <a href={link(page.url, `/traces/${issue.trace_id}`, {period: ISSUE_PERIOD})}>
        <span class="hidden">{m.issue_trace()}</span>
        <TimeAgo at={issue.last_seen} />
      </a>
    {/if}{@render release(issue.last_release)}
  </td>
  <td><IssueActions {issue} readAt={data.readAt} /></td>
{/snippet}
{#snippet controls()}
  <Tabs
    label={m.issues_state()}
    tabs={IssueState.options.map(state => ({
      text: states[state].title(),
      changes: {state: state === 'todo' ? '' : state},
      current: state === data.state
    }))}
  />
  <div role="status">
    {#if news}<button class="link" onclick={renew}>{m.issues_new({count: news})}</button>{/if}
  </div>
{/snippet}
<Screen title={m.issues_title()}>
  <List
    heading={m.issues_all()}
    rows={data.issues}
    key={({id}) => id}
    limit={data.more ? data.issues.length : Infinity}
    columns={[m.issue(), m.issue_type(), m.issue_occurrences(), m.issue_first(), m.issue_last(), m.issues_state()]}
    empty={unheard ? m.issues_none_received() : states[data.state].empty()}
    texts={issue => [issue.label, issue.query, issue.query_location, issue.exception_class, issue.message]}
    {controls}
    {cells}
  />
</Screen>

<style>
  /* Empty, the announcement of new issues takes no room. */
  [role='status']:empty {
    position: absolute;
  }
  /* Its text out of sight goes sideways with the table, instead of widening the page. */
  a:has(.hidden) {
    position: relative;
  }
  /* An issue takes two lines, its page says the rest. */
  .text :is(code, p, strong) {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
  }
</style>
