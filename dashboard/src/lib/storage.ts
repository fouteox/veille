// A browser can refuse the access to its storage: what it cannot keep is forgotten with the page.

export function recall(key: string): string {
  try {
    return localStorage.getItem(key) ?? ''
  } catch {
    return ''
  }
}

export function remember(key: string, value: string): void {
  try {
    localStorage.setItem(key, value)
  } catch {
    // Nothing to do: the page itself remembers until it is closed.
  }
}
