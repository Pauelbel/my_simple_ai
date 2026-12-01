import { invoke } from '@tauri-apps/api/core'
import registry from './browser-commands.json'
import type { BrowserStep } from './browser-intent'

export type BrowserKind = BrowserStep['kind']
export type BrowserSettings = { budget: number; disabled: BrowserKind[] }
export const commands = registry.commands as (Omit<typeof registry.commands[number], 'kind'> & { kind: BrowserKind })[]
export const maxBrowserBudget = registry.maxBudget
export const defaultBrowserSettings: BrowserSettings = { budget: registry.defaultBudget, disabled: [] }
export const loadBrowserSettings = () => invoke<BrowserSettings>('load_browser_settings')
export const saveBrowserSettings = (settings: BrowserSettings) => invoke('save_browser_settings', { settings })
