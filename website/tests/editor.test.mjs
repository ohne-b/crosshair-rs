import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { gunzipSync } from 'node:zlib';
import { initSync, Preview } from '../demo/pkg/editor.js';

test('the compressed browser module instantiates with the Slint preview bindings', () => {
  const packed = readFileSync(new URL('../demo/pkg/editor_bg.wasm.gz', import.meta.url));
  const module = gunzipSync(packed);
  assert.deepEqual(module, readFileSync(new URL('../demo/pkg/editor_bg.wasm', import.meta.url)));
  initSync({ module });
  for (const method of ['ready', 'render_scale', 'page']) {
    assert.equal(typeof Preview.prototype[method], 'function');
  }
});
