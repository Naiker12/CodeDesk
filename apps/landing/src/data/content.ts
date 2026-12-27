// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

export const REPO_URL = 'https://github.com/Naiker12/CodeDesk';
export const RELEASES_URL = 'https://github.com/Naiker12/CodeDesk/releases';
export const LICENSE_URL = 'https://github.com/Naiker12/CodeDesk/blob/main/LICENSE';
export const SECURITY_URL = 'https://github.com/Naiker12/CodeDesk/blob/main/SECURITY.md';
export const DOCS_URL = 'https://github.com/Naiker12/CodeDesk/blob/main/docs/release-and-testing.md';

export interface HeroPillar {
  id: string;
  label: string;
  heightPct: number;
  side: 'left' | 'center' | 'right';
  bg: string;
  fg: string;
  note: string;
}

export const HERO_PILLARS: readonly HeroPillar[] = [
  { id: 'p2p', label: 'Directo', heightPct: 100, side: 'left', bg: '#d4e7da', fg: '#15221a', note: 'QUIC · iroh 1.7.0' },
  { id: 'seguridad', label: 'Seguro', heightPct: 82, side: 'left', bg: '#19754a', fg: '#101b14', note: 'SPAKE2 + DPAPI' },
  { id: 'audio', label: 'Audio', heightPct: 63, side: 'left', bg: '#e6eee4', fg: '#15221a', note: 'Opus 48 kHz' },
  { id: 'gpu', label: 'Rápido', heightPct: 50, side: 'center', bg: '#d5f65a', fg: '#15221a', note: 'D3D11 zero-copy' },
  { id: 'privado', label: 'Privado', heightPct: 66, side: 'right', bg: '#cde2d6', fg: '#15221a', note: 'Sin modo oculto' },
  { id: 'archivos', label: 'Archivos', heightPct: 84, side: 'right', bg: '#218453', fg: '#101b14', note: '256 KiB · BLAKE3' },
  { id: 'servidor', label: 'Propio', heightPct: 100, side: 'right', bg: '#e8eee1', fg: '#15221a', note: 'Docker + Caddy' },
];

export interface StoryStep {
  number: string;
  title: string;
  body: string;
  chip: string;
  bg: string;
  fg: string;
  muted: string;
  deviceType: 'phone-pc' | 'pc' | 'phone' | 'pc-alt';
  image: string;
  alt: string;
  secondaryImage?: string;
  secondaryAlt?: string;
}

export const STORY_STEPS: readonly StoryStep[] = [
  {
    number: '01',
    title: 'Comparte tu ID.',
    body: 'ID real de 9 dígitos y OTP temporal de un solo uso. Sin cuentas ni nube obligatoria.',
    chip: 'CSPRNG · DPAPI',
    bg: '#19754a',
    fg: '#ffffff',
    muted: 'rgba(255,255,255,0.86)',
    deviceType: 'phone-pc',
    image: './screenshots/inicio-claro.png',
    alt: 'Vista de escritorio con ID y OTP de CodeDesk',
    secondaryImage: './screenshots/inicio-movil-claro.png',
    secondaryAlt: 'Vista móvil adaptable de CodeDesk',
  },
  {
    number: '02',
    title: 'Conecta directo.',
    body: 'Túnel QUIC cifrado con TLS 1.3 y autenticación mutua SPAKE2. El relay solo entra si hace falta.',
    chip: 'iroh 1.7.0 · SPAKE2',
    bg: '#d5f65a',
    fg: '#15221a',
    muted: '#344225',
    deviceType: 'pc',
    image: './screenshots/modal-p2p-claro.png',
    alt: 'Modal de conexión P2P con permisos explícitos',
  },
  {
    number: '03',
    title: 'A máxima fluidez.',
    body: 'Video H.264 por hardware D3D11 zero-copy, audio Opus 48 kHz y respaldo software automático.',
    chip: '7.73 ms p50 · 0 B CPU',
    bg: '#dcebe0',
    fg: '#15221a',
    muted: '#415247',
    deviceType: 'pc-alt',
    image: './screenshots/intro-claro.png',
    alt: 'Onboarding animado de CodeDesk',
  },
  {
    number: '04',
    title: 'Archivos y auditoría.',
    body: 'Bloques de 256 KiB con verificación BLAKE3, registro local SQLite y tecla Esc para cortar.',
    chip: 'BLAKE3 · SQLite WAL',
    bg: '#edece4',
    fg: '#15221a',
    muted: '#4c524a',
    deviceType: 'pc',
    image: './screenshots/archivos-claro.png',
    alt: 'Vista de transferencia de archivos de CodeDesk',
  },
];

export interface FactCard {
  text: string;
  tag: string;
  bg: string;
  fg: string;
  tagColor: string;
}

export const FACT_ROW_A: readonly FactCard[] = [
  { text: 'Cero copias de video en memoria CPU.', tag: 'D3D11 zero-copy', bg: '#d5f65a', fg: '#15221a', tagColor: '#304017' },
  { text: 'Cifrado QUIC con TLS 1.3 obligatorio.', tag: 'iroh 1.7.0', bg: '#fdfefb', fg: '#15221a', tagColor: '#19754a' },
  { text: 'La OTP jamás viaja en texto plano.', tag: 'SPAKE2 mutuo', bg: '#19754a', fg: '#ffffff', tagColor: '#d5f65a' },
  { text: 'Sin modo oculto. Esc corta al instante.', tag: 'Consentimiento', bg: '#18251d', fg: '#f6f7f2', tagColor: '#d5f65a' },
];

