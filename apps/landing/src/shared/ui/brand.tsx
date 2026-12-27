// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

export function Brand({ small = false, markOnly = false }: { small?: boolean; markOnly?: boolean }) {
  return (
    <span className={`brand ${small ? 'brand-small' : ''}`}>
      <svg viewBox="0 0 32 32" aria-hidden="true">
        <path d="m8 24 16-16" />
        <rect x="3" y="19" width="10" height="10" rx="2.6" />
        <rect x="19" y="3" width="10" height="10" rx="2.6" />
        <circle cx="16" cy="16" r="3.7" />
      </svg>
      {!small && !markOnly && (
        <span>
          CodeDesk<span className="brand-period">.</span>
        </span>
      )}
    </span>
  );
}
