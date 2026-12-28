// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { invoke, isTauri } from '@tauri-apps/api/core';

export interface MonitorDto {
  index: number;
  name: string;
  width: number;
  height: number;
}

export interface PeerPermissionsDto {
  screen: boolean;
  input: boolean;
  clipboard: boolean;
  files: boolean;
  audio: boolean;
}

export interface TransferStatusDto {
  fileName?: string | null;
  phase: 'connecting' | 'awaiting-receiver' | 'transferring' | 'verifying' | 'completed' | 'error' | 'cancelled';
  bytes: number;
  total: number;
  error: string | null;
}

export interface P2pStatusDto {
  running: boolean;
  exitCode: number | null;
  lastError: string | null;
  role: string | null;
  phase: 'stopped' | 'starting' | 'waiting' | 'awaiting-consent' | 'connecting' | 'connected' | 'unavailable' | 'error';
  receiving: boolean;
  hostOtp: string | null;
  peerId?: string | null;
  peerPermissions?: PeerPermissionsDto | null;
  remoteIp?: string | null;
  pathKind?: 'direct' | 'relay' | 'custom' | 'unknown' | null;
  peerName?: string | null;
  peerOs?: string | null;
  peerDeviceId?: string | null;
  transfer?: TransferStatusDto | null;
}

export interface HostParams {
  codec: 'h264' | 'h264-hw';
  deviceId: string;
  rendezvousUrl: string;
  otp: string;
  allowInput: boolean;
  allowClipboard: boolean;
  allowFiles?: boolean;
  allowAudio?: boolean;
  receiveDir?: string | null;
  monitor?: number;
  relay: boolean;
}

export interface ConnectParams {
  codec: 'h264' | 'h264-hw';
  remoteId: string;
  rendezvousUrl: string;
  otp: string;
  requestInput: boolean;
  requestClipboard: boolean;
  requestFiles?: boolean;
  requestAudio?: boolean;
  sendFile?: string | null;
  relay: boolean;
}

const OTP_ALPHABET = '23456789ABCDEFGHJKLMNPQRSTUVWXYZ';

/** CSPRNG 8-char unambiguous OTP matching codedesk-infra-crypto. */
export function generateOtp(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(8));
  return Array.from(bytes, b => OTP_ALPHABET[b % OTP_ALPHABET.length]).join('');
}

export function requireDesktopMessage(): string {
  return 'Esta acción requiere la app de escritorio (npm run desktop).';
}

export const p2pClient = {
  isAvailable(): boolean {
    return isTauri();
  },
  async listMonitors(): Promise<MonitorDto[]> {
    if (!isTauri()) return [];
    return invoke<MonitorDto[]>('list_monitors');
  },
  async checkPresence(rendezvousUrl: string, ids: string[]): Promise<string[]> {
    if (!isTauri() || !ids.length) return [];
    return invoke<string[]>('check_peer_presence', { rendezvousUrl, ids });
  },
  async pickFile(): Promise<string | null> {
    if (!isTauri()) return null;
    return invoke<string | null>('pick_file');
  },
  async pickFolder(): Promise<string | null> {
    if (!isTauri()) return null;
    return invoke<string | null>('pick_folder');
  },
  async openLocalViewer(codec: 'raw' | 'h264' | 'h264-hw', monitor?: number): Promise<void> {
    if (!isTauri()) throw new Error(requireDesktopMessage());
    await invoke('open_local_viewer', { codec, monitor: monitor ?? null });
  },
  async startHost(params: HostParams): Promise<void> {
    if (!isTauri()) throw new Error(requireDesktopMessage());
    await invoke('start_p2p_host', { ...params });
  },
  async connectPeer(params: ConnectParams): Promise<void> {
    if (!isTauri()) throw new Error(requireDesktopMessage());
    await invoke('connect_p2p_peer', { ...params });
  },
  async setWindowsNotifications(enabled: boolean): Promise<void> {
    if (!isTauri()) return;
    await invoke('set_windows_notifications', { enabled });
  },
  async notifyWindows(title: string, body: string, warning = false): Promise<void> {
    if (!isTauri()) return;
    await invoke('notify_windows', { title, body, warning });
  },
  async getStatus(): Promise<P2pStatusDto> {
    if (!isTauri()) {
      return { running: false, exitCode: null, lastError: null, role: null,
        phase: 'stopped', receiving: false, hostOtp: null };
    }
    return invoke<P2pStatusDto>('get_p2p_status');
  },
  async stop(): Promise<void> {
    if (!isTauri()) return;
    await invoke('stop_p2p_processes');
  },
};
