import { fileURLToPath } from 'node:url'

import tailwindcss from '@tailwindcss/vite'
import vue from '@vitejs/plugin-vue'
import AutoImport from 'unplugin-auto-import/vite'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [
    // The copied Holocron components rely on Vue's APIs being auto-imported.
    AutoImport({ imports: ['vue'], dts: 'src/auto-imports.d.ts', vueTemplate: true }),
    vue(),
    tailwindcss(),
  ],
  resolve: {
    alias: { '~': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  server: { port: 5288, strictPort: true },
})
