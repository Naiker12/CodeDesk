// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useCallback, useEffect, useRef, useState } from 'react';

const REPO_API_URL = 'https://api.github.com/repos/Naiker12/CodeDesk';
const CACHE_KEY = 'codedesk-gh-stars-v1';
const CACHE_TTL_MS = 10 * 60 * 1000;
const RETURN_COOLDOWN_MS = 15 * 1000;
const REQUEST_TIMEOUT_MS = 5000;

interface CachedStars {
  count: number;
  fetchedAt: number;
}

function readCache(): CachedStars | null {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<CachedStars>;
    if (
      typeof parsed.count === 'number' &&
      Number.isInteger(parsed.count) &&
      parsed.count >= 0 &&
      parsed.count < 10_000_000 &&
      typeof parsed.fetchedAt === 'number' &&
      Number.isFinite(parsed.fetchedAt)
    ) {
      return { count: parsed.count, fetchedAt: parsed.fetchedAt };
    }
    return null;
  } catch {
    return null;
  }
}

function writeCache(count: number, fetchedAt: number) {
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify({ count, fetchedAt }));
  } catch {
    // Ignore storage quota or privacy-mode errors.
  }
}

export function formatStarCount(count: number): string {
  if (count >= 1000) {
    return `${(count / 1000).toFixed(count >= 10_000 ? 0 : 1).replace(/\.0$/, '')}k`;
  }
  return String(count);
}

/**
 * Fetches live repository star count directly from GitHub's public REST API.
 * Uses a 10-minute localStorage TTL cache to respect the 60 req/h unauthenticated
 * IP rate limit, and refreshes smoothly when the user returns after clicking GitHub.
 * Never fabricates fallback numbers when offline or rate-limited.
 */
export function useGitHubStars() {
  const initial = readCache();
  const [stars, setStars] = useState<number | null>(initial?.count ?? null);
  const [bumped, setBumped] = useState(false);
  const lastFetchRef = useRef<number>(initial?.fetchedAt ?? 0);
  const clickedOutRef = useRef(false);
  const inFlightRef = useRef(false);

  const fetchStars = useCallback(async (force = false) => {
    const now = Date.now();
    const minInterval = force ? RETURN_COOLDOWN_MS : CACHE_TTL_MS;
    if (inFlightRef.current || now - lastFetchRef.current < minInterval) {
      return;
    }
    inFlightRef.current = true;
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);

    try {
      const response = await fetch(REPO_API_URL, {
        headers: { Accept: 'application/vnd.github+json' },
        signal: controller.signal,
      });
      if (!response.ok) return;
      const data = (await response.json()) as { stargazers_count?: unknown };
      const count = data.stargazers_count;
      if (
        typeof count === 'number' &&
        Number.isInteger(count) &&
        count >= 0 &&
        count < 10_000_000
      ) {
        lastFetchRef.current = Date.now();
        writeCache(count, lastFetchRef.current);
        setStars(prev => {
          if (prev !== null && count > prev) {
            setBumped(true);
            window.setTimeout(() => setBumped(false), 650);
          }
          return count;
        });
      }
    } catch {
      // Keep cached value (or null) silently on network/timeout/rate-limit errors.
    } finally {
      window.clearTimeout(timer);
      inFlightRef.current = false;
    }
  }, []);

  useEffect(() => {
    void fetchStars(false);

    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        const force = clickedOutRef.current;
        clickedOutRef.current = false;
        void fetchStars(force);
      }
    };
    const onFocus = () => {
      if (clickedOutRef.current) {
        clickedOutRef.current = false;
        void fetchStars(true);
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('focus', onFocus);
    return () => {
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('focus', onFocus);
    };
  }, [fetchStars]);

  const markOutboundClick = useCallback(() => {
    clickedOutRef.current = true;
  }, []);

  return { stars, bumped, markOutboundClick };
}
