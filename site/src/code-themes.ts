import {ExpressiveCodeTheme} from '@astrojs/starlight/expressive-code'

// As in the dashboard, color is for what goes wrong: code is read by its weight.
const theme = (type: 'light' | 'dark', background: string, text: string, muted: string): ExpressiveCodeTheme =>
  new ExpressiveCodeTheme({
    name: `veille-${type}`,
    type,
    colors: {'editor.background': background, 'editor.foreground': text},
    settings: [
      {settings: {foreground: text}},
      {scope: ['comment', 'punctuation.definition.comment'], settings: {foreground: muted}},
      {scope: ['keyword.control', 'storage', 'entity.name.tag', 'entity.name.function'], settings: {fontStyle: 'bold'}},
      {scope: ['entity.name.section', 'support.type.property-name'], settings: {fontStyle: 'bold'}}
    ]
  })

export const codeThemes = [
  theme('dark', '#161616', '#ededed', '#b4b4b4'),
  theme('light', '#fafafa', '#171717', '#525252')
]
