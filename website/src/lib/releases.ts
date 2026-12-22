import { releasesPage } from '../data/site.ts';

export const releasesApi =
  'https://api.github.com/repos/ohne-b/crosshair-rs/releases?per_page=100';

type Asset = {
  name?: unknown;
  state?: unknown;
  browser_download_url?: unknown;
};
type Release = { tag_name?: unknown; draft?: unknown; published_at?: unknown; assets?: unknown };

const packages = {
  windows: 'windows-x64-setup.exe',
  appimage: 'linux-x64.AppImage',
  deb: 'linux-x64.deb',
} as const;

type Downloads = Partial<Record<keyof typeof packages, string>>;

// Include prereleases and pick the newest uploaded asset for each package.
export function selectDownloads(payload: unknown): Downloads {
  const links: Downloads = {};
  if (!Array.isArray(payload)) return links;
  const releases = payload
    .filter(
      (value): value is Release =>
        value !== null &&
        typeof value === 'object' &&
        value.draft === false &&
        typeof value.published_at === 'string' &&
        Number.isFinite(Date.parse(value.published_at)),
    )
    .sort(
      (a, b) =>
        Date.parse(b.published_at as string) -
        Date.parse(a.published_at as string),
    );
  for (const release of releases) {
    if (!Array.isArray(release.assets) || typeof release.tag_name !== 'string') continue;
    const tag = release.tag_name;
    if (!/^v[\w.+-]+$/.test(tag)) continue;
    for (const kind of Object.keys(packages) as (keyof typeof packages)[]) {
      if (links[kind]) continue;
      const name = `crosshair-rs-${tag.slice(1)}-${packages[kind]}`;
      const url = `${releasesPage}/download/${tag}/${name}`;
      if (release.assets.some((asset: Asset | null) =>
        asset?.state === 'uploaded' && asset.name === name && asset.browser_download_url === url
      )) links[kind] = url;
    }
  }
  return links;
}

export async function resolveDownloads(fetcher: typeof fetch = fetch): Promise<Downloads> {
  try {
    const response = await fetcher(releasesApi, {
      headers: { Accept: 'application/vnd.github+json' },
      credentials: 'omit',
      signal: AbortSignal.timeout(6000),
    });
    if (!response.ok) return {};
    return selectDownloads(await response.json());
  } catch {
    return {};
  }
}
