// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useMemo, useRef, useState } from 'react';
import {
  DOWNLOAD_GROUPS,
  ANDROID_DOWNLOAD_GROUP,
  RELEASE_TAG_URL,
  type DownloadGroup,
  type DownloadOption,
} from '../../data/content';

const LATEST_RELEASE_API_URL =
  'https://api.github.com/repos/Naiker12/CodeDesk/releases/latest';
const ALLOWED_DL_PREFIX =
  'https://github.com/Naiker12/CodeDesk/releases/download/';
const ALLOWED_HTML_PREFIX =
  'https://github.com/Naiker12/CodeDesk/releases/';
const CACHE_KEY = 'codedesk-gh-release-v1';
const CACHE_TTL_MS = 10 * 60 * 1000;
const REQUEST_TIMEOUT_MS = 5000;

export interface ReleaseAsset {
  name: string;
  size: number;
  url: string;
}

export interface ReleaseInfo {
  tagName: string;
  htmlUrl: string;
  assets: readonly ReleaseAsset[];
}

interface CachedRelease {
  release: ReleaseInfo;
  fetchedAt: number;
}

const FALLBACK_ASSETS: readonly ReleaseAsset[] = [
  {
    name: 'CodeDesk_0.1.0_x64-setup.exe',
    size: 8320266,
    url: `${ALLOWED_DL_PREFIX}v0.1.0/CodeDesk_0.1.0_x64-setup.exe`,
  },
  {
    name: 'CodeDesk_0.1.0_x64_en-US.msi',
    size: 11522048,
    url: `${ALLOWED_DL_PREFIX}v0.1.0/CodeDesk_0.1.0_x64_en-US.msi`,
  },
  {
    name: 'CodeDesk-v0.1.0-portable-windows-x64.zip',
    size: 11624664,
    url: `${ALLOWED_DL_PREFIX}v0.1.0/CodeDesk-v0.1.0-portable-windows-x64.zip`,
  },
  {
    name: 'codedesk-rendezvous-v0.1.0-x86_64-pc-windows-msvc.exe',
    size: 685568,
    url: `${ALLOWED_DL_PREFIX}v0.1.0/codedesk-rendezvous-v0.1.0-x86_64-pc-windows-msvc.exe`,
  },
  {
    name: 'codedesk-rendezvous-v0.1.0-x86_64-unknown-linux-gnu.tar.gz',
    size: 380093,
    url: `${ALLOWED_DL_PREFIX}v0.1.0/codedesk-rendezvous-v0.1.0-x86_64-unknown-linux-gnu.tar.gz`,
  },
  {
    name: 'codedesk-rendezvous-v0.1.0-aarch64-apple-darwin.tar.gz',
    size: 335988,
    url: `${ALLOWED_DL_PREFIX}v0.1.0/codedesk-rendezvous-v0.1.0-aarch64-apple-darwin.tar.gz`,
  },
  {
    name: 'SHA256SUMS.txt',
    size: 663,
    url: `${ALLOWED_DL_PREFIX}v0.1.0/SHA256SUMS.txt`,
  },
];

export const FALLBACK_RELEASE: ReleaseInfo = {
  tagName: 'v0.1.0',
  htmlUrl: RELEASE_TAG_URL,
  assets: FALLBACK_ASSETS,
};

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '';
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }
  if (bytes >= 1024) {
    return `${Math.round(bytes / 1024)} KB`;
  }
  return `${bytes} B`;
}

