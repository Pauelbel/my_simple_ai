import { relocatePath } from './bridge'

export type Column = { id: string; name: string; type: 'text' | 'number' | 'date' | 'note'; width?: number }
export type Row = { id: string; cells: Record<string, string> }
export type Collection = { id: string; name: string; columns: Column[]; rows: Row[] }

export function collectionsStorageKey(root: string) {
  return 'my-simple-ai.collections:' + root
}

export function remapCollectionNotes(root: string, source: string, destination: string) {
  const key = collectionsStorageKey(root)
  const stored = localStorage.getItem(key)
  if (!stored) return
  const collections = JSON.parse(stored) as Collection[]
  let changed = false
  for (const collection of collections) {
    const noteColumns = collection.columns.filter((column) => column.type === 'note')
    for (const row of collection.rows) {
      for (const { id } of noteColumns) {
        if (!row.cells[id]) continue
        const relocated = relocatePath(row.cells[id], source, destination)
        if (relocated === row.cells[id]) continue
        row.cells[id] = relocated
        changed = true
      }
    }
  }
  if (changed) localStorage.setItem(key, JSON.stringify(collections))
}
