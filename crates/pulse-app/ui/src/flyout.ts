import './styles/fonts.css';
import './styles/tokens.css';
import './styles/app.css';
import { mount } from 'svelte';
import Flyout from './Flyout.svelte';

mount(Flyout, { target: document.getElementById('app')! });
