import type {StarlightUserConfig} from '@astrojs/starlight/types'

// Apart from the configuration, because the site takes it from the last release, with the pages that it names.
export const sidebar: StarlightUserConfig['sidebar'] = [
  'docs/installation',
  'docs/alternatives',
  // One page for each framework: the rest of the documentation is the same for all of them.
  {label: 'Frameworks', items: ['docs/laravel', 'docs/laravel-go', 'docs/laravel-rust', 'docs/symfony']},
  {
    label: 'Run Veille',
    translations: {fr: 'Exploiter Veille'},
    items: ['docs/docker', 'docs/kubernetes', 'docs/network', 'docs/maintenance', 'docs/personal-data', 'docs/limits']
  },
  {
    label: 'Customize',
    translations: {fr: 'Personnaliser'},
    items: ['docs/configuration', 'docs/alerts', 'docs/assistants', 'docs/nightly']
  },
  {
    label: 'Internals',
    translations: {fr: 'Fonctionnement interne'},
    items: ['docs/architecture', 'docs/protocol', 'docs/benchmarking']
  }
]
