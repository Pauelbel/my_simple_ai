export function autotestsDevTransport(): {
  name: string
  apply: 'serve'
  configureServer(server: { middlewares: { use(handler: (...args: any[]) => void): unknown } }): void
}