import { fileURLToPath } from 'node:url'
import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vitest/config'

// Auauah serves the build from web/dist, embedded in the binary. `npm run
// dev` sends the API calls to an Auauah that runs already.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  server: { proxy: { '/api': process.env.AUAUAH_URL ?? 'http://127.0.0.1:8700' } },
  test: { include: ['src/**/*.test.ts'], environment: 'node' },
})
