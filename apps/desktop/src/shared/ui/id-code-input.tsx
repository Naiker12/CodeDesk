// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useState, type ChangeEvent, type RefObject } from 'react';
import './id-code-input.css';

const GROUPS = [
  [0, 1, 2],
  [3, 4, 5],
  [6, 7, 8],
] as const;

export function IdCodeInput({
  id,
  value,
  onChange,
  invalid = false,
  ready = false,
  describedBy,
  inputRef,
}: {
  id?: string;
  value: string;
  onChange: (digits: string) => void;
  invalid?: boolean;
  ready?: boolean;
  describedBy?: string;
  inputRef?: RefObject<HTMLInputElement | null>;
}) {
  const [focused, setFocused] = useState(false);
  const [caret, setCaret] = useState(0);

  function syncCaret(el: HTMLInputElement) {
    const pos = el.selectionStart ?? el.value.length;
    setCaret(Math.max(0, Math.min(pos, 8)));
  }

  function handleChange(event: ChangeEvent<HTMLInputElement>) {
    const digits = event.target.value.replace(/\D/g, '').slice(0, 9);
    onChange(digits);
    const nextPos = Math.min(event.target.selectionStart ?? digits.length, digits.length, 8);
    setCaret(nextPos);
  }

  const activeIndex = value.length < 9 ? Math.min(caret, value.length) : Math.min(caret, 8);

  return (
    <div
      className={`id-code-input ${invalid ? 'has-error' : ''} ${ready ? 'is-ready' : ''} ${focused ? 'is-focused' : ''}`}
    >
      <div className="id-code-slots" aria-hidden="true">
        {GROUPS.map((indices, groupIdx) => (
          <div className="id-code-group" key={groupIdx}>
            {indices.map(index => {
              const char = value[index] ?? '';
              const isActive = focused && index === activeIndex;
              const showCaret = isActive && !char;
              return (
                <span
                  key={index}
                  className={`id-code-slot ${char ? 'is-filled' : ''} ${isActive ? 'is-active' : ''}`}
                >
                  {showCaret ? <span className="id-code-caret" /> : char}
                </span>
              );
            })}
          </div>
        ))}
      </div>
      <input
        id={id}
        ref={inputRef}
        className="id-code-native"
        type="text"
        inputMode="numeric"
        autoComplete="off"
        value={value}
        onChange={handleChange}
        onFocus={event => {
          setFocused(true);
          syncCaret(event.currentTarget);
        }}
        onBlur={() => setFocused(false)}
        onSelect={event => syncCaret(event.currentTarget)}
        onKeyUp={event => syncCaret(event.currentTarget)}
        onClick={event => syncCaret(event.currentTarget)}
        aria-describedby={describedBy}
        aria-invalid={invalid}
      />
    </div>
  );
}
