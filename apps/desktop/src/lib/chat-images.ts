import { invoke } from '@tauri-apps/api/core'

export type ChatImage = { id: string; name: string; preview: string }
export const imageTypes = 'image/png,image/jpeg,image/webp'
export const maxImages = 4

export function restoreImages(value: unknown): ChatImage[] {
  if (!Array.isArray(value)) return []
  return value.filter(image => image && typeof image.id === 'string' && /^img-[A-Za-z0-9]{20}$/.test(image.id)
    && typeof image.name === 'string').slice(0, maxImages).map(({ id, name, preview }) => ({
      id, name, preview: typeof preview === 'string' && preview.startsWith('data:image/webp;base64,') ? preview : '',
    }))
}

export async function attachImage(file: File): Promise<ChatImage> {
  if (file.size > 8 * 1024 * 1024) throw new Error('Размер одного изображения не должен превышать 8 МБ.')
  if (!imageTypes.split(',').includes(file.type)) throw new Error('Выберите изображение PNG, JPEG или WebP.')
  const bitmap = await createImageBitmap(file).catch(() => { throw new Error('Не удалось прочитать изображение.') })
  let preview: string
  try {
    const canvas = document.createElement('canvas')
    const scale = Math.min(1, 192 / bitmap.width, 128 / bitmap.height)
    canvas.width = Math.max(1, Math.round(bitmap.width * scale))
    canvas.height = Math.max(1, Math.round(bitmap.height * scale))
    const context = canvas.getContext('2d')
    if (!context) throw new Error('Не удалось подготовить миниатюру.')
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height)
    preview = canvas.toDataURL('image/webp', 0.8)
  } finally {
    bitmap.close()
  }
  const id = await invoke<string>('store_chat_image', new Uint8Array(await file.arrayBuffer()))
  return { id, name: file.name || 'Изображение', preview }
}
