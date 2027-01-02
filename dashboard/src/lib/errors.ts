import {labels, vague_errors} from '../../../protocol/v1.json' with {type: 'json'}

/**
 * An error in two texts: its name, then the rest. Its name is its type, or its message when many errors share this
 * type, as in Go and in Rust. That of a line of the log only says its level, and nothing when it is `error`.
 */
export function nameAndRest(error: {exception_class: string; message: string}): [name: string, rest: string] {
  const {exception_class: type, message} = error
  const isVague = vague_errors.includes(type) && message !== '' && message !== labels.masked_message
  if (!isVague) return [type, message]
  return [message, type === labels.logged_error ? '' : type.replace('Log::', '')]
}
