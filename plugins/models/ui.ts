import { mount } from 'svelte'
import { start } from '../plugin-ui'
import ModelTab from './ModelTab.svelte'

start('models', ui => mount(ModelTab, { target: ui.target, props: { ui } }))
