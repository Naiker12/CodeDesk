// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useMemo } from 'react';
import qrcode from 'qrcode-generator';

interface QrCodeProps {
  value: string;
  size?: number;
  label?: string;
}

/** Pure offline inline SVG QR code (no external requests, compatible with strict Tauri CSP). */
export function QrCode({ value, size = 168, label = 'Código QR de emparejamiento' }: QrCodeProps) {
  const { modules, count } = useMemo(() => {
    const qr = qrcode(0, 'M');
    qr.addData(value);
    qr.make();
    const count = qr.getModuleCount();
    const rects: string[] = [];
    for (let row = 0; row < count; row++) {
      for (let col = 0; col < count; col++) {
        if (qr.isDark(row, col)) {
          rects.push(`M${col},${row}h1v1h-1z`);
        }
      }
    }
    return { modules: rects.join(''), count };
  }, [value]);

  const quiet = 2;
  const viewBox = `-${quiet} -${quiet} ${count + quiet * 2} ${count + quiet * 2}`;

  return (
    <svg
      className="lan-qr-svg"
      width={size}
      height={size}
      viewBox={viewBox}
      role="img"
      aria-label={label}
      shapeRendering="crispEdges"
    >
      <rect x={-quiet} y={-quiet} width={count + quiet * 2} height={count + quiet * 2} fill="#ffffff" />
      <path d={modules} fill="#080e0b" />
    </svg>
  );
}
