import { fileURLToPath } from 'node:url'

import tailwindcss from '@tailwindcss/vite'

/** pdf.js data the PDF viewer loads at run time (spec 044 T038); served under `/pdfjs/`. */
const pdfjs = (folder: string) => ({
  dir: fileURLToPath(
    new URL(`./node_modules/pdfjs-dist/${folder}`, import.meta.url),
  ),
  baseURL: `/pdfjs/${folder}`,
})

// https://nuxt.com/docs/api/configuration/nuxt-config
export default defineNuxtConfig({
  compatibilityDate: '2026-09-09',
  devtools: { enabled: true },
  ssr: false,
  srcDir: 'src/',
  // haex-ui Nuxt layer (`@haex-space/ui`, published from haextension) — provides
  // Shadcn* + Ui* components and the theme tokens. Installed from npm instead of
  // `github:`: c12 re-downloads a `github:` layer into `node_modules/.c12` on every
  // config load, which races between `nuxt dev` forks and `nuxt prepare`.
  // The layer declares its peers; we list them explicitly under `dependencies`
  // below. It ships no i18n: pass translated labels to its components (e.g.
  // `UiInputPassword` `labels`).
  extends: ['@haex-space/ui'],
  build: {
    transpile: ['reka-ui'],
  },
  // Nuxt/Nitro liest den Dev-Port aus `devServer`, NICHT aus `vite.server.port`
  // (letzteres greift nur beim Vite-Preview nach `nuxt build`). Muss mit
  // tauri.conf.json → build.devUrl und security.devCsp synchron bleiben.
  // `tauri android dev` auf einem echten Telefon setzt TAURI_DEV_HOST auf die
  // Adresse dieses Rechners im lokalen Netz (Spec 043 FR-034); im Emulator und
  // am Desktop bleibt es bei localhost (der Emulator erreicht ihn per
  // `adb reverse`).
  devServer: {
    host: process.env.TAURI_DEV_HOST || 'localhost',
    port: 3030,
  },
  alias: {
    '@bindings': '../src/types/bindings',
  },
  modules: [
    '@nuxtjs/i18n',
    '@nuxt/icon',
    '@nuxt/eslint',
    '@pinia/nuxt',
    '@vueuse/nuxt',
  ],
  components: [{ path: '~/components', pathPrefix: true }],
  css: ['~/assets/css/tailwind.css'],
  nitro: {
    publicAssets: [pdfjs('cmaps'), pdfjs('standard_fonts'), pdfjs('wasm')],
    // Nitro 2.14 (Nuxt 4.7) prerenders both `/` and `/index.html`, and both write `index.html` at the
    // same time. The longer page can then outlast the shorter one, and its tail ends up in the file after
    // `</html>`: the web view showed that script text as page text, wide enough to rescale the whole page.
    prerender: { ignore: ['/index.html'] },
  },
  vite: {
    plugins: [tailwindcss()],
    clearScreen: false,
    server: {
      strictPort: true,
      watch: {
        ignored: ['**/src-tauri/**'],
      },
    },
  },
  i18n: {
    restructureDir: 'src/i18n',
    defaultLocale: 'en',
    locales: [
      { code: 'de', file: 'de.json' },
      { code: 'en', file: 'en.json' },
    ],
    strategy: 'no_prefix',
    detectBrowserLanguage: { useCookie: false, fallbackLocale: 'en' },
  },
  icon: {
    mode: 'svg',
    // Every icon ships with the app, so none waits for the network (haex-vault runs offline). The scan
    // also reads `.ts`: the app list, the settings registry and other lookup tables name their icons
    // there, and an icon only named in TypeScript would otherwise be fetched from the iconify API.
    clientBundle: {
      scan: { globInclude: ['**/*.{vue,ts}'] },
      includeCustomCollections: true,
    },
    // Logos of the vendors the model picker names (spec 120, `src/lib/models/providerIcon.ts`).
    customCollections: [
      { prefix: 'haex-brand', dir: './src/assets/brand-icons' },
    ],
    serverBundle: false,
  },
  typescript: {
    strict: true,
  },
})
