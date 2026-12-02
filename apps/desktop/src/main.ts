import './app.css'
import { mount } from 'svelte'
import App from './App.svelte'

import ScreenshotSelection from './lib/ScreenshotSelection.svelte'
import RecordingControls from './lib/RecordingControls.svelte'

const target = document.getElementById('app')!
const query = new URLSearchParams(location.search)
if (query.has('recording-controls')) {
  mount(RecordingControls, { target })
} else if (query.has('screenshot-selection')) {
  mount(ScreenshotSelection, { target })
} else {
  mount(App, { target })
}
