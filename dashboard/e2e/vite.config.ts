import {defineConfig} from 'vite-plus'

// Serves the files that are delivered, as the server of Veille does. The preview of SvelteKit renders the page itself.
export default defineConfig({
  build: {outDir: 'build'},
  preview: {
    host: '127.0.0.1',
    port: 4173,
    strictPort: true,
    // What the server adds to the rules of the page, which has its own for scripts and styles.
    headers: {
      'content-security-policy':
        "connect-src 'self'; img-src 'self'; font-src 'self'; object-src 'none'; frame-src 'none'; worker-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    }
  }
})
