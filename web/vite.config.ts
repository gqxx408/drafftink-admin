import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// 独立仓库：UI 组件（DtScoreGrid）已自包含在 src/components/，不依赖外部包或父仓库路径。
export default defineConfig({
  plugins: [vue()],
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
