import init, { Preview } from '../../demo/pkg/editor';
import packed from '../../demo/pkg/editor_bg.wasm.gz?url';

const desktop = document.querySelector<HTMLElement>('#desktop')!;
const canvas = document.querySelector('canvas')!;
const frame = window.frameElement;
let ui: Preview;

// Size Slint in desktop coordinates, then scale the window and its input surface together.
function resize() {
  const scale = Math.min(1, Math.max(innerWidth, 1) / 1280, Math.max(innerHeight, 1) / 800);
  const width = innerWidth / scale;
  const height = innerHeight / scale;
  Object.assign(desktop.style, {
    width: width + 'px',
    height: height + 'px',
    transform: 'scale(' + scale + ')',
  });
  const density = width <= 1440 && height <= 1000 ? Math.max(devicePixelRatio, 2) : devicePixelRatio;
  canvas.style.setProperty('--resolution', String(density / devicePixelRatio));
  ui?.render_scale(density);
}

Object.assign(window, {
  editorHost: {
    open_url: (url: string) => window.open(url, '_blank', 'noopener,noreferrer'),
    maximize() {
      if (document.fullscreenElement) void document.exitFullscreen();
      else void document.documentElement.requestFullscreen?.();
    },
  },
});

// Keep normal scrolling on the landing page. An active editor gets its own wheel
// events for zoom and scrolling panels until the pointer leaves the window.
let editing = false;
canvas.addEventListener('pointerdown', () => { editing = true; });
canvas.addEventListener('pointerleave', () => { editing = false; });
window.addEventListener('wheel', (event) => {
  if (!frame || document.fullscreenElement || (editing && ui?.page() !== 0)) return;
  event.stopImmediatePropagation();
  const wheel = new WheelEvent('wheel', event);
  if (!parent.dispatchEvent(wheel)) event.preventDefault();
}, { capture: true, passive: false });

async function start() {
  resize();
  if ('DecompressionStream' in window) {
    const response = await fetch(packed);
    if (!response.ok || !response.body) throw new Error('Failed to fetch the editor');
    const bytes = response.headers.get('Content-Encoding') === 'gzip'
      ? response.body
      : response.body.pipeThrough(new DecompressionStream('gzip'));
    await init({
      module_or_path: new Response(bytes, { headers: { 'Content-Type': 'application/wasm' } }),
    });
  } else {
    await init();
  }
  ui = new Preview();
  resize();
  window.addEventListener('resize', resize);
  // Reveal the same-origin frame directly so readiness doesn't depend on
  // the timing of the landing page's scripts.
  const started = performance.now();
  function reveal() {
    if (ui.ready()) {
      requestAnimationFrame(() => frame?.removeAttribute('inert'));
    } else if (performance.now() - started < 15000) {
      requestAnimationFrame(reveal);
    }
  }
  requestAnimationFrame(reveal);
}

canvas.addEventListener('webglcontextlost', () => frame?.setAttribute('inert', ''));
start().catch(error => console.error('Editor unavailable', error));
