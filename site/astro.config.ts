import {satteri} from '@astrojs/markdown-satteri'
import starlight from '@astrojs/starlight'
import {defineConfig} from 'astro/config'
import starlightLinksValidator from 'starlight-links-validator'
import {codeThemes} from './src/code-themes.ts'
import {githubMarkdown} from './src/markdown.ts'
import {sidebar} from './src/sidebar.ts'

export default defineConfig({
  site: 'https://veille.fadogen.app',
  trailingSlash: 'always',
  redirects: {'/docs': '/docs/installation/', '/fr/docs': '/fr/docs/installation/'},
  markdown: {
    processor: satteri({
      mdastPlugins: [githubMarkdown],
      // The search splits words at a straight apostrophe only: with the other one, "l’adresse" hides "adresse".
      features: {smartPunctuation: {quotes: false}}
    })
  },
  integrations: [
    starlight({
      title: 'Veille',
      locales: {root: {label: 'English', lang: 'en'}, fr: {label: 'Français', lang: 'fr'}},
      // The page after Laravel is Laravel for Go, which nobody reads next.
      pagination: false,
      // The search drops every sign that it is not told to keep, and N+1 became n1.
      pagefind: {index: {includeCharacters: '+'}},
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
      sidebar,
      plugins: [starlightLinksValidator({errorOnInconsistentLocale: true})]
    })
  ]
})
