<script lang="ts">
  import { convertFileSrc, invoke } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  import { profile, readData, saveData, type PluginId } from './release-plugins'

  type Service = 'context' | 'observe'
  let { id, title, dark, modelEnabled, memoryEnabled, hidden = false, memory }: {
    id: PluginId; title: string; dark: boolean; modelEnabled: boolean; memoryEnabled: boolean
    hidden?: boolean; memory?: (service: Service, prompt: string) => Promise<unknown>
  } = $props()
  let frame: HTMLIFrameElement = $state()!
  let src = $state('')
  let problem = $state('')
  let port = $state.raw<MessagePort>()
  let sequence = 0
  const requests = new Map<number, (ok: boolean, value: unknown) => void>()
  export async function memoryService(service: Service, prompt: string) {
    if (!port || id !== 'memory') throw Error('Память ещё загружается. Повторите отправку.')
    const seq = ++sequence
    return new Promise((resolve, reject) => {
      const timer = window.setTimeout(() => {
        requests.delete(seq)
        reject(Error('Память не ответила. Откройте вкладку плагина и повторите.'))
      }, 45000)
      requests.set(seq, (ok, value) => {
        clearTimeout(timer)
        requests.delete(seq)
        if (ok) resolve(value)
        else reject(Error(String(value)))
      })
      port!.postMessage({ service, seq, prompt })
    })
  }

  async function perform(action: string, data: unknown) {
    if (action === 'save') return saveData(id, data)
    if (!data || typeof data !== 'object' || Array.isArray(data)) throw Error('Проверьте параметры действия плагина.')
    const args = data as Record<string, unknown>
    if (id === 'models' && (action === 'model-list' || action === 'model-probe')) {
      return invoke('release_model_request', { action: action === 'model-list' ? 'list' : 'probe', server: args.server, model: args.model })
    }
    if ((id === 'chat' || id === 'memory') && modelEnabled && action === 'model-reply') {
      return invoke('release_model_request', { action: 'reply', ...profile(), messages: args.messages })
    }
    if (id === 'chat' && memoryEnabled && memory && (action === 'memory-context' || action === 'memory-observe')) {
      if (typeof args.prompt !== 'string' || args.prompt.length > 65536) throw Error('Сообщение для памяти слишком велико.')
      return memory(action === 'memory-context' ? 'context' : 'observe', args.prompt)
    }
    if (id === 'autotests' && (action === 'qa-demo' || action === 'qa-project')) {
      return invoke(action === 'qa-demo' ? 'release_qa_demo' : 'release_qa_project')
    }
    throw Error('Действие недоступно. Проверьте подключённые плагины в настройках.')
  }

  onMount(() => {
    const timer = window.setTimeout(() => { problem = 'Не удалось открыть плагин. Откройте каталог и проверьте установку.' }, 10000)
    function connect(event: MessageEvent) {
      if (event.origin !== 'null' || event.source !== frame?.contentWindow || event.data?.type !== 'msa-ready' || port) return
      clearTimeout(timer)
      try {
        const init = { type: 'msa-init', id, dark, modelEnabled, memoryEnabled,
          stored: readData(id), modelProfile: modelEnabled && (id === 'chat' || id === 'memory') ? profile() : { server: '', model: '' } }
        const channel = new MessageChannel()
        port = channel.port1
        port.onmessage = async ({ data: request }) => {
          if (!request || typeof request !== 'object') return
          if (Number.isSafeInteger(request.serviceResult)) {
            requests.get(request.serviceResult)?.(request.ok === true, request.ok ? request.value : request.error)
            return
          }
          if (!Number.isSafeInteger(request.seq)) return
          try {
            const value = await perform(request.action, request.data)
            port?.postMessage({ seq: request.seq, ok: true, value })
          } catch (reason) {
            port?.postMessage({ seq: request.seq, ok: false, error: reason instanceof Error ? reason.message : String(reason) })
          }
        }
        frame.contentWindow!.postMessage(init, '*', [channel.port2])
        problem = ''
      } catch {
        problem = 'Не удалось прочитать данные плагина. Проверьте доступ к хранилищу приложения.'
      }
    }
    window.addEventListener('message', connect)
    // convertFileSrc encodes slashes in paths, build from its platform-specific protocol origin.
    src = new URL('/' + id + '/index.html', convertFileSrc('index.html', 'msa-plugin')).href
    return () => {
      window.removeEventListener('message', connect)
      clearTimeout(timer)
      port?.close()
      port = undefined
      for (const finish of requests.values()) finish(false, 'Вкладка плагина закрыта.')
    }
  })
  $effect(() => { port?.postMessage({ type: 'msa-theme', dark }) })
</script>

{#if problem && !hidden}<p class="error-banner" role="alert">{problem}</p>{/if}
{#if src}<iframe bind:this={frame} {src} {title} {hidden} sandbox="allow-scripts allow-forms" referrerpolicy="no-referrer"></iframe>{/if}

<style>
  iframe { flex: 1; width: 100%; min-height: 0; border: 0; }
  iframe[hidden] { display: none; }
</style>
