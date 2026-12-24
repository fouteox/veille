import {labels, vague_errors} from '../../../protocol/v1.json' with {type: 'json'}

/**
 * An error in two texts: its name, then the rest. Its name is its type, or its message when many errors share this
 * type, as in Go and in Rust.
 */
export function nameAndRest(error: {exception_class: string; message: string}): [name: string, rest: string] {
  const {exception_class: type, message} = error
  const isVague = vague_errors.includes(type) && message !== '' && message !== labels.masked_message
  return isVague ? [message, type] : [type, message]
}
