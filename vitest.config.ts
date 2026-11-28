import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Test di logica pura (nessun browser, nessun Tauri): `npm test`. Il plugin Svelte serve ai moduli `.svelte.ts` (rune).
// `css.include`: tests/themes.test.ts legge themes.css come testo (`?raw`), che altrimenti in vitest risulta vuoto
export default defineConfig({ plugins: [svelte()], test: { include: ['tests/**/*.test.ts'], css: { include: [/themes\.css/] } } });
