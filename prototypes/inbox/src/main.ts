import './assets/css/app.css'

import { icons as lucideIcons } from '@iconify-json/lucide'
import { addCollection } from '@iconify/vue'
import { createApp } from 'vue'

import App from './App.vue'

// The set ships locally, as in Holocron, so no icon is fetched at runtime.
addCollection(lucideIcons)

createApp(App).mount('#app')
