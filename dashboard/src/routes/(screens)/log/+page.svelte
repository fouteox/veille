<script lang="ts">
  import {goto} from '$app/navigation'
  import {page} from '$app/state'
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
  let wanted = $derived(data.search.q)
  let failure = $state('')
  let reading = $state(false)

  const levels = $derived([
    {text: m.logs_all(), level: '' as const},
    {text: m.logs_warnings(), level: 'warning' as const},
    {text: m.column_errors(), level: 'error' as const}
  ])
  function search(event: SubmitEvent) {
    event.preventDefault()
    void goto(change(page.url, {q: wanted.trim()}), {reset: false})
  }

  async function older() {
    if (reading || last.next === null) return
    const start = first
    reading = true
    failure = ''
    try {
      const more = await readLog({fetch, url: page.url}, data.search, last.next)
      // Another search may have started in the meantime.
      if (start === first) pages = [...pages, more]
    } catch (cause) {
      failure = advice(cause)
    } finally {
      reading = false
    }
  }
</script>

<Screen title={m.logs_title()} periods>
  <div class="tools">
    <form role="search" onsubmit={search}>
      <input type="search" aria-label={m.logs_search()} placeholder={m.logs_search()} bind:value={wanted} />
      <button>{m.logs_go()}</button>
    </form>
    <Tabs
      label={m.logs_level()}
      tabs={levels.map(({text, level}) => ({text, changes: {level}, current: level === data.search.level}))}
    />
  </div>
  {#if lines.length}
    <div class="table">
      <table>
        <thead>
          <tr><th>{m.column_trace()}</th><th>{m.logs_level()}</th><th>{m.logs_title()}</th></tr>
        </thead>
        <tbody>
          {#each lines as line (line)}
            <tr>
              <td>
                <a href={link(page.url, `/traces/${line.trace_id}`)}>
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
    {#if failure}<p>{failure}</p>
    {:else if last.next !== null && !last.lines.length && last.reached_us !== null}
      <p>{m.logs_reached({at: m.date_minute({at: last.reached_us / 1000})})}</p>
    {:else if !lines.length}<p>{last.any ? m.logs_no_match() : m.logs_off()}</p>{/if}
  </div>
  {#if last.next !== null}
    <button class="more" aria-disabled={reading} onclick={older}>
      {m.logs_older()}
    </button>
  {/if}
  {#if last.any}<Note text={m.logs_note()} />{/if}
</Screen>

<style>
  .tools {
    display: flex;
    flex-wrap: wrap;
    gap: 12px 16px;
    align-items: center;
    margin: 20px 0 6px;
  }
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
    form :is(input, button) {
      height: 44px;
      /* Below 16 pixels, an iPhone zooms in on the page when the field is touched. */
      font-size: 16px;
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
