export const modelPresets: Readonly<{ strata: string; ollama: string }>
export function localEndpoint(source: string): string
export function listModels(server: string): Promise<string[]>
export function testReply(server: string, model: string): Promise<string>
export function chatReply(server: string, model: string, messages: readonly { role: string; content: string }[]): Promise<string>
