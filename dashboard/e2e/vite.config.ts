import {defineConfig} from 'vite-plus'

// Serves the files that are delivered, as the server of Veille does. The preview of SvelteKit renders the page itself.
// With "--mode demo", the demo, in the folder where the site has it.
export default defineConfig(({mode}) => ({
  base: mode === 'demo' ? '/demo/' : '/',
  build: {outDir: mode === 'demo' ? 'build-demo' : 'build'},
  preview: {
    host: '127.0.0.1',
    port: mode === 'demo' ? 4174 : 4173,
    strictPort: true,
    // What the server adds to the rules of the page, which has its own for scripts and styles.
    headers: {
      'content-security-policy':
        "connect-src 'self'; img-src 'self'; font-src 'self'; object-src 'none'; frame-src 'none'; worker-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    }
  }
}))
