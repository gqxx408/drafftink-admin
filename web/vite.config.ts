import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { fileURLToPath, URL } from 'node:url'

export default defineConfig({
  plugins: [vue()],
  resolve: {
    alias: {
      // 直接引用共享 UI 源码，避免先构建 lib 包；组件库红线不因此改变。
      '@drafftink/ui': fileURLToPath(new URL('../../packages/drafftink-ui/src', import.meta.url)),
    },
  },
  build: {
    outDir: 'dist',
  },
  server: {
    port: 5273,
    proxy: {
      '/api': 'http://127.0.0.1:8082',
      '/.well-known': 'http://127.0.0.1:8082',
    },
  },
})
