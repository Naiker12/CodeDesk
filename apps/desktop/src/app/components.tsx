// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useId } from 'react';

export function Brand({ small = false }: { small?: boolean }) { return <span className={`brand ${small ? 'brand-small' : ''}`}><svg viewBox="0 0 32 32" aria-hidden="true"><path d="m8 24 16-16"/><rect x="3" y="19" width="10" height="10" rx="2.6"/><rect x="19" y="3" width="10" height="10" rx="2.6"/><circle cx="16" cy="16" r="3.7"/></svg>{!small && <span>CodeDesk<span className="brand-period">.</span></span>}</span> }
export function Computer({ remote = false, small = false }: { remote?: boolean; small?: boolean }) {
  const uid = useId().replace(/:/g, '');
  const clipId = `screen-clip-${uid}`;
  const sheenId = `screen-sheen-${uid}`;
  return (
    <svg className={`computer ${remote ? 'computer-remote' : 'computer-local'} ${small ? 'computer-small' : ''}`} viewBox="0 0 240 180" fill="none" aria-hidden="true">
      <defs>
        <clipPath id={clipId}>
          <rect x="25" y="20" width="190" height="105" rx="4" />
        </clipPath>
        <linearGradient id={sheenId} x1="0" y1="0" x2="1" y2="0.25">
          <stop offset="0%" stopColor="currentColor" stopOpacity="0" />
          <stop offset="45%" stopColor="currentColor" stopOpacity="0.16" />
          <stop offset="55%" stopColor="currentColor" stopOpacity="0.26" />
          <stop offset="100%" stopColor="currentColor" stopOpacity="0" />
        </linearGradient>
      </defs>
      <rect className="computer-frame" x="15" y="10" width="210" height="137" rx="10" />
      <rect className="computer-screen" x="25" y="20" width="190" height="105" rx="4" />
      <g clipPath={`url(#${clipId})`} className="computer-screen-fx">
        <g className="computer-skeleton">
          <circle cx="38" cy="31" r="1.8" />
          <circle cx="46" cy="31" r="1.8" />
          <circle cx="54" cy="31" r="1.8" />
          <line className="computer-skel-line" x1="33" y1="40" x2="207" y2="40" />
          {remote ? (
            <>
              <circle className="computer-radar-ring" cx="120" cy="74" r="13" />
              <circle className="computer-radar-dot" cx="120" cy="74" r="3" />
              <rect className="computer-skel-bar skel-b" x="78" y="96" width="84" height="5" rx="2.5" />
            </>
          ) : (
            <>
              <rect className="computer-skel-bar skel-a" x="37" y="51" width="66" height="6" rx="3" />
              <rect className="computer-skel-bar skel-b" x="37" y="64" width="118" height="5" rx="2.5" />
              <rect className="computer-skel-bar skel-c" x="37" y="75" width="90" height="5" rx="2.5" />
              <rect className="computer-skel-card skel-b" x="158" y="51" width="44" height="32" rx="4" />
            </>
          )}
        </g>
        <rect className="computer-sheen" x="-95" y="16" width="95" height="114" fill={`url(#${sheenId})`} transform="skewX(-18)" />
        <line className="computer-loader-track" x1="37" y1="113" x2="203" y2="113" />
        <line className="computer-loader-bar" x1="37" y1="113" x2="203" y2="113" />
      </g>
      <path className="computer-stand" d="M15 134h210M99 147l-5 19-14 5v3h80v-3l-14-5-5-19" />
      <circle className="computer-led" cx="120" cy="139" r="1.6" />
    </svg>
  );
}
export function Status({ online }: { online: boolean }) { return <span className={`status ${online ? 'online' : ''}`}><i/>{online ? 'En línea' : 'Desconectado'}</span> }
export function Segments({ options, value, onChange }: { options: string[]; value: string; onChange: (value: string) => void }) { return <div className="segments">{options.map(option => <button key={option} aria-pressed={value === option} className={value === option ? 'selected' : ''} onClick={() => onChange(option)}>{option}</button>)}</div> }

export function PageTitle({ eyebrow, title, description }: { eyebrow?: string; title: string; description?: string }) { return <div className="section-title"><div>{eyebrow && <span className="eyebrow">{eyebrow}</span>}<h1>{title}</h1>{description && <p>{description}</p>}</div></div> }
