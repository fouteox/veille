import type {textsIn} from './texts.ts'

interface Package {
  name: string
  command: string
  guide: string
  needs: keyof ReturnType<typeof textsIn>['frameworks']['needs']
}

export const packages: Package[] = [
  {name: 'Laravel for PHP', command: 'composer require fouteox/veille', guide: 'docs/laravel/', needs: 'laravel'},
  {name: 'Laravel for Go', command: 'go get github.com/fouteox/veille/go', guide: 'docs/laravel-go/', needs: 'go'},
  {name: 'Laravel for Rust', command: 'cargo add veille', guide: 'docs/laravel-rust/', needs: 'rust'},
  {name: 'Symfony', command: 'composer require fouteox/veille', guide: 'docs/symfony/', needs: 'symfony'}
]
