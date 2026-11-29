import { icons as lucideIcons } from '@iconify-json/lucide'
import { addCollection } from '@iconify/vue'
import { createApp } from 'vue'

import { api } from '~/api/client'
import { queryKeys } from '~/api/query-keys'
import App from '~/App.vue'
import { watchUnauthorized } from '~/composables/useAccess'
import { installI18n } from '~/plugins/i18n'
import { installVueQuery, queryClient } from '~/plugins/vue-query'
import { router } from '~/router'

import '~/assets/css/app.css'

// The bundled set renders icons locally, with no request to the Iconify API.
addCollection(lucideIcons)

// Before mount, so a server with a token shows its prompt instead of a flash of the shell.
watchUnauthorized()
await api
  .info()
  .then((info) => queryClient.setQueryData(queryKeys.info, info))
  .catch(() => {})

const app = createApp(App)
installI18n(app)
installVueQuery(app)
app.use(router)
app.mount('#app')
