// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { Combobox as ComboboxPrimitive } from '@base-ui/react/combobox';
import { Check, ChevronDown, Search, X } from 'lucide-react';
import * as React from 'react';
import { cn } from '../lib/utils';

const Combobox = ComboboxPrimitive.Root;

const ComboboxTrigger = React.forwardRef<
  HTMLButtonElement,
  React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.Trigger>
>(({ className, ...props }, ref) => (
  <ComboboxPrimitive.Trigger
    ref={ref}
    data-slot="combobox-trigger"
    className={cn('cd-combobox-trigger', className)}
    {...props}
  />
));
ComboboxTrigger.displayName = 'ComboboxTrigger';

const ComboboxIcon = React.forwardRef<
  HTMLSpanElement,
  React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.Icon>
>(({ className, children, ...props }, ref) => (
  <ComboboxPrimitive.Icon
    ref={ref}
    data-slot="combobox-icon"
    className={cn('cd-combobox-chevron', className)}
    {...props}
  >
    {children ?? <ChevronDown size={15} strokeWidth={2.8} aria-hidden="true" />}
  </ComboboxPrimitive.Icon>
));
ComboboxIcon.displayName = 'ComboboxIcon';

interface ComboboxInputProps
  extends React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.Input> {
  showClear?: boolean;
  onClear?: () => void;
}

const ComboboxInput = React.forwardRef<HTMLInputElement, ComboboxInputProps>(
  ({ className, showClear = false, onClear, ...props }, ref) => {
    const innerRef = React.useRef<HTMLInputElement | null>(null);
    const setRefs = React.useCallback(
      (node: HTMLInputElement | null) => {
        innerRef.current = node;
        if (typeof ref === 'function') ref(node);
        else if (ref) ref.current = node;
      },
      [ref],
    );

    return (
      <div className="cd-combobox-input-wrap" data-slot="combobox-input-wrapper">
        <Search size={16} strokeWidth={2.5} className="cd-combobox-search-icon" aria-hidden="true" />
        <ComboboxPrimitive.Input
          ref={setRefs}
          data-slot="combobox-input"
          className={cn('cd-combobox-input', className)}
          {...props}
        />
        {showClear && onClear && (
          <button
            type="button"
            data-slot="combobox-clear"
            className="cd-combobox-clear"
            aria-label="Limpiar búsqueda"
            onClick={() => {
              onClear();
              innerRef.current?.focus();
            }}
          >
            <X size={14} strokeWidth={2.6} aria-hidden="true" />
          </button>
        )}
      </div>
    );
  },
);
ComboboxInput.displayName = 'ComboboxInput';

interface ComboboxContentProps
  extends React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.Popup> {
  side?: 'top' | 'bottom' | 'left' | 'right';
  sideOffset?: number;
  align?: 'start' | 'center' | 'end';
  alignOffset?: number;
}

const ComboboxContent = React.forwardRef<HTMLDivElement, ComboboxContentProps>(
  (
    {
      className,
      children,
      side = 'bottom',
      sideOffset = 10,
      align = 'center',
      alignOffset = 0,
      ...props
    },
    ref,
  ) => (
    <ComboboxPrimitive.Portal>
      <ComboboxPrimitive.Positioner
        side={side}
        sideOffset={sideOffset}
        align={align}
        alignOffset={alignOffset}
        collisionPadding={12}
        className="cd-combobox-positioner"
      >
        <ComboboxPrimitive.Popup
          ref={ref}
          data-slot="combobox-content"
          className={cn('cd-combobox-content', className)}
          {...props}
        >
          {children}
        </ComboboxPrimitive.Popup>
      </ComboboxPrimitive.Positioner>
    </ComboboxPrimitive.Portal>
  ),
);
ComboboxContent.displayName = 'ComboboxContent';

const ComboboxEmpty = React.forwardRef<
  HTMLDivElement,
  React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.Empty>
>(({ className, ...props }, ref) => (
  <ComboboxPrimitive.Empty
    ref={ref}
    data-slot="combobox-empty"
    className={cn('cd-combobox-empty', className)}
    {...props}
  />
));
ComboboxEmpty.displayName = 'ComboboxEmpty';

const ComboboxList = React.forwardRef<
  HTMLDivElement,
  React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.List>
>(({ className, ...props }, ref) => (
  <ComboboxPrimitive.List
    ref={ref}
    data-slot="combobox-list"
    className={cn('cd-combobox-list', className)}
    {...props}
  />
));
ComboboxList.displayName = 'ComboboxList';

const ComboboxGroup = React.forwardRef<
  HTMLDivElement,
  React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.Group>
>(({ className, ...props }, ref) => (
  <ComboboxPrimitive.Group
    ref={ref}
    data-slot="combobox-group"
    className={cn('cd-combobox-group', className)}
    {...props}
  />
));
ComboboxGroup.displayName = 'ComboboxGroup';

const ComboboxLabel = React.forwardRef<
  HTMLDivElement,
  React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.GroupLabel>
>(({ className, ...props }, ref) => (
  <ComboboxPrimitive.GroupLabel
    ref={ref}
    data-slot="combobox-label"
    className={cn('cd-combobox-label', className)}
    {...props}
  />
));
ComboboxLabel.displayName = 'ComboboxLabel';

const ComboboxCollection = ComboboxPrimitive.Collection;

const ComboboxSeparator = React.forwardRef<
  HTMLDivElement,
  React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.Separator>
>(({ className, ...props }, ref) => (
  <ComboboxPrimitive.Separator
    ref={ref}
    data-slot="combobox-separator"
    className={cn('cd-combobox-separator', className)}
    {...props}
  />
));
ComboboxSeparator.displayName = 'ComboboxSeparator';

const ComboboxItem = React.forwardRef<
  HTMLDivElement,
  React.ComponentPropsWithoutRef<typeof ComboboxPrimitive.Item> & {
    showIndicator?: boolean;
  }
>(({ className, children, showIndicator = false, ...props }, ref) => (
  <ComboboxPrimitive.Item
    ref={ref}
    data-slot="combobox-item"
    className={cn('cd-combobox-item', className)}
    {...props}
  >
    {children}
    {showIndicator && (
      <ComboboxPrimitive.ItemIndicator className="cd-combobox-indicator">
        <Check size={14} strokeWidth={3} aria-hidden="true" />
      </ComboboxPrimitive.ItemIndicator>
    )}
  </ComboboxPrimitive.Item>
));
ComboboxItem.displayName = 'ComboboxItem';

export {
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
  ComboboxSeparator,
  ComboboxTrigger,
};
