import './app.css';
import { mount } from 'svelte';
import App from './App.svelte';
import ToastWindow from './lib/components/ToastWindow.svelte';

const isToastView =
  new URLSearchParams(window.location.search).get('view') === 'toast';

const app = mount(isToastView ? ToastWindow : App, {
  target: document.getElementById('app')!
});

export default app;
