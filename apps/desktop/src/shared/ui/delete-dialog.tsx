// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { Trash2 } from 'lucide-react';
import { Button } from './button';
import { Dialog } from './dialog';
import './delete-dialog.css';

export interface DeleteDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description: string;
  itemName: string;
  itemDetail?: string;
  note?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  busy?: boolean;
  onConfirm: () => void;
}

/**
 * Confirmation dialog for destructive removals across the app.
 * Reuses the exact dotted surface (`.dotted`) with danger-tinted accents and safe Cancel focus.
 */
export function DeleteDialog({
  open,
  onOpenChange,
  title,
  description,
  itemName,
  itemDetail,
  note,
  confirmLabel = 'Eliminar',
  cancelLabel = 'Cancelar',
  busy = false,
  onConfirm,
}: DeleteDialogProps) {
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={title}
      description={description}
      className="delete-dialog"
    >
      <div className="delete-dialog-header" aria-hidden="true">
        <span className="delete-dialog-icon">
          <Trash2 size={18} strokeWidth={1.9} />
        </span>
        <span className="delete-dialog-badge">Confirmación requerida</span>
      </div>

      <div className="delete-dialog-target">
        <strong>{itemName}</strong>
        {itemDetail && <code>{itemDetail}</code>}
      </div>

      {note && <p className="delete-dialog-note">{note}</p>}

      <div className="dialog-actions">
        <Button
          type="button"
          variant="outline"
          autoFocus
          disabled={busy}
          onClick={() => onOpenChange(false)}
        >
          {cancelLabel}
        </Button>
        <Button
          type="button"
          variant="destructive"
          disabled={busy}
          onClick={() => {
            onConfirm();
            onOpenChange(false);
          }}
        >
          <Trash2 size={15} />
          {confirmLabel}
        </Button>
      </div>
    </Dialog>
  );
}
