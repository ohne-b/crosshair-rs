import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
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

test('the showcase handoff clears the fragment and offers only a Discord preset', () => {
  const page = readFileSync(new URL('../public/try.html', import.meta.url), 'utf8');
  const script = page.split('<script>')[1].split('</script>')[0];
  const path = '123/456/a-shared-mint.json?ex=65d903de&is=65c68ede&hm=' + 'a'.repeat(64) + '&';
  const url = 'https://cdn.discordapp.com/attachments/' + path;
  for (const link of [url, url.replace('.com/', '.com.evil/'), url + '&extra', url.replace('123', '..'), '']) {
    const calls = [];
    runInNewContext(script, {
      location: { hash: '#' + link, pathname: '/try.html', assign: href => calls.push(href) },
      history: { replaceState: (_, __, value) => calls.push(value) },
      document: {
        createElement: () => ({}),
        querySelector: () => ({ replaceChildren: a => calls.push(a.href) }),
      },
    });
    const target = 'crosshair-rs://try/' + path;
    assert.deepEqual(calls, link === url ? ['/try.html', target, target] : ['/try.html']);
  }
});
