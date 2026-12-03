export const interfaceFonts = [
  { id: 'system', label: 'Системный', family: '"Segoe UI Variable", "Segoe UI", system-ui, sans-serif' },
  { id: 'arial', label: 'Arial', family: 'Arial, sans-serif' },
  { id: 'verdana', label: 'Verdana', family: 'Verdana, sans-serif' },
  { id: 'tahoma', label: 'Tahoma', family: 'Tahoma, sans-serif' },
  { id: 'trebuchet', label: 'Trebuchet MS', family: '"Trebuchet MS", sans-serif' },
  { id: 'georgia', label: 'Georgia', family: 'Georgia, serif' },
  { id: 'consolas', label: 'Consolas', family: 'Consolas, monospace' },
] as const

export function findInterfaceFont(id: string | null) {
  return interfaceFonts.find(font => font.id === id)
}