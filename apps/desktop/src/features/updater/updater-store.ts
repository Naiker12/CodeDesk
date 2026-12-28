// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { create } from 'zustand';
import { getVersion } from '@tauri-apps/api/app';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { relaunch } from '@tauri-apps/plugin-process';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { classifyUpdateError, type ClassifiedUpdateError } from './updater-utils';

export type UpdateCheckState = 'idle' | 'checking' | 'up-to-date' | 'available' | 'error';
export type UpdatePhase = 'idle' | 'downloading' | 'stopping' | 'installing' | 'error';

interface UpdaterStore {
  currentVersion: string;
  update: Update | null;
  open: boolean;
  checkState: UpdateCheckState;
  checkError: ClassifiedUpdateError | null;
  lastCheckedAt: number | null;
  phase: UpdatePhase;
  installError: ClassifiedUpdateError | null;
  received: number;
  total: number;
  speedBps: number;
  setOpen: (open: boolean) => void;
  loadCurrentVersion: () => Promise<void>;
  checkForUpdates: (manual?: boolean) => Promise<void>;
  installUpdate: () => Promise<void>;
}

let inFlightCheck: Promise<void> | null = null;

export const useUpdaterStore = create<UpdaterStore>((set, get) => ({
  currentVersion: '',
  update: null,
  open: false,
  checkState: 'idle',
  checkError: null,
  lastCheckedAt: null,
  phase: 'idle',
  installError: null,
  received: 0,
  total: 0,
  speedBps: 0,

  setOpen(open) {
    const { phase } = get();
    if (!open && (phase === 'stopping' || phase === 'installing')) return;
    set({ open });
  },

  async loadCurrentVersion() {
    if (!isTauri() || get().currentVersion) return;
    try {
      const version = await getVersion();
      set({ currentVersion: version });
    } catch {
      // Non-fatal; dialog also receives update.currentVersion when an update is found.
    }
  },

  async checkForUpdates(manual = false) {
    if (!isTauri()) return;
    if (inFlightCheck) return inFlightCheck;
    const prevPhase = get().phase;
    if (prevPhase === 'downloading' || prevPhase === 'stopping' || prevPhase === 'installing') {
      return;
    }

    set({ checkState: 'checking', checkError: null });
    inFlightCheck = (async () => {
      try {
        const found = await check({ timeout: 15000 });
        const now = Date.now();
        if (found) {
          set({
            update: found,
            currentVersion: found.currentVersion || get().currentVersion,
            checkState: 'available',
            checkError: null,
            lastCheckedAt: now,
          });
          if (manual) set({ open: true });
        } else {
          set({
            update: null,
            checkState: 'up-to-date',
            checkError: null,
            lastCheckedAt: now,
          });
        }
      } catch (error) {
        const classified = classifyUpdateError(error);
        if (!manual) {
          console.warn('No se pudo buscar actualizaciones', error);
        }
        set({
          checkState: 'error',
          checkError: classified,
          lastCheckedAt: Date.now(),
        });
      } finally {
        inFlightCheck = null;
      }
    })();

    return inFlightCheck;
  },

  async installUpdate() {
    const target = get().update;
    if (!target) return;
    const busy =
      get().phase === 'downloading' ||
      get().phase === 'stopping' ||
      get().phase === 'installing';
    if (busy) return;

    set({
      phase: 'downloading',
      installError: null,
      received: 0,
      total: 0,
      speedBps: 0,
    });

    const startedAt = performance.now();
    let bytesSeen = 0;
    let lastSampleAt = startedAt;
    let lastSampleBytes = 0;
    let smoothSpeed = 0;

    try {
      await target.download(event => {
        if (event.event === 'Started') {
          set({ total: event.data.contentLength ?? 0 });
        } else if (event.event === 'Progress') {
          bytesSeen += event.data.chunkLength;
          const now = performance.now();
          const dt = (now - lastSampleAt) / 1000;
          if (dt >= 0.25) {
            const instant = (bytesSeen - lastSampleBytes) / dt;
            smoothSpeed = smoothSpeed > 0 ? smoothSpeed * 0.6 + instant * 0.4 : instant;
            lastSampleAt = now;
            lastSampleBytes = bytesSeen;
          } else if (smoothSpeed === 0 && now > startedAt + 50) {
            smoothSpeed = bytesSeen / ((now - startedAt) / 1000);
          }
          set({ received: bytesSeen, speedBps: smoothSpeed });
        }
      });

      set({ phase: 'stopping', speedBps: 0 });
      // El viewer en ejecución bloquearía su .exe durante la instalación en Windows.
      await invoke('stop_all_for_update');

      set({ phase: 'installing' });
      await target.install();
      // En Windows el instalador cierra y reabre la app; esto cubre las demás plataformas.
      await relaunch();
    } catch (error) {
      console.error('Falló la actualización', error);
      set({
        phase: 'error',
        installError: classifyUpdateError(error),
        speedBps: 0,
      });
    }
  },
}));