export const FACT_ROW_B: readonly FactCard[] = [
  { text: 'Audio estéreo 48 kHz con corrección FEC.', tag: 'Opus + WASAPI', bg: '#fdfefb', fg: '#15221a', tagColor: '#19754a' },
  { text: 'Identidad cifrada por usuario en Windows.', tag: 'Windows DPAPI', bg: '#218453', fg: '#ffffff', tagColor: '#d5f65a' },
  { text: 'Envíos con hash BLAKE3 y reanudación.', tag: '256 KiB / bloque', bg: '#e6eee4', fg: '#15221a', tagColor: '#19754a' },
  { text: '100 % abierto y sin código de RustDesk.', tag: 'AGPL-3.0-only', bg: '#d5f65a', fg: '#15221a', tagColor: '#293910' },
];

export interface BenchmarkStat {
  value: number;
  decimals: number;
  suffix: string;
  label: string;
  bg: string;
  fg: string;
  labelColor: string;
}

export const BENCHMARKS: readonly BenchmarkStat[] = [
  {
    value: 7.73,
    decimals: 2,
    suffix: 'ms',
    label: 'Mediana captura → Present en Intel UHD 630',
    bg: '#19754a',
    fg: '#ffffff',
    labelColor: 'rgba(255,255,255,0.88)',
  },
  {
    value: 7.92,
    decimals: 2,
    suffix: 'MB',
    label: 'Instalador NSIS completo con viewer nativo',
    bg: '#d5f65a',
    fg: '#15221a',
    labelColor: '#2a3915',
  },
  {
    value: 0,
    decimals: 0,
    suffix: 'B',
    label: 'Copia CPU de cuadros de video en GPU',
    bg: '#d4e7da',
    fg: '#15221a',
    labelColor: '#2b4635',
  },
];

export interface PlatformCard {
  id: 'windows' | 'linux' | 'macos' | 'mobile';
  name: string;
  status: string;
  available: boolean;
  description: string;
  artifacts: readonly string[];
  actionLabel: string;
  href: string;
}

export const PLATFORMS: readonly PlatformCard[] = [
  {
    id: 'windows',
    name: 'Windows x64',
    status: 'Disponible v0.1.0',
    available: true,
    description: 'App de escritorio completa con captura D3D11, audio WASAPI y servidor rendezvous.',
    artifacts: ['NSIS .exe (7.92 MB)', 'MSI .msi (10.99 MB)', 'Portable .zip (10.68 MB)', 'rendezvous.exe (0.65 MB)'],
    actionLabel: 'Descargar v0.1.0',
    href: RELEASES_URL,
  },
  {
    id: 'linux',
    name: 'Linux x86_64',
    status: 'Servidor listo',
    available: false,
    description: 'Servidor rendezvous autohospedable en binario y Docker + Caddy HTTPS. App en ruta.',
    artifacts: ['codedesk-rendezvous-*.tar.gz', 'Docker + Caddy HTTPS'],
    actionLabel: 'Ver deploy',
    href: `${REPO_URL}/tree/main/deploy`,
  },
  {
    id: 'macos',
    name: 'macOS arm64',
    status: 'Servidor listo',
    available: false,
    description: 'CLI de servidor rendezvous listo. App de escritorio en ruta (ScreenCaptureKit).',
    artifacts: ['codedesk-rendezvous-arm64', 'App gráfica en hoja de ruta'],
    actionLabel: 'Ver repositorio',
    href: REPO_URL,
  },
  {
    id: 'mobile',
    name: 'Android / iOS',
    status: 'Hoja de ruta',
    available: false,
    description: 'Interfaz web adaptable (390×844) verificada. Clientes nativos en siguiente fase.',
    artifacts: ['UI responsive verificada', 'Controlador móvil en plan'],
    actionLabel: 'Ver hoja de ruta',
    href: `${REPO_URL}#hoja-de-ruta-pendiente`,
  },
];

export interface FaqItem {
  question: string;
  answer: string;
}

export const FAQS: readonly FaqItem[] = [
  {
    question: '¿CodeDesk es gratis y de código abierto?',
    answer:
      'Sí. Todo el código se publica bajo AGPL-3.0-only (Copyright (C) 2026 Naiker Codes). Es una implementación original en Rust y React sin código copiado de RustDesk ni planes de pago.',
  },
  {
    question: '¿Alguien puede entrar a mi PC sin permiso?',
    answer:
      'No. No existe modo oculto. Toda conexión exige tu OTP temporal con intercambio SPAKE2 y permisos explícitos independientes. Pulsar Esc corta la sesión al instante.',
  },
  {
    question: '¿Por qué Windows muestra SmartScreen en v0.1.0?',
    answer:
      'Los binarios de v0.1.0 todavía no están firmados con certificado comercial. Puedes revisar SHA256SUMS.txt o compilar desde el repo; en SmartScreen pulsa "Más información → Ejecutar de todas formas".',
  },
  {
    question: '¿Necesito servidor propio?',
    answer:
      'En LAN basta un comando con codedesk-rendezvous. Para redes distintas puedes desplegar deploy/docker-compose.yml con Caddy HTTPS y activar el relay cifrado de iroh (--relay).',
  },
  {
    question: '¿Funciona sin aceleración H.264 por hardware?',
    answer:
      'Sí. En la configuración P2P y en el modal rápido puedes elegir H.264 software compatible si el equipo no soporta Quick Sync / DXVA.',
  },
  {
    question: '¿Hay app nativa para Linux, macOS y móvil?',
    answer:
      'Hoy la app completa es para Windows x64. Linux y macOS disponen del servidor rendezvous propio y la interfaz ya se adapta a móvil (390×844); las apps nativas siguen en la hoja de ruta.',
  },
];
