// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { test, expect } from '@playwright/test';

// IPC fixture verifies UI transitions only; native lifecycle is tested separately in Rust.
test('Inicio and host configuration share one OTP and show acknowledged native reception', async ({ page }) => {
  await page.addInitScript(() => {
    const backend = {
      status: { running: false, exitCode: null, lastError: null, role: null as string | null,
        phase: 'stopped', receiving: false, hostOtp: null as string | null },
      started: null as Record<string, unknown> | null,
    };
    Object.assign(window, { isTauri: true, receptionBackend: backend, __TAURI_INTERNALS__: {
      invoke: async (command: string, args: Record<string, unknown>) => {
        switch (command) {
          case 'db_list_contacts': case 'db_list_history': return [];
          case 'db_get_setting': return ({ local_device_id: '123456789', onboarding_done_v1: 'true',
            server: 'http://127.0.0.1:21116' } as Record<string, string>)[args.key as string] ?? null;
          case 'get_p2p_status': return { ...backend.status };
          case 'list_monitors': return [{ index: 1, name: 'Monitor', width: 1920, height: 1080 }];
          case 'start_p2p_host':
            backend.started = args;
            backend.status = { ...backend.status, running: true, role: 'host', phase: 'starting', hostOtp: args.otp as string };
            return;
          case 'stop_p2p_processes':
            backend.status = { running: false, exitCode: null, lastError: null, role: null,
              phase: 'stopped', receiving: false, hostOtp: null };
            return;
          case 'db_set_setting': return;
          case 'set_windows_notifications': return;
          case 'notify_windows': return;
          default: throw new Error(`Unexpected IPC in reception test: ${command}`);
        }
      },
    } });
  });
  await page.goto('/');
  const otp = page.locator('.password-row code');
  await page.getByRole('button', { name: 'Configurar P2P', exact: true }).click();
  const hostOtp = page.getByRole('textbox', { name: 'OTP del host' });
  await expect(hostOtp).toHaveValue(await otp.textContent() ?? '');
  await hostOtp.fill('SHARED23');
  await page.keyboard.press('Escape');
  await expect(otp).toHaveText('SHARED23');
  const reception = page.getByRole('switch', { name: 'Recibir conexiones' });
  await reception.click();
  await expect(page.locator('.reception-status')).toHaveText('Registrando este equipo…');
  await expect(page.getByRole('button', { name: 'Renovar OTP temporal' })).toBeDisabled();
  const started = await page.evaluate(() => (window as unknown as { receptionBackend: { started: { otp: string; allowInput: boolean } } }).receptionBackend.started);
  expect(started.otp).toBe('SHARED23');
  expect(started.allowInput).toBe(false);
  await page.evaluate(() => {
    const state = (window as unknown as { receptionBackend: { status: Record<string, unknown> } }).receptionBackend.status;
    Object.assign(state, { phase: 'waiting', receiving: true });
  });
  await expect(page.locator('.reception-status')).toHaveText('Recibiendo conexiones');
  await expect(page.locator('.connection-card')).toHaveAttribute('data-state', 'waiting');
  await page.evaluate(() => {
    const state = (window as unknown as { receptionBackend: { status: Record<string, unknown> } }).receptionBackend.status;
    Object.assign(state, { phase: 'unavailable', receiving: false });
  });
  await expect(page.locator('.reception-status')).toContainText('no disponible');
  await page.evaluate(() => {
    const state = (window as unknown as { receptionBackend: { status: Record<string, unknown> } }).receptionBackend.status;
    Object.assign(state, {
      phase: 'awaiting-consent',
      receiving: false,
      peerId: '1'.repeat(64),
      remoteIp: '192.168.1.42',
      pathKind: 'direct',
      peerName: 'PC Oficina',
      peerOs: 'Windows',
      peerDeviceId: '731204556',
      peerPermissions: { screen: true, input: true, clipboard: false, files: false, audio: false },
    });
  });
  const incomingDialog = page.getByRole('dialog', { name: 'Solicitud de conexión entrante' });
  await expect(incomingDialog).toBeVisible();
  await expect(incomingDialog).toContainText('192.168.1.42');
  await expect(incomingDialog).toContainText('PC Oficina');
  await expect(incomingDialog).toContainText('731 204 556');
  await expect(incomingDialog).toContainText('Windows');
  await expect(incomingDialog).toContainText('Controlar mouse y teclado');
  await incomingDialog.getByRole('button', { name: 'Ocultar aviso' }).click();
  await expect(incomingDialog).not.toBeVisible();
  await expect(page.locator('.reception-status')).toContainText('Solicitud entrante');
  await expect(page.getByRole('alert', { name: 'Sesión remota activa' })).not.toBeVisible();
  const pendingBanner = page.getByRole('alert', { name: 'Solicitud entrante pendiente' });
  await expect(pendingBanner).toBeVisible();
  await expect(pendingBanner.locator('code')).toHaveText('1'.repeat(64));
  await expect(pendingBanner).toContainText('192.168.1.42');
  await expect(pendingBanner).toContainText('PC Oficina');
  await expect(pendingBanner).toContainText('Controlar mouse y teclado');
  const pendingBox = await pendingBanner.boundingBox();
  expect(pendingBox && pendingBox.y < 140 && pendingBox.height < 220).toBeTruthy();
  await expect(page.locator('.wire-label')).toHaveText('Esperando tu aceptación');
  await page.evaluate(() => {
    const state = (window as unknown as { receptionBackend: { status: Record<string, unknown> } }).receptionBackend.status;
    Object.assign(state, { phase: 'connected', receiving: false });
  });
  await expect(page.locator('.reception-status')).toHaveText('Conexión entrante autenticada');
  await expect(page.locator('.connection-card')).toHaveAttribute('data-state', 'connected');
  const banner = page.getByRole('alert', { name: 'Sesión remota activa' });
  await expect(banner).toBeVisible();
  await expect(banner.locator('code')).toHaveText('1'.repeat(64));
  await expect(banner).toContainText('Controlar mouse y teclado');
  await banner.getByRole('button', { name: 'Terminar acceso remoto' }).click();
  await expect(page.locator('.reception-status')).toHaveText('Recepción desactivada');
  await expect(banner).not.toBeVisible();
  await expect(otp).not.toHaveText('SHARED23');
  await page.getByRole('button', { name: 'Ajustes' }).click();
  const winSwitch = page.getByRole('switch', { name: 'Notificaciones de Windows' });
  const toastSwitch = page.getByRole('switch', { name: 'Avisos informativos en la app' });
  await expect(winSwitch).toHaveAttribute('aria-checked', 'true');
  await expect(toastSwitch).toHaveAttribute('aria-checked', 'true');
  await winSwitch.click();
  await expect(winSwitch).toHaveAttribute('aria-checked', 'false');
  const toast = page.locator('.toast');
  await expect(toast).toBeVisible();
  const toastBox = await toast.boundingBox();
  expect(toastBox && toastBox.y >= 66 && toastBox.y < 140 && toastBox.height < 80).toBeTruthy();
  await toastSwitch.click();
  await expect(toastSwitch).toHaveAttribute('aria-checked', 'false');
  expect(await page.evaluate(() => JSON.stringify(localStorage))).not.toContain('SHARED23');
});
