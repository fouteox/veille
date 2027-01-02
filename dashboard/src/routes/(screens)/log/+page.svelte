<script lang="ts">
  import {goto, snapshot} from '$app/navigation'
  import {page} from '$app/state'
  import {tick} from 'svelte'
  import {advice} from '#lib/api/advice.ts'
  import Level from '#lib/components/Level.svelte'
  import Note from '#lib/components/Note.svelte'
  import Screen from '#lib/components/Screen.svelte'
  import Sql from '#lib/components/Sql.svelte'
  import Tabs from '#lib/components/Tabs.svelte'
  import {change, link} from '#lib/links.ts'
  import {readLog} from '#lib/log.ts'
  import {m} from '#lib/paraglide/messages.js'
  import type {PageProps} from './$types'

  let {data}: PageProps = $props()

  // `data` is another object every minute, with the traffic. Its log is not: the older lines stay.
  let first = $derived(data.log)
  let pages = $derived([first])
  let last = $derived(pages.at(-1) ?? first)
  let lines = $derived(pages.flatMap(({lines: found}) => found))
  // What is being typed stays too, until another text is searched.
  let asked = $derived(data.search.q)
  let wanted = $derived(asked)
  // Another search forgets what the one before was doing.
  let {failure, reading} = $derived.by(() => {
    void first
    return {failure: '', reading: false}
  })
  let list = $state<HTMLTableSectionElement>()
  let button = $state<HTMLElement>()

  function search(event: SubmitEvent) {
    event.preventDefault()
    const address = change(page.url, {q: wanted.trim()})
    // The same search again reads the lines that came since, without a step more to go back.
    const same = address === page.url.pathname + page.url.search
    void goto(address, {reset: false, refreshAll: same, replaceState: same})
  }

  async function older() {
    if (reading || last.next === null) return
    const start = first
    reading = true
    failure = ''
    try {
      const more = await readLog({fetch, url: page.url}, data.search, last.next)
      // Another search may have started in the meantime.
      if (start !== first) return
      const count = lines.length
      const focused = document.activeElement === button
      pages = [...pages, more]
      await tick()
      // The button is now far below the new lines, or gone: the keyboard goes on with the first of them.
      if (focused) list?.rows[count]?.querySelector('a')?.focus()
    } catch (cause) {
      if (start === first) failure = advice(cause)
    } finally {
      if (start === first) reading = false
    }
  }

  // The button "back" of the browser finds as many lines as before, at the same place.
  snapshot({
    capture: () => ({pages: pages.length, y: scrollY}),
    restore: async left => {
      const {href} = page.url
      for (let count = pages.length; count < left.pages && !failure; count++) {
        await older()
        // The reader may have left in the meantime.
        if (page.url.href !== href) return
      }
      await tick()
      scrollTo(0, left.y)
    }
  })
</script>

<Screen title={m.logs_title()} periods={last.any}>
  {#if last.any}
    <div class="tools">
      <form role="search" onsubmit={search}>
        <input type="search" aria-label={m.logs_search()} placeholder={m.logs_search()} bind:value={wanted} />
        <button>{m.logs_go()}</button>
      </form>
      <Tabs
        label={m.logs_level()}
        tabs={[
          {text: m.logs_all(), level: ''},
          {text: m.logs_warnings(), level: 'warning'},
          {text: m.column_errors(), level: 'error'}
        ].map(({text, level}) => ({text, changes: {level}, current: level === data.search.level}))}
      />
    </div>
  {:else}
    <p>{m.logs_off()}</p>
    <p>{m.logs_masking()}</p>
  {/if}
  {#if lines.length}
    <div class="table">
      <table>
        <thead>
          <tr>
            <th>{m.column_trace()}</th>
            <th>{m.logs_level()}</th>
            <th>{m.logs_title()}</th>
          </tr>
        </thead>
        <tbody bind:this={list}>
          {#each lines as line (line)}
            <tr>
              <td>
                <a href={link(page.url, `/traces/${line.trace_id}`, {period: data.search.period})}>
                  <span class="hidden">{m.issue_trace()}</span>
                  {m.date_second({at: line.start_us / 1000})}
                </a>
              </td>
              <td><Level level={line.level} /></td>
              <td class="text"><Sql text={line.message} cut={line.cut} /></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
  <div role="status">
    {#if failure}
      <p>{failure}</p>
    {:else if last.next !== null && !last.lines.length && last.reached_us !== null}
      <p>{m.logs_reached({at: m.date_minute({at: last.reached_us / 1000})})}</p>
    {:else if last.any && !lines.length}
      <p>{m.logs_no_match()}</p>
    {:else if lines.length}
      <span class="hidden">{m.list_rows({count: lines.length})}</span>
    {/if}
  </div>
  {#if last.next !== null}
    <button class="more" bind:this={button} aria-disabled={reading} onclick={older}>
      {m.logs_older()}
    </button>
  {/if}
  {#if last.any}<Note text={m.logs_note()} />{/if}
</Screen>

<style>
  form {
    display: flex;
    flex: 1 1 320px;
    gap: 8px;
    min-width: 0;
  }
  input {
    flex: 1;
    min-width: 0;
  }
  .more {
    margin: 18px auto 0;
  }
  /* Many short lines, read from the left: closer than the rows of a list. */
  @media (min-width: 641px) {
    :is(th, td) {
      height: 28px;
      padding-block: 5px;
      text-align: left;
      vertical-align: baseline;
    }
  }
  @media (max-width: 640px) {
    form button {
      height: 44px;
    }
    /* The time and the level, then the message below them: no title is needed. */
    thead {
      position: absolute;
      clip-path: inset(50%);
    }
    tbody tr {
      gap: 2px 12px;
    }
    tbody td:not(.text) {
      flex: none;
    }
  }
</style>