function parseReleasePayload(raw: unknown): ReleaseInfo | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as {
    tag_name?: unknown;
    tagName?: unknown;
    html_url?: unknown;
    htmlUrl?: unknown;
    assets?: unknown;
  };
  const tagName = typeof obj.tag_name === 'string' ? obj.tag_name : obj.tagName;
  const htmlUrl = typeof obj.html_url === 'string' ? obj.html_url : obj.htmlUrl;
  if (
    typeof tagName !== 'string' ||
    !/^v\d+\.\d+\.\d+([-.][A-Za-z0-9.]+)?$/.test(tagName) ||
    typeof htmlUrl !== 'string' ||
    !htmlUrl.startsWith(ALLOWED_HTML_PREFIX) ||
    !Array.isArray(obj.assets)
  ) {
    return null;
  }

  const assets: ReleaseAsset[] = [];
  for (const entry of obj.assets) {
    if (!entry || typeof entry !== 'object') continue;
    const item = entry as {
      name?: unknown;
      size?: unknown;
      browser_download_url?: unknown;
      url?: unknown;
    };
    const url =
      typeof item.browser_download_url === 'string'
        ? item.browser_download_url
        : item.url;
    if (
      typeof item.name !== 'string' ||
      !item.name ||
      typeof item.size !== 'number' ||
      !Number.isFinite(item.size) ||
      item.size < 0 ||
      typeof url !== 'string' ||
      !url.startsWith(ALLOWED_DL_PREFIX)
    ) {
      continue;
    }
    assets.push({ name: item.name, size: item.size, url });
  }

  if (assets.length === 0) return null;
  return { tagName, htmlUrl, assets };
}

function readBuildSnapshot(): ReleaseInfo | null {
  const raw = import.meta.env.VITE_LATEST_RELEASE;
  if (!raw) return null;
  try {
    return parseReleasePayload(JSON.parse(raw));
  } catch {
    return null;
  }
}

function readCache(): CachedRelease | null {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { release?: unknown; fetchedAt?: unknown };
    const release = parseReleasePayload(parsed.release);
    if (
      !release ||
      typeof parsed.fetchedAt !== 'number' ||
      !Number.isFinite(parsed.fetchedAt)
    ) {
      return null;
    }
    return { release, fetchedAt: parsed.fetchedAt };
  } catch {
    return null;
  }
}

function writeCache(release: ReleaseInfo, fetchedAt: number) {
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify({ release, fetchedAt }));
  } catch {
    // Ignore storage quota or privacy-mode errors.
  }
}

interface ClassifiedOption {
  group: 'windows' | 'linux' | 'macos' | 'android' | 'extras';
  order: number;
  option: DownloadOption;
}

