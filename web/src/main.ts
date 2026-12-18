import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import { followWindowWidth } from './lib/zoom';

followWindowWidth();

export default mount(App, { target: document.getElementById('app')! });
