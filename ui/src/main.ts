import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';

const target = document.getElementById('app');
if (!target) {
  throw new Error('index.html is missing the #app element');
}

/** In `npm run dev` without a Tauri host, use the in-memory mock (plan 9.4). */
async function start(el: HTMLElement): Promise<void> {
  if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
    const [{ setBackend }, { mockBackend }] = await Promise.all([import('./lib/api'), import('./lib/mock')]);
    setBackend(mockBackend({ empty: new URLSearchParams(location.search).has('empty') }));
  }
  mount(App, { target: el });
}

void start(target);
