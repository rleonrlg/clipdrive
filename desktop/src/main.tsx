import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import CameraBubble from './CameraBubble';
import AreaSelector from './AreaSelector';
import './styles.css';

const params = new URLSearchParams(window.location.search);
const view = params.get('view');

const RootComponent =
  view === 'camera' ? CameraBubble : view === 'area' ? AreaSelector : App;

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <RootComponent />
  </StrictMode>
);
