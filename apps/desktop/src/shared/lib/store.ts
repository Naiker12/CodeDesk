// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { create } from 'zustand';
import { persist } from 'zustand/middleware';
import { p2pClient } from '../ipc/client';
import {
  contactToDevice,
  deviceToContact,
  historyDtoToEntry,
  storageClient,
} from '../ipc/storage';

export type Mode = 'Control' | 'Solo ver' | 'Archivos';
export type Page = 'Inicio' | 'Contactos' | 'Archivos' | 'Historial' | 'Ajustes';
export interface Device {
  id: string;
  name: string;
  group: string;
  os: string;
  favorite: boolean;
}
export interface HistoryEntry {
  key: string;
  id: string;
  name: string;
  at: string;
  duration: number;
  direction: 'out' | 'in';
  mode: Mode;
}

const VALID_QUALITIES = new Set(['Fluidez', 'Equilibrado', 'Nitidez']);

/** Generates a random 9-digit device ID in 100000000..=999999999 via CSPRNG. */
export function generateLocalId(): string {
  const buf = crypto.getRandomValues(new Uint32Array(1));
  return String(100_000_000 + (buf[0] % 900_000_000));
}

function isValidDeviceId(value: string | null | undefined): value is string {
  return !!value && /^[0-9]{9}$/.test(value) && value !== '000000000';
}

function reportDbError(err: unknown) {
  console.error('Error guardando en SQLite local:', err);
}

interface State {
  page: Page;
  setPage: (page: Page) => void;
  localId: string;
  theme: 'dark' | 'light';
  toggleTheme: () => void;
  devices: Device[];
  addDevice: (device: Device) => void;
  toggleFavorite: (id: string) => void;
  removeDevice: (id: string) => void;
  history: HistoryEntry[];
  addHistory: (entry: HistoryEntry) => void;
  alias: string;
  setAlias: (alias: string) => void;
  quality: string;
  setQuality: (value: string) => void;
  server: string;
  setServer: (value: string) => void;
  allowRelay: boolean;
  setAllowRelay: (enabled: boolean) => void;
  windowsNotifications: boolean;
  setWindowsNotifications: (enabled: boolean) => void;
  inAppToasts: boolean;
  setInAppToasts: (enabled: boolean) => void;
  onboardingDone: boolean;
  setOnboardingDone: (done: boolean) => void;
  storageHydrated: boolean;
  hydrateFromStorage: () => Promise<string | null>;
}

