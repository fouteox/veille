import {defineConfig} from '@playwright/test'

// The address of a running image. Without it, the tests build the site and serve it themselves.
const image = process.env['SITE_URL']
const preview = 'http://localhost:4321'

export default defineConfig({
  testDir: 'tests',
  fullyParallel: true,
  forbidOnly: process.env['CI'] !== undefined,
  reporter: 'list',
  use: {baseURL: image ?? preview},
  ...(image === undefined && {
    testIgnore: 'image.spec.ts',
    webServer: {command: 'npm run build && npx astro preview --ignore-lock', url: preview, reuseExistingServer: false}
  })
})
