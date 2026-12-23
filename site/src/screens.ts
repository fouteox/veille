import type {ImageMetadata} from 'astro'

type Screen = Record<'light' | 'dark', ImageMetadata>

const images = import.meta.glob<ImageMetadata>('../../docs/images/**/*.png', {eager: true, import: 'default'})

/** The screens of the dashboard, in the language of the page. */
export function screens(language: string): Record<'issues' | 'trace', Screen> {
  const image = (name: string): ImageMetadata => {
    const found = images[`../../docs/images/${language === 'fr' ? 'fr/' : ''}${name}.png`]
    if (!found) throw new Error(`No screenshot named ${name} in this language: ${language}`)
    return found
  }
  return {
    issues: {light: image('issues-light'), dark: image('issues-dark')},
    trace: {light: image('trace-light'), dark: image('trace-dark')}
  }
}
