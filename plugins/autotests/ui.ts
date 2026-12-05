import { mount } from 'svelte'
import { start } from '../plugin-ui'
import AutotestsPreview from './AutotestsPreview.svelte'

start('autotests', ({target, request}) => mount(AutotestsPreview, {target, props: {
  runDemo: () => request('qa-demo', {}),
  runProject: () => request('qa-project', {}),
}}))
