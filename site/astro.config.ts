import {satteri} from '@astrojs/markdown-satteri'
import starlight from '@astrojs/starlight'
import {defineConfig} from 'astro/config'
import starlightLinksValidator from 'starlight-links-validator'
import {codeThemes} from './src/code-themes.ts'
import {githubMarkdown} from './src/markdown.ts'

export default defineConfig({
  site: 'https://veille.fadogen.app',
  redirects: {'/docs': '/docs/installation/', '/fr/docs': '/fr/docs/installation/'},
  // Without it, Astro removes the space between the end of a line and a link.
  compressHTML: true,
  markdown: {processor: satteri({mdastPlugins: [githubMarkdown]})},
  integrations: [
    starlight({
      title: 'Veille',
      locales: {root: {label: 'English', lang: 'en'}, fr: {label: 'Français', lang: 'fr'}},
      // The page after Laravel is Laravel for Go, which nobody reads next.
      pagination: false,
      logo: {src: '../dashboard/static/favicon.svg'},
      customCss: ['./src/styles/theme.css'],
      expressiveCode: {
        themes: codeThemes,
        // The name of a file stays the comment that it is in the documentation, where a copy keeps it.
        frames: {extractFileNameFromCode: false},
        // A long command continues on the next line: on a phone too, all of it can be read.
        defaultProps: {frame: 'none', wrap: true},
        styleOverrides: {borderRadius: '8px', borderColor: 'var(--line)', frames: {frameBoxShadowCssValue: 'none'}}
      },
      components: {
        Footer: './src/components/Footer.astro',
        Head: './src/components/Head.astro',
        Hero: './src/components/Hero.astro',
        SocialIcons: './src/components/HeaderLinks.astro',
        ThemeProvider: './src/components/ThemeProvider.astro',
        ThemeSelect: './src/components/Nothing.astro'
      },
      sidebar: [
        'docs/installation',
        // One page for each framework: the rest of the documentation is the same for all of them.
        {label: 'Frameworks', items: ['docs/laravel', 'docs/laravel-go', 'docs/laravel-rust']},
        {
          label: 'Run Veille',
          translations: {fr: 'Exploiter Veille'},
          items: ['docs/docker', 'docs/kubernetes', 'docs/network', 'docs/maintenance', 'docs/limits']
        },
        {
          label: 'Customize',
          translations: {fr: 'Personnaliser'},
          items: ['docs/configuration', 'docs/alerts', 'docs/assistants']
        },
        {
          label: 'Internals',
          translations: {fr: 'Fonctionnement interne'},
          items: ['docs/architecture', 'docs/protocol', 'docs/benchmarking']
        }
      ],
      plugins: [starlightLinksValidator({errorOnInconsistentLocale: true})]
    })
  ]
})
