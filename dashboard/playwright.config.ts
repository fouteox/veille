import {defineConfig, devices} from '@playwright/test'

const {CI, CHROMIUM_PATH, VEILLE_URL} = process.env
const server = VEILLE_URL === undefined ? undefined : new URL(VEILLE_URL)

export default defineConfig({
  testDir: 'e2e',
  fullyParallel: true,
  forbidOnly: CI !== undefined,
  reporter: CI === undefined ? 'list' : 'github',
  use: {
    ...devices['Desktop Chrome'],
    viewport: {width: 1340, height: 852},
    timezoneId: 'Europe/Paris',
    trace: 'retain-on-failure',
    // An installed Chromium instead of the one of Playwright.
    launchOptions: CHROMIUM_PATH === undefined ? {} : {executablePath: CHROMIUM_PATH}
  },
  projects: [
    {name: 'interface', testIgnore: 'server.spec.ts', use: {baseURL: 'http://127.0.0.1:4173'}},
    // Only against a real server, whose link gives the address and the password.
    ...(server === undefined
      ? []
      : [
          {
            name: 'server',
            testMatch: 'server.spec.ts',
            // The tests share its issues.
            fullyParallel: false,
            use: {
              baseURL: server.origin,
              httpCredentials: {username: server.username, password: server.password, origin: server.origin}
            }
          }
        ])
  ],
  webServer: {
    command: 'npm run build && npx vp preview --config e2e/vite.config.ts',
    url: 'http://127.0.0.1:4173',
    reuseExistingServer: CI === undefined
  }
})
