// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { test, expect } from '@playwright/test';

test.beforeEach(async ({ page }, testInfo) => {
  if (testInfo.title.includes('first-run onboarding')) return;
  await page.addInitScript(() => {
    if (!localStorage.getItem('codedesk-preferences-v2')) {
      localStorage.setItem(
        'codedesk-preferences-v2',
        JSON.stringify({
          state: {
            localId: '519283746',
            theme: 'dark',
            devices: [],
            history: [],
            alias: 'Mi equipo',
            quality: 'Equilibrado',
            server: '',
            onboardingDone: true,
          },
          version: 0,
        }),
      );
    }
  });
});

test('first-run onboarding intro supports Skip, navigation, persistence, and replay', async ({ page }) => {
  await page.goto('/');
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Bienvenido a CodeDesk.');
  await expect(dialog).toContainText('Paso 1 de 4');
  await page.waitForTimeout(550);
  await page.screenshot({ path: '../../docs/screenshots/intro-oscuro.png' });

  await dialog.getByRole('button', { name: 'Siguiente' }).click();
  await expect(dialog).toContainText('Paso 2 de 4');
  await expect(dialog).toContainText('Fluidez nativa por GPU.');
  await dialog.getByRole('button', { name: 'Anterior' }).click();
  await expect(dialog).toContainText('Paso 1 de 4');

  await dialog.getByRole('button', { name: 'Omitir' }).click();
  await expect(dialog).not.toBeVisible();

  // Persists dismissed state across reload.
  await page.reload();
  await expect(page.getByRole('dialog')).not.toBeVisible();

  // Can be replayed anytime from Ayuda.
  await page.getByLabel('Activar modo claro').click();
  await page.getByRole('button', { name: 'Ayuda', exact: true }).click();
  await page.getByRole('button', { name: 'Ver introducción' }).click();
  const replayed = page.getByRole('dialog');
  await expect(replayed).toContainText('Paso 1 de 4');
  await page.waitForTimeout(550);
  await page.screenshot({ path: '../../docs/screenshots/intro-claro.png' });
  await replayed.getByRole('tab', { name: 'Ir al paso 4' }).click();
  await expect(replayed).toContainText('Paso 4 de 4');
  await replayed.getByRole('button', { name: 'Empezar' }).click();
  await expect(replayed).not.toBeVisible();
});

test('browser explains how to start native capture without requesting browser screen access', async ({ page }) => {
  await page.goto('/');
  const codecInput = page.getByRole('combobox', { name: 'Códec de vista local' });
  await codecInput.click();
  await page.getByRole('option', { name: 'H.264 · hardware' }).click();
  await expect(codecInput).toHaveValue('H.264 · hardware');
  await codecInput.click();
  await codecInput.fill('soft');
  await page.getByRole('option', { name: 'H.264 · software' }).click();
  await expect(codecInput).toHaveValue('H.264 · software');
  await page.getByRole('button', { name: 'Probar vista local' }).click();
  await expect(page.getByRole('dialog')).toContainText('La vista local necesita el escritorio.');
  await expect(page.getByRole('dialog')).toContainText('npm run desktop');
  await expect(page.getByRole('dialog')).toContainText('npm run viewer -- --codec h264-hw');
  await page.getByRole('button', { name: 'Entendido', exact: true }).click();
  await expect(page.getByRole('dialog')).not.toBeVisible();
});

test('no mock data on startup, validates self ID, and opens real P2P connect dialog', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', e => errors.push(e.message));
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Conexiones.' })).toBeVisible();
  await expect(page.getByText('No hay equipos guardados.')).toBeVisible();
  await expect(page.getByText('PC-Oficina')).not.toBeVisible();
  await expect(page.getByText('Modo demostración')).not.toBeVisible();
  await expect(page.getByText('k7m-4qx')).not.toBeVisible();

  const ownText = await page.locator('.device-id').innerText();
  const ownId = ownText.replace(/\D/g, '');
  expect(ownId).toMatch(/^[1-9][0-9]{8}$/);

  await page.getByLabel('¿A cuál te conectas?').fill(ownId);
  await page.getByRole('button', { name: 'Conectar', exact: true }).first().click();
  await expect(page.getByRole('alert')).toContainText('Este es tu ID');

  await page.getByLabel('¿A cuál te conectas?').fill('731204556');
  await expect(page.locator('.connection-visual')).toHaveAttribute('data-state', 'ready');
  await page.getByRole('button', { name: 'Conectar', exact: true }).first().click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Conectar por P2P.');
  await dialog.getByLabel('OTP del equipo remoto').fill('ABCD2345');
  await dialog.getByRole('button', { name: 'Conectar P2P' }).click();
  await expect(dialog.getByRole('alert')).toContainText('app de escritorio');
  await dialog.getByRole('button', { name: 'Cancelar' }).click();
  expect(errors).toEqual([]);
});

