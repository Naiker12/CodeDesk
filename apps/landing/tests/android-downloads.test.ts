// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
import { describe, expect, it } from 'vitest';
import { ANDROID_APK_URL } from '../src/data/content';
import { buildDownloadGroups, FALLBACK_RELEASE } from '../src/shared/lib/useLatestRelease';

describe('Android download availability', () => {
  it('keeps a public APK download when a desktop release has no Android asset', () => {
    const android = buildDownloadGroups(FALLBACK_RELEASE).find(group => group.id === 'android');
    expect(android?.items).toHaveLength(1);
    expect(android?.items[0]).toMatchObject({ action: 'download', href: ANDROID_APK_URL });
  });

  it('replaces the pinned APK fallback with the actual release APK', () => {
    const url = 'https://github.com/Naiker12/CodeDesk/releases/download/v0.3.0/CodeDesk-arm64.apk';
    const groups = buildDownloadGroups({ tagName: 'v0.3.0', htmlUrl: FALLBACK_RELEASE.htmlUrl,
      assets: [{ name: 'CodeDesk-arm64.apk', size: 12345678, url }] });
    const android = groups.find(group => group.id === 'android');
    expect(android?.items).toHaveLength(1);
    expect(android?.items[0]).toMatchObject({ action: 'download', icon: 'android', href: url });
    expect(groups.find(group => group.id === 'extras')?.items.some(item => item.fileName.endsWith('.apk'))).toBe(false);
  });
});