export const useStore = create<State>()(
  persist(
    (set, get) => ({
      page: 'Inicio',
      setPage: page => set({ page }),
      localId: generateLocalId(),
      theme: 'dark',
      toggleTheme: () =>
        set(s => {
          const theme = s.theme === 'dark' ? 'light' : 'dark';
          void storageClient.setSetting('theme', theme).catch(reportDbError);
          return { theme };
        }),
      devices: [],
      addDevice: device => {
        set(s => ({ devices: [...s.devices, device] }));
        void storageClient.upsertContact(deviceToContact(device)).catch(reportDbError);
      },
      toggleFavorite: id => {
        const next = get().devices.map(d => (d.id === id ? { ...d, favorite: !d.favorite } : d));
        set({ devices: next });
        const updated = next.find(d => d.id === id);
        if (updated) {
          void storageClient.upsertContact(deviceToContact(updated)).catch(reportDbError);
        }
      },
      removeDevice: id => {
        set(s => ({ devices: s.devices.filter(d => d.id !== id) }));
        void storageClient.deleteContact(id).catch(reportDbError);
      },
      history: [],
      addHistory: entry => {
        set(s => ({ history: [entry, ...s.history].slice(0, 200) }));
        void storageClient.recordHistory(entry).catch(reportDbError);
      },
      alias: 'Mi equipo',
      setAlias: alias => {
        set({ alias });
        void storageClient.setSetting('alias', alias).catch(reportDbError);
      },
      quality: 'Equilibrado',
      setQuality: quality => {
        set({ quality });
        void storageClient.setSetting('quality', quality).catch(reportDbError);
      },
      server: '',
      setServer: server => {
        set({ server });
        void storageClient.setSetting('server', server).catch(reportDbError);
      },
      allowRelay: false,
      setAllowRelay: enabled => {
        set({ allowRelay: enabled });
        void storageClient
          .setSetting('allow_relay', enabled ? 'true' : 'false')
          .catch(reportDbError);
      },
      windowsNotifications: true,
      setWindowsNotifications: enabled => {
        set({ windowsNotifications: enabled });
        void storageClient
          .setSetting('windows_notifications', enabled ? 'true' : 'false')
          .catch(reportDbError);
        void p2pClient.setWindowsNotifications(enabled).catch(() => {});
      },
      inAppToasts: true,
      setInAppToasts: enabled => {
        set({ inAppToasts: enabled });
        void storageClient
          .setSetting('in_app_toasts', enabled ? 'true' : 'false')
          .catch(reportDbError);
      },
      onboardingDone: false,
      setOnboardingDone: done => {
        set({ onboardingDone: done });
        void storageClient
          .setSetting('onboarding_done_v1', done ? 'true' : 'false')
          .catch(reportDbError);
      },
      storageHydrated: !storageClient.isAvailable(),
      hydrateFromStorage: async () => {
        try {
          // Purge obsolete v1 preview key that stored seeded example contacts.
          if (typeof localStorage !== 'undefined') {
            localStorage.removeItem('codedesk-preferences-v1');
          }
        } catch {
          // Ignore storage access errors in restricted webviews.
        }
        if (!storageClient.isAvailable()) {
          set({ storageHydrated: true });
          return null;
        }
        try {
          const [
            contacts,
            hist,
            savedLocalId,
            theme,
            alias,
            quality,
            server,
            allowRelaySaved,
            onboarded,
            winNotify,
            appToasts,
          ] = await Promise.all([
            storageClient.listContacts(),
            storageClient.listHistory(200),
            storageClient.getSetting('local_device_id'),
            storageClient.getSetting('theme'),
            storageClient.getSetting('alias'),
            storageClient.getSetting('quality'),
            storageClient.getSetting('server'),
            storageClient.getSetting('allow_relay'),
            storageClient.getSetting('onboarding_done_v1'),
            storageClient.getSetting('windows_notifications'),
            storageClient.getSetting('in_app_toasts'),
          ]);
          const windowsNotifications = winNotify !== 'false';
          void p2pClient.setWindowsNotifications(windowsNotifications).catch(() => {});
          let resolvedLocalId = savedLocalId;
          if (!isValidDeviceId(resolvedLocalId)) {
            resolvedLocalId = isValidDeviceId(get().localId) ? get().localId : generateLocalId();
            await storageClient.setSetting('local_device_id', resolvedLocalId);
          }
          set(s => ({
            localId: resolvedLocalId as string,
            devices: contacts ? contacts.map(c => contactToDevice(c)) : s.devices,
            history: hist ? hist.map(historyDtoToEntry) : s.history,
            theme: theme === 'dark' || theme === 'light' ? theme : s.theme,
            alias: alias && alias.trim() ? alias : s.alias,
            quality: quality && VALID_QUALITIES.has(quality) ? quality : s.quality,
            server: server !== null ? server : s.server,
            allowRelay: allowRelaySaved === 'true',
            windowsNotifications,
            inAppToasts: appToasts !== 'false',
            onboardingDone: onboarded === 'true' ? true : s.onboardingDone,
            storageHydrated: true,
          }));
          return null;
        } catch (err) {
          reportDbError(err);
          set({ storageHydrated: true });
          return `No se pudo cargar la base local SQLite: ${String(err)}`;
        }
      },
    }),
    {
      name: 'codedesk-preferences-v2',
      partialize: ({
        localId,
        theme,
        devices,
        history,
        alias,
        quality,
        server,
        allowRelay,
        windowsNotifications,
        inAppToasts,
        onboardingDone,
      }) => ({
        localId,
        theme,
        devices,
        history,
        alias,
        quality,
        server,
        allowRelay,
        windowsNotifications,
        inAppToasts,
        onboardingDone,
      }),
    },
  ),
);

export function validateRemoteId(raw: string, localId?: string): string | null {
  const id = raw.replace(/\s/g, '');
  if (!/^[0-9]{9}$/.test(id) || id === '000000000') {
    return 'Introduce un ID válido de 9 dígitos.';
  }
  if (localId && id === localId) {
    return 'Este es tu ID. Introduce el ID de otro equipo.';
  }
  return null;
}
