import {defineConfig} from 'vite-plus'

// For the format and the checks of the code. The site itself is built by Astro, with its own configuration.
export default defineConfig({
  fmt: {
    printWidth: 120,
    semi: false,
    singleQuote: true,
    bracketSpacing: false,
    arrowParens: 'avoid',
    trailingComma: 'none',
    sortPackageJson: false
  },
  lint: {
    categories: {correctness: 'error', suspicious: 'error'},
    rules: {
      'typescript/no-explicit-any': 'error',
      'typescript/no-non-null-assertion': 'error',
      'typescript/consistent-type-assertions': ['error', {assertionStyle: 'never'}],
      'typescript/explicit-module-boundary-types': 'error',
      'typescript/strict-boolean-expressions': 'error',
      'eslint/eqeqeq': 'error'
    },
    options: {typeAware: true}
  }
})
