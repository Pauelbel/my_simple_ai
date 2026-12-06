import { mount } from 'svelte'
import { start } from '../plugin-ui'
import { connect } from './workspace-bridge'
import QaWorkspace from './QaWorkspace.svelte'
import QaRecorderSettings from './QaRecorderSettings.svelte'
import AutotestsPreview from './AutotestsPreview.svelte'

start('autotests', ui => {
  connect(ui)
  const { target, request } = ui
  if (ui.init.view === 'workspace') {
    mount(QaWorkspace, { target, props: { active: true } })
    return
  }
  mount(QaRecorderSettings, { target, props: { disabled: false } })
  mount(AutotestsPreview, { target, props: {
    runDemo: () => request('qa-demo', {}),
    runProject: async () => {
      const file = await request<string | null>('pick-file', {
        title: 'Выполнить свой доверенный сценарий test_*.py из папки scenarios',
        extension: 'py',
      })
      return file ? request('qa-project', { file }) : null
    },
  } })
})
