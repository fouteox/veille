import type {Loss, Traffic} from '#lib/api/schemas.ts'

// See https://svelte.dev/docs/kit/types#app.d.ts
declare global {
  namespace App {
    interface PageData {
      /** Null when its reading failed. */
      traffic?: Traffic | null
      /** Null when their reading failed. */
      losses?: Loss[] | null
    }
  }
}
