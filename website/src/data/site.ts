const repository = 'https://github.com/ohne-b/crosshair-rs';
export const releasesPage = `${repository}/releases`;

export const site = {
  name: 'crosshair-rs',
  title: 'crosshair-rs — Crosshair overlay for Windows',
  description:
    'Create a custom crosshair, save presets and switch them with a shortcut. Download crosshair-rs for Windows 11.',
  repository,
  discord: 'https://discord.gg/fX5yC8CduV',
  download: releasesPage,
  guide: `${repository}/blob/main/docs/installation.md`,
  issues: `${repository}/issues`,
  license: `${repository}/blob/main/LICENSE.md`,
} as const;
