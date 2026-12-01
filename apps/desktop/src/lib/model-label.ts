export function shortModelName(id: string): string {
  const name = id.split(/[\\/]/).filter(Boolean).at(-1) ?? id
  return name
    .replace(/^Qwen_(?=Qwen)/i, '')
    .replace(/^(Qwen\d+(?:\.\d+)?)-(?=\d+B(?:-|$))/i, '$1 ')
    .replace(/^(Qwen\d+(?:\.\d+)? \d+B)-/i, '$1 ')
}

export function shortServerName(server: string): string {
  try {
    const url = new URL(server)
    const hostname = url.hostname
    const name = /^\d/.test(hostname) ? hostname : hostname.split('.')[0]
    return url.port ? `${name}:${url.port}` : name || server
  } catch {
    return server
  }
}
