// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

/**
 * Reusable photorealistic front-facing laptop mockup backed by the transparent
 * `laptop-front.webp` frame (derived from user-provided `laptop-realistic.zip`).
 */
export function LaptopFrame({
  src,
  alt,
  className = '',
}: {
  src: string;
  alt: string;
  className?: string;
}) {
  return (
    <div className={`laptop-frame ${className}`}>
      <div className="laptop-screen-slot">
        <img src={src} alt={alt} className="laptop-screen-img" />
      </div>
      <img
        src="./mockups/laptop-front.webp"
        alt=""
        aria-hidden="true"
        className="laptop-shell-img"
      />
    </div>
  );
}
