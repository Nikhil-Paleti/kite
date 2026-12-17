import { mount } from 'svelte';
import { appAccent } from 'mica/foundations';
import './styles/app.css';
import App from './App.svelte';

// kite's colour, the blue of its icon.
document.documentElement.style.cssText += appAccent('#0090ff');

mount(App, { target: document.getElementById('app')! });