function classifyAsset(asset: ReleaseAsset): ClassifiedOption {
  const lower = asset.name.toLowerCase();
  const size = formatBytes(asset.size);
  const id = `asset-${lower.replace(/[^a-z0-9]+/g, '-')}`;

  if (lower.endsWith('.apk')) {
    return {
      group: 'android',
      order: 10,
      option: {
        id, label: 'App Android (.apk)', fileName: asset.name, size,
        badge: 'APK', icon: 'android', action: 'download', href: asset.url,
        keywords: `android apk telefono movil instalar ${lower}`,
      },
    };
  }

  if (lower.includes('sha256') && lower.endsWith('.txt')) {
    return {
      group: 'extras',
      order: 10,
      option: {
        id,
        label: 'Sumas de verificación SHA-256',
        fileName: asset.name,
        size,
        badge: 'Hash',
        icon: 'hash',
        action: 'download',
        href: asset.url,
        keywords: `sha256 checksum hash integridad verificar seguridad txt ${lower}`,
      },
    };
  }

  if (lower.includes('rendezvous')) {
    if (lower.includes('windows') || lower.endsWith('.exe')) {
      return {
        group: 'windows',
        order: 40,
        option: {
          id,
          label: 'Servidor rendezvous (.exe)',
          fileName: asset.name,
          size,
          badge: 'CLI',
          icon: 'windows',
          action: 'download',
          href: asset.url,
          keywords: `windows servidor rendezvous cli selfhost exe ${lower}`,
        },
      };
    }
    if (lower.includes('linux')) {
      return {
        group: 'linux',
        order: 30,
        option: {
          id,
          label: 'Servidor rendezvous (.tar.gz)',
          fileName: asset.name,
          size,
          badge: 'CLI',
          icon: 'linux',
          action: 'download',
          href: asset.url,
          keywords: `linux ubuntu debian x64 servidor rendezvous cli docker tar gz ${lower}`,
        },
      };
    }
    if (lower.includes('darwin') || lower.includes('apple') || lower.includes('macos')) {
      return {
        group: 'macos',
        order: 30,
        option: {
          id,
          label: 'Servidor rendezvous (.tar.gz)',
          fileName: asset.name,
          size,
          badge: 'CLI',
          icon: 'macos',
          action: 'download',
          href: asset.url,
          keywords: `macos mac apple silicon arm64 m1 m2 m3 servidor rendezvous cli tar gz ${lower}`,
        },
      };
    }
  }

  if (lower.endsWith('-setup.exe') || (lower.endsWith('.exe') && lower.includes('codedesk'))) {
    return {
      group: 'windows',
      order: 10,
      option: {
        id,
        label: 'Instalador NSIS (.exe)',
        fileName: asset.name,
        size,
        badge: 'Recomendado',
        recommended: true,
        icon: 'windows',
        action: 'download',
        href: asset.url,
        keywords: `windows win64 nsis exe setup instalador recomendado pc escritorio ${lower}`,
      },
    };
  }

  if (lower.endsWith('.msi')) {
    return {
      group: 'windows',
      order: 20,
      option: {
        id,
        label: 'Instalador MSI (.msi)',
        fileName: asset.name,
        size,
        icon: 'windows',
        action: 'download',
        href: asset.url,
        keywords: `windows win64 msi empresa instalador pc escritorio ${lower}`,
      },
    };
  }

  if (lower.includes('portable') && lower.endsWith('.zip')) {
    return {
      group: 'windows',
      order: 30,
      option: {
        id,
        label: 'Versión portable (.zip)',
        fileName: asset.name,
        size,
        badge: 'Sin instalar',
        icon: 'windows',
        action: 'download',
        href: asset.url,
        keywords: `windows win64 portable zip usb sin instalacion ${lower}`,
      },
    };
  }

  if (lower.endsWith('.appimage') || lower.endsWith('.deb') || lower.endsWith('.rpm')) {
    const ext = lower.slice(lower.lastIndexOf('.'));
    return {
      group: 'linux',
      order: 10,
      option: {
        id,
        label: `App Linux (${ext})`,
        fileName: asset.name,
        size,
        badge: 'Escritorio',
        icon: 'linux',
        action: 'download',
        href: asset.url,
        keywords: `linux escritorio app ${ext} ${lower}`,
      },
    };
  }

  if (lower.endsWith('.dmg')) {
    return {
      group: 'macos',
      order: 10,
      option: {
        id,
        label: 'Instalador macOS (.dmg)',
        fileName: asset.name,
        size,
        badge: 'Escritorio',
        icon: 'macos',
        action: 'download',
        href: asset.url,
        keywords: `macos mac apple dmg instalador escritorio ${lower}`,
      },
    };
  }

  return {
    group: 'extras',
    order: 20,
    option: {
      id,
      label: asset.name,
      fileName: 'Archivo del release',
      size,
      icon: 'github',
      action: 'download',
      href: asset.url,
      keywords: `archivo release ${lower}`,
    },
  };
}

