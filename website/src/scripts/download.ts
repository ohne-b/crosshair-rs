import { resolveDownloads } from '../lib/releases';

void resolveDownloads().then((downloads) => {
  for (const [kind, url] of Object.entries(downloads)) {
    const link = document.querySelector<HTMLAnchorElement>(`[data-download="${kind}"]`);
    if (!link) continue;
    link.href = url;
    link.removeAttribute('target');
    link.hidden = false;
  }
  const linux = document.querySelector<HTMLElement>('[data-linux]');
  if (downloads.appimage || downloads.deb) {
    if (linux) linux.hidden = false;
    const platforms = document.querySelector<HTMLElement>('[data-platforms]');
    if (platforms) platforms.textContent = 'for Windows and Linux.';
  }
});
