import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { homedir } from 'node:os';
import { resolve } from 'node:path';
import { gzipSync } from 'node:zlib';
import { renderNotices } from '../../scripts/generate-notices.mjs';

// The web renderer has its own lockfile. Allow Cargo to sync local crate
// versions when the desktop app is released, then build the resolved graph.
const { packages } = JSON.parse(execFileSync('cargo', [
  'metadata', '--format-version', '1', '--manifest-path', 'demo/Cargo.toml',
  '--filter-platform', 'wasm32-unknown-unknown',
], { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 }));

// Keep absolute paths out of panic messages embedded in the public module.
const paths = [homedir(), resolve('..')].map((path) => '--remap-path-prefix=' + path + '=/src');
const require = createRequire(import.meta.url);
execFileSync(process.execPath, [
  require.resolve('wasm-pack/run.js'),
  'build', 'demo', '--release', '--target', 'web', '--out-name', 'editor',
  '--no-pack', '--locked',
], {
  stdio: 'inherit',
  env: {
    ...process.env,
    EDITOR_VERSION: packages.find(pkg => pkg.name === 'crosshair-core').version,
    CARGO_ENCODED_RUSTFLAGS: [process.env.CARGO_ENCODED_RUSTFLAGS, ...paths]
      .filter(Boolean).join('\x1f'),
  },
});

// GitHub Pages can serve WASM without compression.
const module = 'demo/pkg/editor_bg.wasm';
writeFileSync(module + '.gz', gzipSync(readFileSync(module)));

// Reuse the repository's license collector with a browser-specific heading.
const overrides = JSON.parse(readFileSync('../scripts/license-overrides.json', 'utf8'));
// Metadata includes optional backends. Only ship notices for the actual build graph.
const tree = execFileSync('cargo', [
  'tree', '--manifest-path', 'demo/Cargo.toml', '--locked', '--target', 'wasm32-unknown-unknown',
  '--edges', 'normal,build', '--prefix', 'none', '--format', '{p}',
], { encoding: 'utf8' });
const compiled = new Set(tree.split(/\r?\n/).map(line => line.split(' ').slice(0, 2).join(' ')));
const dependencies = packages.filter(pkg => pkg.source && compiled.has(pkg.name + ' v' + pkg.version));
const keys = new Set(dependencies.map(pkg => pkg.name + '@' + pkg.version));
const notices = renderNotices(dependencies, Object.fromEntries(
  Object.entries(overrides).filter(([key]) => keys.has(key))
));
writeFileSync('demo/pkg/notices.txt', '# Editor WebAssembly dependencies\n' +
  notices.slice(notices.indexOf('\n## ')));
