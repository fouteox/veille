import {defineConfig} from '@inlang/paraglide-js'

export default defineConfig({
  outdir: './src/lib/paraglide',
  // The choice of the reader, else the language of the browser, else English.
  strategy: ['localStorage', 'preferredLanguage', 'baseLocale']
})
