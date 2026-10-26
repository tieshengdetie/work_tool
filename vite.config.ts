import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { resolve } from 'node:path'

export default defineConfig({
  root: 'src/renderer',
  plugins: [vue()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: '127.0.0.1' },
  build: { outDir: resolve(__dirname, 'dist'), emptyOutDir: true, target: ['es2021', 'chrome100', 'safari14'] }
})
