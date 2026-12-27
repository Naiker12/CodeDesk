// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

export function WindowsIcon({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M2 3.8 10.6 2.6v8.3H2V3.8Zm9.6-1.3L22 1v9.9H11.6V2.5ZM2 12h8.6v8.4L2 19.2V12Zm9.6 0H22v10l-10.4-1.5V12Z" />
    </svg>
  );
}

export function LinuxIcon({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Zm2.8 5.2a1.1 1.1 0 0 0-.1 1.6l2.3 2-2.3 2a1.1 1.1 0 1 0 1.4 1.6l3.2-2.8a1.1 1.1 0 0 0 0-1.6L8.1 9.2a1.1 1.1 0 0 0-1.3 0Zm5.7 5.2a1.1 1.1 0 0 0 0 2.2h4.6a1.1 1.1 0 0 0 0-2.2h-4.6Z" />
    </svg>
  );
}

export function AppleIcon({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M16.7 12.8c0-2.1 1.7-3.2 1.8-3.3-1-1.4-2.5-1.6-3-1.6-1.3-.1-2.5.8-3.1.8s-1.6-.8-2.7-.7c-1.4 0-2.7.8-3.4 2-1.5 2.5-.4 6.2 1 8.2.7 1 1.5 2.1 2.6 2 1-.1 1.5-.7 2.7-.7s1.6.7 2.7.7c1.1 0 1.8-1 2.5-2 .8-1.1 1.1-2.2 1.1-2.3 0-.1-2.2-.8-2.2-3.1ZM14.6 6.4c.6-.7 1-1.7.9-2.7-.9 0-1.9.6-2.5 1.3-.5.6-1 1.6-.9 2.6 1 .1 1.9-.5 2.5-1.2Z" />
    </svg>
  );
}

export function MobileIcon({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M7 2h10a3 3 0 0 1 3 3v14a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V5a3 3 0 0 1 3-3Zm3.5 16a1 1 0 0 0 0 2h3a1 1 0 1 0 0-2h-3ZM7 5v11h10V5H7Z" />
    </svg>
  );
}

export function GitHubIcon({ size = 18 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M12 2a10 10 0 0 0-3.16 19.49c.5.09.68-.22.68-.48v-1.7c-2.78.6-3.37-1.18-3.37-1.18-.45-1.16-1.11-1.46-1.11-1.46-.91-.62.07-.61.07-.61 1 .07 1.53 1.03 1.53 1.03.89 1.52 2.34 1.08 2.91.83.09-.65.35-1.08.63-1.33-2.22-.25-4.55-1.11-4.55-4.94 0-1.09.39-1.98 1.03-2.68-.1-.25-.45-1.27.1-2.65 0 0 .84-.27 2.75 1.02A9.5 9.5 0 0 1 12 6.84c.85 0 1.7.11 2.5.33 1.91-1.29 2.75-1.02 2.75-1.02.55 1.38.2 2.4.1 2.65.64.7 1.03 1.59 1.03 2.68 0 3.84-2.34 4.68-4.57 4.93.36.31.68.92.68 1.85v2.74c0 .27.18.58.69.48A10 10 0 0 0 12 2Z" />
    </svg>
  );
}

/** Bold solid-fill vector icons echoing Okayish's iconic hero staircase columns. */
export function PillarSolidIcon({ id, size = 40 }: { id: string; size?: number }) {
  switch (id) {
    case 'p2p':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M9.6 13.4a1 1 0 0 1 0-1.4l2.4-2.4a1 1 0 0 1 1.4 1.4l-2.4 2.4a1 1 0 0 1-1.4 0Z" />
          <path d="M7.2 16.8a4.2 4.2 0 0 1 0-6l2-2a4.2 4.2 0 0 1 6 0 1 1 0 0 1-1.4 1.4 2.2 2.2 0 0 0-3.2 0l-2 2a2.2 2.2 0 0 0 3.2 3.2l.8-.8a1 1 0 1 1 1.4 1.4l-.8.8a4.2 4.2 0 0 1-6 0Z" />
          <path d="M16.8 7.2a4.2 4.2 0 0 1 0 6l-2 2a4.2 4.2 0 0 1-6 0 1 1 0 0 1 1.4-1.4 2.2 2.2 0 0 0 3.2 0l2-2a2.2 2.2 0 0 0-3.2-3.2l-.8.8a1 1 0 1 1-1.4-1.4l.8-.8a4.2 4.2 0 0 1 6 0Z" />
        </svg>
      );
    case 'seguridad':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2 4 5.4v5.7c0 5.1 3.4 9.7 8 10.9 4.6-1.2 8-5.8 8-10.9V5.4L12 2Zm-1 13.7L7.5 12.2l1.4-1.4 2.1 2.1 4.3-4.3 1.4 1.4-5.7 5.7Z" />
        </svg>
      );
    case 'audio':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M3 10a2 2 0 0 1 2-2h2.8L12 4.4A1 1 0 0 1 13.6 5.2v13.6a1 1 0 0 1-1.6.8L7.8 16H5a2 2 0 0 1-2-2v-4Zm13.4-2.8a1 1 0 0 1 1.4 0 6.8 6.8 0 0 1 0 9.6 1 1 0 1 1-1.4-1.4 4.8 4.8 0 0 0 0-6.8 1 1 0 0 1 0-1.4Zm2.8-2.6a1 1 0 0 1 1.4 0 10.4 10.4 0 0 1 0 14.8 1 1 0 1 1-1.4-1.4 8.4 8.4 0 0 0 0-12 1 1 0 0 1 0-1.4Z" />
        </svg>
      );
    case 'gpu':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M13.6 2 4.8 13.4a.8.8 0 0 0 .6 1.3h5.4l-1.4 7.3 9.8-11.4a.8.8 0 0 0-.6-1.3h-5.4L13.6 2Z" />
        </svg>
      );
    case 'privado':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M7 9V7a5 5 0 1 1 10 0v2h1.2A2.8 2.8 0 0 1 21 11.8v7.4a2.8 2.8 0 0 1-2.8 2.8H5.8A2.8 2.8 0 0 1 3 19.2v-7.4A2.8 2.8 0 0 1 5.8 9H7Zm2.2 0h5.6V7a2.8 2.8 0 1 0-5.6 0v2Z" />
        </svg>
      );
    case 'archivos':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M3 6.5A2.5 2.5 0 0 1 5.5 4h4.1l2 2.2h6.9A2.5 2.5 0 0 1 21 8.7v8.8a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5v-11Z" />
        </svg>
      );
    default:
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M4 3h16a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Zm0 10h16a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-4a2 2 0 0 1 2-2Zm2.5-6a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4Zm0 10a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4Z" />
        </svg>
      );
  }
}

export function PlusIcon({ size = 18 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" aria-hidden="true">
      <path d="M12 5v14M5 12h14" />
    </svg>
  );
}

export function MinusIcon({ size = 18 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" aria-hidden="true">
      <path d="M5 12h14" />
    </svg>
  );
}

export function StarIcon({ size = 15 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="m12 2.4 2.9 5.88 6.5.94-4.7 4.58 1.11 6.47L12 17.2l-5.81 3.07 1.11-6.47-4.7-4.58 6.5-.94L12 2.4Z" />
    </svg>
  );
}