test('contact persistence, deletion, command palette, audit honesty and theme', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Contactos', exact: true }).click();
  await expect(page.getByText('No hay equipos guardados.')).toBeVisible();
  await page.getByRole('button', { name: 'Agregar equipo' }).click();
  await page.getByLabel('Nombre', { exact: true }).fill('Equipo de prueba');
  await page.getByLabel('ID del equipo', { exact: true }).fill('123456789');
  const groupInput = page.getByRole('combobox', { name: 'Grupo' });
  await groupInput.click();
  await page.getByRole('option', { name: 'Servidores' }).click();
  await expect(groupInput).toHaveValue('Servidores');
  await page.getByRole('button', { name: 'Guardar equipo' }).click();
  await expect(page.getByRole('heading', { name: 'Equipo de prueba' })).toBeVisible();

  await page.getByRole('button', { name: 'Ajustes', exact: true }).click();
  const qualityInput = page.getByRole('combobox', { name: 'Calidad preferida' });
  await qualityInput.click();
  await page.getByRole('option', { name: 'Nitidez' }).click();
  await expect(qualityInput).toHaveValue('Nitidez');
  await page.reload();
  await page.getByRole('button', { name: 'Ajustes', exact: true }).click();
  await expect(page.getByRole('combobox', { name: 'Calidad preferida' })).toHaveValue('Nitidez');

  await page.getByRole('button', { name: 'Contactos', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Equipo de prueba' })).toBeVisible();
  await page.getByRole('button', { name: 'Eliminar Equipo de prueba' }).click();
  const deleteContactDialog = page.getByRole('dialog');
  await expect(deleteContactDialog).toContainText('¿Eliminar equipo?');
  await expect(deleteContactDialog).toContainText('Equipo de prueba');
  await expect(deleteContactDialog).toHaveClass(/dotted/);
  await page.screenshot({ path: '../../docs/screenshots/delete-dialog-oscuro.png' });
  await deleteContactDialog.getByRole('button', { name: 'Cancelar' }).click();
  await expect(page.getByRole('heading', { name: 'Equipo de prueba' })).toBeVisible();

  await page.keyboard.press('Control+k');
  await page.getByLabel('Buscar comando').fill('modo claro');
  await page.getByRole('button', { name: 'Cambiar a modo claro' }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.getByRole('button', { name: 'Eliminar Equipo de prueba' }).click();
  const deleteContactLight = page.getByRole('dialog');
  await expect(deleteContactLight).toContainText('¿Eliminar equipo?');
  await page.screenshot({ path: '../../docs/screenshots/delete-dialog-claro.png' });
  await deleteContactLight.getByRole('button', { name: 'Eliminar equipo' }).click();
  await expect(page.getByText('No hay equipos guardados.')).toBeVisible();

  await page.getByRole('button', { name: 'Auditoría', exact: true }).click();
  await expect(page.getByRole('dialog')).toContainText('La auditoría SQLite requiere la app de escritorio.');
  await page.keyboard.press('Escape');

  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
});

test('files view validates names and exposes real P2P send form without simulation', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('navigation', { name: 'Navegación principal' }).getByRole('button', { name: 'Archivos', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Archivos.', exact: true })).toBeVisible();
  await expect(page.getByText('Simulación local')).not.toBeVisible();
  await page.getByLabel('Seleccionar archivos locales').setInputFiles([
    { name: 'informe.pdf', mimeType: 'application/pdf', buffer: Buffer.alloc(600 * 1024, 1) },
    { name: 'CON.txt', mimeType: 'text/plain', buffer: Buffer.from('reservado') },
  ]);
  await expect(page.getByText('informe.pdf')).toBeVisible();
  await expect(page.getByText('Nombre de dispositivo reservado en Windows.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Enviar por P2P' })).toBeDisabled();
  await page.getByRole('button', { name: 'Quitar informe.pdf' }).click();
  const deleteFileDialog = page.getByRole('dialog');
  await expect(deleteFileDialog).toContainText('¿Quitar archivo de la lista?');
  await expect(deleteFileDialog).toContainText('informe.pdf');
  await deleteFileDialog.getByRole('button', { name: 'Quitar archivo' }).click();
  await expect(page.getByText('informe.pdf')).not.toBeVisible();
});

test('id code input supports paste, caret focus, arrows, and backspace', async ({ page }) => {
  await page.goto('/');
  const idInput = page.getByLabel('¿A cuál te conectas?');
  await idInput.click();
  await expect(page.locator('.id-code-caret')).toHaveCount(1);
  await expect(page.locator('.id-code-slot.is-active')).toHaveCount(1);
  await idInput.fill('731-204-556');
  await expect(idInput).toHaveValue('731204556');
  await expect(page.locator('.id-code-slot')).toHaveCount(9);
  await expect(page.locator('.connection-visual')).toHaveAttribute('data-state', 'ready');
  await idInput.press('Backspace');
  await expect(idInput).toHaveValue('73120455');
  await expect(page.locator('.connection-visual')).toHaveAttribute('data-state', 'typing');
  await idInput.press('ArrowLeft');
  await idInput.press('Delete');
  await expect(idInput).toHaveValue('7312045');
});

test('desktop and mobile layouts stay inside viewport', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', e => errors.push(e.message));
  await page.goto('/');
  await page.screenshot({ path: '../../docs/screenshots/inicio-oscuro.png', fullPage: true });
  await page.getByLabel('Activar modo claro').click();
  await page.screenshot({ path: '../../docs/screenshots/inicio-claro.png', fullPage: true });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByLabel('Activar modo oscuro').click();
  for (const [name, heading] of [['Inicio', 'Conexiones.'], ['Contactos', 'Contactos.'], ['Archivos', 'Archivos.'], ['Historial', 'Historial.'], ['Ajustes', 'Ajustes.']]) {
    await page.getByRole('button', { name, exact: true }).click();
    await expect(page.getByRole('heading', { name: heading, exact: true })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  }
  await page.getByRole('button', { name: 'Inicio', exact: true }).click();
  await page.screenshot({ path: '../../docs/screenshots/inicio-movil.png', fullPage: true });
  expect(errors).toEqual([]);
});
