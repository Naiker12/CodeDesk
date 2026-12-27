// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import * as DialogPrimitive from '@radix-ui/react-dialog';
import { X } from 'lucide-react';
import type { ReactNode } from 'react';
const isComboboxPopupTarget = (target: EventTarget | null) =>
  target instanceof Element && Boolean(target.closest('[data-slot="combobox-positioner"], [data-slot="combobox-content"]'));

export function Dialog({ open, onOpenChange, title, description, children, className = '' }: { open: boolean; onOpenChange: (open: boolean) => void; title: string; description: string; children: ReactNode; className?: string }) {
  return <DialogPrimitive.Root open={open} onOpenChange={onOpenChange}><DialogPrimitive.Portal><DialogPrimitive.Overlay className="dialog-overlay"/><DialogPrimitive.Content className={`dialog-content dotted ${className}`} onPointerDownOutside={event => { if (isComboboxPopupTarget(event.target)) event.preventDefault(); }} onInteractOutside={event => { if (isComboboxPopupTarget(event.target)) event.preventDefault(); }} onEscapeKeyDown={event => { if (document.querySelector('[data-slot="combobox-content"][data-open]')) event.preventDefault(); }}><div className="dialog-body"><DialogPrimitive.Title className="dialog-title">{title}</DialogPrimitive.Title><DialogPrimitive.Description className="dialog-description">{description}</DialogPrimitive.Description>{children}</div><DialogPrimitive.Close className="dialog-close" aria-label="Cerrar"><X size={18}/></DialogPrimitive.Close></DialogPrimitive.Content></DialogPrimitive.Portal></DialogPrimitive.Root>;
}
