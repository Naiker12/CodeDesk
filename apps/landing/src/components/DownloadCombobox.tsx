// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { ArrowDown, ArrowUpRight, Download, ShieldCheck } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import {
  type DownloadGroup,
  type DownloadOption,
} from '../data/content';
import { Button, type ButtonProps } from '../shared/ui/button';
import {
  Combobox,
  ComboboxCollection,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxGroup,
  ComboboxIcon,
  ComboboxInput,
  ComboboxItem,
  ComboboxLabel,
  ComboboxList,
  ComboboxTrigger,
} from '../shared/ui/combobox';
import { AppleIcon, GitHubIcon, LinuxIcon, MobileIcon, WindowsIcon } from '../shared/ui/icons';

function optionIcon(kind: DownloadOption['icon']) {
  if (kind === 'windows') return <WindowsIcon size={16} />;
  if (kind === 'linux') return <LinuxIcon size={16} />;
  if (kind === 'macos') return <AppleIcon size={16} />;
  if (kind === 'android') return <MobileIcon size={16} />;
  if (kind === 'hash') return <ShieldCheck size={16} strokeWidth={2.4} />;
  if (kind === 'scroll') return <ArrowDown size={16} strokeWidth={2.6} />;
  return <GitHubIcon size={16} />;
}

function optionTrailingIcon(action: DownloadOption['action']) {
  if (action === 'download') return <Download size={14} strokeWidth={2.5} aria-hidden="true" />;
  if (action === 'scroll') return <ArrowDown size={14} strokeWidth={2.5} aria-hidden="true" />;
  return <ArrowUpRight size={14} strokeWidth={2.5} aria-hidden="true" />;
}

function runDownloadOption(option: DownloadOption) {
  if (option.action === 'scroll') {
    const target = document.querySelector(option.href);
    target?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    return;
  }

  const anchor = document.createElement('a');
  anchor.href = option.href;
  anchor.rel = 'noopener noreferrer';
  if (option.action === 'external') {
    anchor.target = '_blank';
  }
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
}

export interface DownloadComboboxProps {
  label: string;
  tagName: string;
  groups: readonly DownloadGroup[];
  size?: ButtonProps['size'];
  variant?: ButtonProps['variant'];
  className?: string;
  align?: 'start' | 'center' | 'end';
  side?: 'top' | 'bottom';
  triggerIconSize?: number;
  triggerIcon?: ReactNode;
  subtitle?: string;
  searchPlaceholder?: string;
  showFooterLink?: boolean;
}

/**
 * Popup Combobox (built on @base-ui/react) exposing every real release
 * download ordered and grouped by platform, with instant search filtering.
 */
export function DownloadCombobox({
  label,
  tagName,
  groups,
  size = 'lg',
  variant = 'default',
  className,
  align = 'center',
  side = 'bottom',
  triggerIconSize = 18,
  triggerIcon,
  subtitle = 'Ordenadas por plataforma',
  searchPlaceholder = 'Buscar Android, Windows, Linux, macOS, SHA...',
  showFooterLink = true,
}: DownloadComboboxProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');

  return (
    <Combobox
      items={groups}
      open={open}
      onOpenChange={(nextOpen: boolean) => {
        setOpen(nextOpen);
        if (!nextOpen) setQuery('');
      }}
      inputValue={query}
      onInputValueChange={(val: string) => setQuery(val)}
      autoHighlight
      value={null}
      onValueChange={(selected: DownloadOption | null) => {
        if (!selected) return;
        setOpen(false);
        setQuery('');
        runDownloadOption(selected);
      }}
      itemToStringValue={(item: DownloadOption) => item.id}
      itemToStringLabel={(item: DownloadOption) =>
        `${item.label} ${item.fileName} ${item.keywords}`
      }
    >
      <ComboboxTrigger
        render={<Button type="button" variant={variant} size={size} className={className} />}
      >
        {triggerIcon ?? <WindowsIcon size={triggerIconSize} />}
        <span>{label}</span>
        <ComboboxIcon />
      </ComboboxTrigger>

      <ComboboxContent side={side} align={align}>
        <div className="cd-combobox-head">
          <strong>Descargas {tagName}</strong>
          <span>{subtitle}</span>
        </div>

        <ComboboxInput
          placeholder={searchPlaceholder}
          showClear={query.length > 0}
          onClear={() => setQuery('')}
        />

        <ComboboxEmpty>
          No hay descargas que coincidan con tu búsqueda.
        </ComboboxEmpty>

        <ComboboxList>
          {(group: DownloadGroup) => (
            <ComboboxGroup key={group.id} items={group.items}>
              <ComboboxLabel>{group.label}</ComboboxLabel>
              <ComboboxCollection>
                {(item: DownloadOption) => (
                  <ComboboxItem key={item.id} value={item}>
                    <span className={`cd-dl-icon kind-${item.icon}`}>
                      {optionIcon(item.icon)}
                    </span>
                    <span className="cd-dl-copy">
                      <span className="cd-dl-title">
                        <strong>{item.label}</strong>
                        {item.badge && (
                          <span className={`cd-dl-badge ${item.recommended ? 'is-rec' : ''}`}>
                            {item.badge}
                          </span>
                        )}
                      </span>
                      <small>{item.fileName}</small>
                    </span>
                    <span className="cd-dl-meta">
                      {item.size && <code>{item.size}</code>}
                      {optionTrailingIcon(item.action)}
                    </span>
                  </ComboboxItem>
                )}
              </ComboboxCollection>
            </ComboboxGroup>
          )}
        </ComboboxList>

        <div className="cd-combobox-foot">
          <span>Usa ↑ ↓ para navegar · Enter para elegir</span>
          {showFooterLink && (
            <a
              href="#descargas"
              onClick={() => setOpen(false)}
            >
              Ver matriz completa
              <ArrowDown size={12} strokeWidth={2.6} aria-hidden="true" />
            </a>
          )}
        </div>
      </ComboboxContent>
    </Combobox>
  );
}