export function buildDownloadGroups(release: ReleaseInfo): readonly DownloadGroup[] {
  if (!release.assets.length) return DOWNLOAD_GROUPS;

  const buckets: Record<'windows' | 'linux' | 'macos' | 'android' | 'extras', ClassifiedOption[]> = {
    windows: [],
    linux: [],
    macos: [],
    android: [],
    extras: [],
  };

  for (const asset of release.assets) {
    const classified = classifyAsset(asset);
    buckets[classified.group].push(classified);
  }

  const sortBucket = (items: ClassifiedOption[]) =>
    items.sort((a, b) => a.order - b.order).map(item => item.option);

  const windowsItems = sortBucket(buckets.windows);
  const linuxItems = sortBucket(buckets.linux);
  const macosItems = sortBucket(buckets.macos);
  const androidItems = sortBucket(buckets.android);
  const extrasItems = sortBucket(buckets.extras);

  extrasItems.push(
    {
      id: 'jump-downloads',
      label: 'Ir a la sección de descargas',
      fileName: 'Matriz de plataformas y estado',
      icon: 'scroll',
      action: 'scroll',
      href: '#descargas',
      keywords: 'seccion matriz todas plataformas android ios ver descargas',
    },
    {
      id: 'github-release',
      label: `Ver release ${release.tagName} en GitHub`,
      fileName: 'Notas de versión y binarios',
      icon: 'github',
      action: 'external',
      href: release.htmlUrl,
      keywords: `github release ${release.tagName} notas changelog`,
    },
  );

  const groups: DownloadGroup[] = [];
  groups.push(androidItems.length > 0
    ? { id: 'android', label: 'Android · APK', items: androidItems }
    : ANDROID_DOWNLOAD_GROUP);
  if (windowsItems.length > 0) {
    groups.push({ id: 'windows', label: 'Windows x64 · App completa', items: windowsItems });
  }
  if (linuxItems.length > 0) {
    const hasGui = linuxItems.some(i => i.badge === 'Escritorio');
    groups.push({
      id: 'linux',
      label: hasGui ? 'Linux x86_64 · App y servidor' : 'Linux x86_64 · Servidor',
      items: linuxItems,
    });
  }
  if (macosItems.length > 0) {
    const hasGui = macosItems.some(i => i.badge === 'Escritorio');
    groups.push({
      id: 'macos',
      label: hasGui ? 'macOS arm64 · App y servidor' : 'macOS arm64 · Servidor',
      items: macosItems,
    });
  }
  groups.push({ id: 'extras', label: 'Verificación y más', items: extrasItems });

  return groups;
}

const BUILD_SNAPSHOT = readBuildSnapshot();

/**
 * Resolves the latest non-prerelease GitHub Release automatically:
 * 1. Fresh localStorage cache (10 min TTL).
 * 2. Build-time snapshot injected by GitHub Pages on `release: [published]`.
 * 3. Live GitHub REST API refresh (`GET /releases/latest`) with safe fallback.
 */
export function useLatestRelease() {
  const initialCache = readCache();
  const initialRelease = (() => {
    if (initialCache && Date.now() - initialCache.fetchedAt < CACHE_TTL_MS) {
      return initialCache.release;
    }
    return BUILD_SNAPSHOT ?? initialCache?.release ?? FALLBACK_RELEASE;
  })();

  const [release, setRelease] = useState<ReleaseInfo>(initialRelease);
  const lastFetchRef = useRef<number>(
    initialCache && Date.now() - initialCache.fetchedAt < CACHE_TTL_MS
      ? initialCache.fetchedAt
      : 0,
  );
  const inFlightRef = useRef(false);

  useEffect(() => {
    const now = Date.now();
    if (inFlightRef.current || now - lastFetchRef.current < CACHE_TTL_MS) {
      return;
    }
    inFlightRef.current = true;
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);

    (async () => {
      try {
        const response = await fetch(LATEST_RELEASE_API_URL, {
          headers: { Accept: 'application/vnd.github+json' },
          signal: controller.signal,
        });
        if (!response.ok) return;
        const parsed = parseReleasePayload(await response.json());
        if (!parsed) return;
        lastFetchRef.current = Date.now();
        writeCache(parsed, lastFetchRef.current);
        setRelease(parsed);
      } catch {
        // Keep snapshot / cached / fallback release silently.
      } finally {
        window.clearTimeout(timer);
        inFlightRef.current = false;
      }
    })();
  }, []);

  const groups = useMemo(() => buildDownloadGroups(release), [release]);

  return { release, groups };
}
