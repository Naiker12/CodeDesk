// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { test, expect } from '@playwright/test';

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const backend = {
      status: { running: false, role: null, phase: 'stopped', receiving: false,
        exitCode: null, lastError: null, hostOtp: null } as Record<string, unknown>,
    };
    Object.assign(window, { isTauri: true, filesBackend: backend, __TAURI_INTERNALS__: {
      invoke: async (command: string, args: Record<string, unknown>) => {
        switch (command) {
          case 'db_list_contacts': case 'db_list_history': return [];
          case 'db_get_setting': return ({ local_device_id: '123456789', onboarding_done_v1: 'true',
            server: 'http://127.0.0.1:21116' } as Record<string, string>)[args.key as string] ?? null;
          case 'get_p2p_status': return structuredClone(backend.status);
          case 'connect_p2p_peer':
            backend.status = { ...backend.status, running: true, role: 'viewer', phase: 'connecting',
              transfer: { phase: 'connecting', bytes: 0, total: 0, error: null } };
            return;
          case 'stop_p2p_processes': {
            const transfer = backend.status.transfer as Record<string, unknown>;
            if (!['completed', 'error'].includes(transfer.phase as string)) transfer.phase = 'cancelled';
            backend.status = { ...backend.status, running: false, phase: 'stopped' };
            return;
          }
          case 'list_monitors': return [{ index: 1, name: 'Monitor', width: 1920, height: 1080 }];
          case 'db_set_setting': case 'set_windows_notifications': case 'notify_windows': return;
          case 'plugin:updater|check': return null;
          default: throw new Error(`Unexpected IPC: ${command}`);
        }
      },
    } });
  });
  await page.goto('/');
});

test('file reception requires a destination before starting the host', async ({ page }) => {
  await page.getByRole('button', { name: 'Configurar P2P', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Permitir recepción de archivos' }).check();
  const start = page.getByRole('button', { name: 'Iniciar host', exact: true });
  await expect(start).toBeDisabled();
  await page.getByPlaceholder('D:\\Recibidos').fill('D:\\Recibidos');
  await expect(start).toBeEnabled();
  await page.getByPlaceholder('D:\\Recibidos').fill('   ');
  await expect(start).toBeDisabled();
});

test('file completion waits for receiver verification and supports errors and cancellation', async ({ page }) => {
  await page.getByRole('navigation', { name: 'Navegación principal' }).getByRole('button', { name: 'Archivos', exact: true }).click();
  await page.getByRole('textbox', { name: 'ID del equipo remoto (9 dígitos)' }).fill('731204556');
  await page.getByRole('textbox', { name: 'OTP del equipo remoto' }).fill('TESTCODE');
  await page.getByRole('textbox', { name: 'Ruta completa del archivo' }).fill('D:\\test.bin');
  const send = page.getByRole('button', { name: 'Enviar por P2P', exact: true });
  const rail = page.locator('.files-rail-label');
  await send.click();
  await expect(rail).toHaveText('Conectando…');
  await expect(page.getByRole('button', { name: 'Conectando…', exact: true })).toBeDisabled();
  for (const [phase, label] of [['awaiting-receiver', 'Esperando receptor…'], ['transferring', 'Enviando…'], ['verifying', 'Verificando…']] as const) {
    await page.evaluate(phase => {
      const backend = (window as unknown as { filesBackend: { status: Record<string, unknown> } }).filesBackend;
      backend.status.transfer = { phase, bytes: 100, total: 100, error: null };
    }, phase);
    await expect(rail).toHaveText(label);
    await expect(rail).not.toHaveText('Enviado');
  }
  await page.evaluate(() => {
    const backend = (window as unknown as { filesBackend: { status: Record<string, unknown> } }).filesBackend;
    backend.status.transfer = { phase: 'completed', bytes: 100, total: 100, error: null };
  });
  await expect(rail).toHaveText('Enviado');
  await expect(page.getByRole('status').filter({ hasText: 'Archivo recibido y verificado' })).toBeVisible();
  await page.getByRole('button', { name: 'Cerrar conexión', exact: true }).click();
  await send.click();
  await expect(rail).toHaveText('Conectando…');
  await page.evaluate(() => {
    const backend = (window as unknown as { filesBackend: { status: Record<string, unknown> } }).filesBackend;
    backend.status.running = false;
    backend.status.phase = 'error';
    backend.status.transfer = { phase: 'error', bytes: 0, total: 0, error: 'Solicitud rechazada por el receptor' };
  });
  await expect(rail).toHaveText('Error');
  await expect(page.getByRole('status').filter({ hasText: 'Solicitud rechazada' })).toBeVisible();
  await send.click();
  await page.getByRole('button', { name: 'Cancelar transferencia', exact: true }).click();
  await expect(rail).toHaveText('Cancelado');
});
