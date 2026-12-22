import assert from 'node:assert/strict';
import test from 'node:test';
import { selectDownloads, resolveDownloads } from '../src/lib/releases.ts';
import { releasesPage } from '../src/data/site.ts';

function release(version, day, ...suffixes) {
  return {
    draft: false,
    tag_name: `v${version}`,
    published_at: `2026-12-0${day}T00:00:00Z`,
    assets: suffixes.map(suffix => {
      const name = `crosshair-rs-${version}-${suffix}`;
      return { name, state: 'uploaded', browser_download_url: `${releasesPage}/download/v${version}/${name}` };
    }),
  };
}

test('Windows and Linux packages resolve independently during rollout', () => {
  const windows = release('0.10.0', 2, 'windows-x64-setup.exe');
  const linux = release('0.11.0-rc.1', 1, 'linux-x64.AppImage', 'linux-x64.deb');
  assert.deepEqual(selectDownloads([windows]), { windows: windows.assets[0].browser_download_url });
  assert.deepEqual(selectDownloads([linux, windows]), {
    windows: windows.assets[0].browser_download_url,
    appimage: linux.assets[0].browser_download_url,
    deb: linux.assets[1].browser_download_url,
  });
});

test('missing, draft, mismatched and external assets leave the fallback intact', async () => {
  const invalid = release('0.11.0', 3, 'linux-x64.AppImage', 'linux-x64.deb', 'windows-x64-setup.exe');
  invalid.assets[0].state = 'new';
  invalid.assets[1].browser_download_url = 'https://example.org/package.deb';
  invalid.assets[2].name = 'other.exe';
  assert.deepEqual(selectDownloads([invalid, { ...release('0.12.0', 4, 'linux-x64.deb'), draft: true }]), {});
  assert.deepEqual(await resolveDownloads(async () => new Response(null, { status: 403 })), {});
});
