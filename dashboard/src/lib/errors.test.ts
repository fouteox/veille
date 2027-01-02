import {expect, test} from 'vite-plus/test'
import {nameAndRest} from './errors.ts'

test('an error has the name of its type, or its message when this type says nothing', () => {
  const message = 'card refused'
  expect(nameAndRest({exception_class: 'App\\Refusal', message})).toEqual(['App\\Refusal', message])
  for (const exception_class of ['*errors.errorString', 'core::io::error::Error']) {
    expect(nameAndRest({exception_class, message})).toEqual([message, exception_class])
    // Without anything to read in its message, its type is all there is.
    for (const hidden of ['', '[masked]'])
      expect(nameAndRest({exception_class, message: hidden})).toEqual([exception_class, hidden])
  }
  // Nor does that of a line of the log, but its level when it is worse.
  expect(nameAndRest({exception_class: 'Log::error', message})).toEqual([message, ''])
  expect(nameAndRest({exception_class: 'Log::critical', message})).toEqual([message, 'critical'])
})
