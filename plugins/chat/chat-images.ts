import type { PluginUI } from '../plugin-ui'
export type ChatImage = { id:string; name:string }
export const imageTypes = 'image/png,image/jpeg,image/webp'
export const maxImages = 4

export function blobUrl(encoded:string, type:string) {
  const bytes = Uint8Array.from(atob(encoded), c => c.charCodeAt(0))
  return URL.createObjectURL(new Blob([bytes], {type}))
}

export async function attachImage(file:File, request:PluginUI['request']):Promise<ChatImage> {
  if (file.size > 8*1024*1024) throw Error('Размер одного изображения не должен превышать 8 МБ.')
  if (!imageTypes.split(',').includes(file.type)) throw Error('Выберите изображение PNG, JPEG или WebP.')
  const bitmap = await createImageBitmap(file).catch(() => { throw Error('Не удалось прочитать изображение.') })
  try {
    const canvas = document.createElement('canvas')
    const scale = Math.min(1, 192/bitmap.width, 128/bitmap.height)
    canvas.width = Math.max(1,Math.round(bitmap.width*scale))
    canvas.height = Math.max(1,Math.round(bitmap.height*scale))
    const ctx = canvas.getContext('2d')
    if (!ctx) throw Error('Не удалось подготовить миниатюру.')
    ctx.drawImage(bitmap,0,0,canvas.width,canvas.height)
    const preview = canvas.toDataURL('image/webp',.8).split(',')[1]
    const bytes = await new Promise<string>((resolve,reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result).split(',')[1])
      reader.onerror = () => reject(Error('Не удалось прочитать файл.'))
      reader.readAsDataURL(file)
    })
    const id = await request<string>('image-store',{bytes,preview})
    return {id,name:file.name.slice(0,255) || 'Изображение'}
  } finally { bitmap.close() }
}
