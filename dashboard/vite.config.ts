import {paraglideVitePlugin} from '@inlang/paraglide-js'
import adapter from '@sveltejs/adapter-static'
import {sveltekit} from '@sveltejs/kit/vite'
import {readFileSync} from 'node:fs'
import {defineConfig, type Plugin} from 'vite-plus'
import {version} from './package.json' with {type: 'json'}

const LICENSES = 'licenses.md'

/** Paraglide writes its own code in src/lib/paraglide, where Vite does not see a library: its license is added here. */
const paraglideLicense: Plugin = {
  name: 'paraglide-license',
  generateBundle: {
    order: 'post',
    handler(_, bundle) {
      const licenses = bundle[LICENSES]
      if (licenses?.type !== 'asset') return
      const text = readFileSync('node_modules/@inlang/paraglide-js/LICENSE', 'utf8')
      licenses.source += `\n## @inlang/paraglide-js (MIT)\n\n${text}`
    }
  }
}

/**
 * For a single file, SvelteKit sets `codeSplitting` to false. Rolldown then wraps every module in a function, as each
 * screen is imported on demand. One group with every module, in the file of the entry, is a tenth smaller.
 */
const oneGroup: Plugin = {
  name: 'one-group',
  config: () => ({
    environments: {
      client: {
        build: {
          rolldownOptions: {
            // Otherwise the entry stays alone in a second file, which delays the first screen.
            preserveEntrySignatures: 'allow-extension',
            output: {codeSplitting: {groups: [{name: 'dashboard'}]}}
          }
        }
      }
    }
  })
}

// The running Veille whose data the development server shows: the link that it prints, with its password.
const veille = new URL(process.env['VEILLE_URL'] ?? 'http://127.0.0.1:8345')

/** `vp build --mode demo`: the demo of the site, with its own answers in place of a server. */
const demo = {
  adapter: adapter({fallback: 'index.html', pages: 'build-demo', precompress: true}),
  paths: {base: '/demo', relative: false},
  files: {hooks: {client: 'demo/hooks.client.ts'}}
} as const

export default defineConfig(({mode}) => ({
  fmt: {
    printWidth: 120,
    semi: false,
    singleQuote: true,
    bracketSpacing: false,
    arrowParens: 'avoid',
    trailingComma: 'none',
    sortPackageJson: false,
    svelte: {},
    ignorePatterns: ['build', 'build-demo', 'src/lib/paraglide']
  },
  lint: {
    ignorePatterns: ['build', 'build-demo', 'src/lib/paraglide'],
    categories: {correctness: 'error', suspicious: 'error'},
    rules: {
      // A small function is easier to read next to its only use.
      'unicorn/consistent-function-scoping': 'off',
      // Nothing escapes the types: no "any", no value asserted with "as" or "!".
      'typescript/no-explicit-any': 'error',
      'typescript/no-unsafe-argument': 'error',
      'typescript/no-unsafe-assignment': 'error',
      'typescript/no-unsafe-call': 'error',
      'typescript/no-unsafe-member-access': 'error',
      'typescript/no-unsafe-return': 'error',
      'typescript/no-non-null-assertion': 'error',
      'typescript/consistent-type-assertions': ['error', {assertionStyle: 'never'}],
      'typescript/explicit-module-boundary-types': 'error',
      'typescript/strict-boolean-expressions': 'error',
      'typescript/switch-exhaustiveness-check': 'error',
      'typescript/no-misused-promises': 'error',
      'typescript/only-throw-error': 'error',
      'typescript/prefer-nullish-coalescing': 'error',
      'typescript/ban-ts-comment': 'error',
      'eslint/eqeqeq': 'error'
    },
    options: {typeAware: true}
  },
  plugins: [
    paraglideVitePlugin({project: './project.inlang'}),
    sveltekit({
      adapter: adapter({fallback: 'index.html'}),
      // Together, the screens are so small that many files cost more than the code they avoid.
      output: {bundleStrategy: 'single'},
      // What an application sends to Veille is only text: nothing else than our own files may run here.
      // The one style attribute is that of SvelteKit, on the text it reads aloud after a change of screen.
      csp: {directives: {'default-src': ['self'], 'style-src-attr': ['unsafe-inline']}},
      // The code then knows where the dashboard is served: see links.ts.
      paths: {relative: false},
      // A page open since an older version finds the new one when the reader comes back to it: see +layout.svelte.
      version: {name: version},
      ...(mode === 'demo' && demo)
    }),
    paraglideLicense,
    oneGroup
  ],
  build: {license: {fileName: LICENSES}},
  // The development server forgets the last slash of a folder, which links.ts counts on.
  ...(mode === 'demo' && {define: {'import.meta.env.BASE_URL': JSON.stringify(`${demo.paths.base}/`)}}),
  server: {proxy: {'/api': {target: veille.origin, auth: `${veille.username}:${veille.password}`}}},
  // The clocks change in this time zone: UTC+1 in winter, UTC+2 in summer.
  test: {include: ['{demo,src}/**/*.test.ts'], env: {TZ: 'Europe/Paris'}}
}))
