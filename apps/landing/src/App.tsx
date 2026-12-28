// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { ArrowRight, ArrowUpRight, Download, Menu, X } from 'lucide-react';
import { useEffect, useRef, useState, type CSSProperties, type MouseEvent } from 'react';
import { Counter } from './components/Counter';
import { DownloadCombobox } from './components/DownloadCombobox';
import { LaptopFrame } from './components/LaptopFrame';
import { Reveal } from './components/Reveal';
import {
  BENCHMARKS,
  DOCS_URL,
  FACT_ROW_A,
  FACT_ROW_B,
  FAQS,
  HERO_PILLARS,
  LICENSE_URL,
  PLATFORMS,
  RELEASES_URL,
  REPO_URL,
  SECURITY_URL,
  STORY_STEPS,
} from './data/content';
import { Brand } from './shared/ui/brand';
import { Button } from './shared/ui/button';
import {
  AppleIcon,
  GitHubIcon,
  LinuxIcon,
  MinusIcon,
  MobileIcon,
  PillarSolidIcon,
  PlusIcon,
  StarIcon,
  WindowsIcon,
} from './shared/ui/icons';
import { formatStarCount, useGitHubStars } from './shared/lib/useGitHubStars';
import { useLatestRelease } from './shared/lib/useLatestRelease';

const NAV_LINKS = [
  { href: '#funciones', label: 'Funciones' },
  { href: '#como-funciona', label: 'Cómo funciona' },
  { href: '#descargas', label: 'Descargas' },
  { href: '#faq', label: 'FAQ' },
] as const;

const clamp01 = (v: number) => Math.max(0, Math.min(1, v));

export default function App() {
  const [menuOpen, setMenuOpen] = useState(false);
  const [openFaq, setOpenFaq] = useState<number | null>(0);
  const [wordmarkPos, setWordmarkPos] = useState({ x: 50, y: 50 });
  const { stars, bumped, markOutboundClick } = useGitHubStars();
  const { release, groups: downloadGroups } = useLatestRelease();
  const releaseUrl = release.htmlUrl || RELEASES_URL;

  const progressBarRef = useRef<HTMLDivElement>(null);
  const heroRef = useRef<HTMLElement>(null);
  const limeRef = useRef<HTMLElement>(null);
  const ctaRef = useRef<HTMLDivElement>(null);
  const cardRefs = useRef<Array<HTMLElement | null>>([]);

  useEffect(() => {
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    if (reduced) {
      limeRef.current?.style.setProperty('--fan-p', '1');
      ctaRef.current?.style.setProperty('--cta-p', '1');
      return;
    }

    let raf = 0;
    const update = () => {
      raf = 0;
      const vh = window.innerHeight || 900;
      const sy = window.scrollY;
      const maxScroll = Math.max(1, document.documentElement.scrollHeight - vh);

      if (progressBarRef.current) {
        progressBarRef.current.style.transform = `scaleX(${clamp01(sy / maxScroll)})`;
      }

      if (heroRef.current) {
        const heroP = clamp01(sy / (vh * 0.9));
        heroRef.current.style.setProperty('--hero-p', heroP.toFixed(4));
      }

      if (limeRef.current) {
        const rect = limeRef.current.getBoundingClientRect();
        // 0 when top enters bottom of viewport, 1 when well inside viewport
        const fanP = clamp01((vh * 0.92 - rect.top) / (vh * 0.95));
        limeRef.current.style.setProperty('--fan-p', fanP.toFixed(4));
      }

      // True Okayish sticky-deck fold: as the next card rises over card i, card i scales back slightly
      const cards = cardRefs.current;
      for (let i = 0; i < cards.length; i++) {
        const card = cards[i];
        if (!card) continue;
        const next = cards[i + 1];
        if (!next) {
          card.style.setProperty('--card-scale', '1');
          card.style.setProperty('--card-dim', '1');
          continue;
        }
        const nextRect = next.getBoundingClientRect();
        const cover = clamp01((vh * 0.85 - nextRect.top) / (vh * 0.65));
        const scale = 1 - cover * 0.065;
        const dim = 1 - cover * 0.22;
        card.style.setProperty('--card-scale', scale.toFixed(4));
        card.style.setProperty('--card-dim', dim.toFixed(4));
      }

      if (ctaRef.current) {
        const rect = ctaRef.current.getBoundingClientRect();
        const ctaP = clamp01((vh - rect.top) / (vh * 0.72));
        ctaRef.current.style.setProperty('--cta-p', ctaP.toFixed(4));
      }
    };

    const onScroll = () => {
      if (!raf) raf = requestAnimationFrame(update);
    };

    update();
    window.addEventListener('scroll', onScroll, { passive: true });
    window.addEventListener('resize', onScroll, { passive: true });
    return () => {
      window.removeEventListener('scroll', onScroll);
      window.removeEventListener('resize', onScroll);
      if (raf) cancelAnimationFrame(raf);
    };
  }, []);

  function handleWordmarkMove(event: MouseEvent<HTMLDivElement>) {
    const rect = event.currentTarget.getBoundingClientRect();
    setWordmarkPos({
      x: ((event.clientX - rect.left) / rect.width) * 100,
      y: ((event.clientY - rect.top) / rect.height) * 100,
    });
  }

  function platformIcon(id: string, size = 22) {
    if (id === 'windows') return <WindowsIcon size={size} />;
    if (id === 'linux') return <LinuxIcon size={size} />;
    if (id === 'macos') return <AppleIcon size={size} />;
    return <MobileIcon size={size} />;
  }

  return (
    <div className="landing">
      <div className="scroll-progress" ref={progressBarRef} aria-hidden="true" />

      {/* Dual fused floating capsule navbar */}
      <header className="nav-wrap">
        <div className="nav-capsules">
          <a href="#top" className="nav-brand-pill" aria-label="CodeDesk inicio">
            <Brand markOnly />
            <span>CodeDesk</span>
          </a>

          <div className="nav-links-pill">
            <nav className="nav-links" aria-label="Secciones principales">
              {NAV_LINKS.map(link => (
                <a key={link.href} href={link.href}>
                  {link.label}
                </a>
              ))}
            </nav>
            <DownloadCombobox
              label="Descargar"
              tagName={release.tagName}
              groups={downloadGroups}
              size="sm"
              className="nav-cta"
              align="end"
              triggerIconSize={14}
            />
            <button
              type="button"
              className="nav-menu-btn"
              aria-label={menuOpen ? 'Cerrar menú' : 'Abrir menú'}
              aria-expanded={menuOpen}
              onClick={() => setMenuOpen(o => !o)}
            >
              {menuOpen ? <X size={20} strokeWidth={2.6} /> : <Menu size={20} strokeWidth={2.6} />}
            </button>
          </div>
        </div>

        <div className={`mobile-menu ${menuOpen ? 'is-open' : ''}`}>
          <nav aria-label="Menú móvil">
            {NAV_LINKS.map(link => (
              <a key={link.href} href={link.href} onClick={() => setMenuOpen(false)}>
                {link.label}
                <ArrowUpRight size={17} strokeWidth={2.5} />
              </a>
            ))}
            <a href={REPO_URL} target="_blank" rel="noreferrer" onClick={() => setMenuOpen(false)}>
              GitHub
              <GitHubIcon size={17} />
            </a>
          </nav>
        </div>
      </header>

      <main id="top">
        {/* 1. Hero + animated edge-to-edge asymmetrical staircase */}
        <section className="hero" ref={heroRef}>
          <div className="hero-top">
            <h1 className="hero-title hero-anim d-0">
              Tu escritorio{' '}
              <span className="hero-mark" aria-hidden="true">
                <Brand markOnly />
              </span>{' '}
              sin nube.
            </h1>

            <p className="hero-subtitle hero-anim d-1">
              Conecta a tu PC desde Windows o Android con conexiones P2P cifradas.
              App de escritorio y APK Android de pruebas. Código abierto por Naiker Codes.
            </p>

            <div className="hero-ctas hero-anim d-2">
              <DownloadCombobox
                label={`Descargar ${release.tagName}`}
                tagName={release.tagName}
                groups={downloadGroups}
                size="lg"
              />
              <Button asChild variant="outline" size="lg" className="github-star-btn">
                <a
                  href={REPO_URL}
                  target="_blank"
                  rel="noreferrer"
                  onClick={markOutboundClick}
                >
                  <GitHubIcon size={18} />
                  <span>GitHub</span>
                  {stars !== null && (
                    <span className={`star-count ${bumped ? 'is-bumped' : ''}`} aria-label={`${stars} estrellas en GitHub`}>
                      <StarIcon size={14} />
                      {formatStarCount(stars)}
                    </span>
                  )}
                </a>
              </Button>
            </div>
          </div>

          <div className="staircase" aria-label="Pilares de CodeDesk">
            {HERO_PILLARS.map((pillar, idx) => {
              const distFromCenter = Math.abs(idx - 3);
              return (
                <a
                  key={pillar.id}
                  href="#funciones"
                  className={`stair-col side-${pillar.side}`}
                  style={
                    {
                      '--col-h': `${pillar.heightPct}%`,
                      '--col-bg': pillar.bg,
                      '--col-fg': pillar.fg,
                      '--col-delay': `${0.12 + distFromCenter * 0.07}s`,
                      '--col-speed': `${1 + distFromCenter * 0.25}`,
                    } as CSSProperties
                  }
                >
                  <span className="stair-icon">
                    <PillarSolidIcon id={pillar.id} size={42} />
                  </span>
                  <strong className="stair-label">{pillar.label}</strong>
                  <span className="stair-note">{pillar.note}</span>
                </a>
              );
            })}
          </div>
        </section>

        {/* 2. Full-bleed lime band with photorealistic MacBook + Phone + Front Laptop fan */}
        <section id="funciones" className="band-lime" ref={limeRef}>
          <div className="container band-lime-head">
            <Reveal>
              <h2>
                Todo tu equipo,
                <br />
                en cada pantalla.
              </h2>
              <p>
                App para Windows x64, cliente Android disponible como APK de pruebas y servidor
                rendezvous propio en Linux y macOS.
              </p>
            </Reveal>

            <Reveal delay={90} className="spec-triad">
              <div>
                <strong>QUIC · TLS 1.3</strong>
                <span>iroh 1.7.0 directo</span>
              </div>
              <div>
                <strong>D3D11 zero-copy</strong>
                <span>Quick Sync / DXVA</span>
              </div>
              <div>
                <strong>AGPL-3.0-only</strong>
                <span>Naiker Codes</span>
              </div>
            </Reveal>
          </div>

          <div className="mockup-fan">
            <div className="fan-item fan-phone">
              <div className="device-phone">
                <div className="device-phone-speaker" aria-hidden="true" />
                <img src="./screenshots/inicio-movil-claro.png" alt="CodeDesk en pantalla móvil" />
              </div>
            </div>

            <div className="fan-item fan-center">
              <LaptopFrame
                src="./screenshots/inicio-claro.png"
                alt="CodeDesk escritorio principal en laptop realista"
              />
            </div>

            <div className="fan-item fan-angled">
              <img
                src="./mockups/laptop-angled.webp"
                alt="CodeDesk introducción animada en MacBook Pro"
                className="angled-laptop-img"
              />
            </div>
          </div>
        </section>

        {/* 3. Deep pine canvas with scroll-folding giant-numbered story cards */}
        <section id="como-funciona" className="band-pine">
          <div className="container">
            <Reveal className="band-pine-head">
              <h2>Cuatro pasos. Y a trabajar.</h2>
              <p>Autenticación mutua, permisos explícitos y corte instantáneo con Esc.</p>
            </Reveal>

            <div className="story-stack">
              {STORY_STEPS.map((step, idx) => (
                <article
                  key={step.number}
                  ref={el => {
                    cardRefs.current[idx] = el;
                  }}
                  className={`story-card ${idx === 0 ? 'has-beam is-beam-lime' : ''}`}
                  style={
                    {
                      '--stack-i': idx,
                      '--card-bg': step.bg,
                      '--card-fg': step.fg,
                      '--card-muted': step.muted,
                    } as CSSProperties
                  }
                >
                  <div className="story-copy">
                    <span className="story-big-num">{step.number}</span>
                    <h3>{step.title}</h3>
                    <p>{step.body}</p>
                    <span className="story-chip">{step.chip}</span>
                  </div>

                  <div className={`story-devices type-${step.deviceType}`}>
                    <LaptopFrame src={step.image} alt={step.alt} className="story-laptop" />
                    {step.secondaryImage && (
                      <div className="story-phone-float">
                        <div className="device-phone-speaker is-sm" aria-hidden="true" />
                        <img src={step.secondaryImage} alt={step.secondaryAlt} />
                      </div>
                    )}
                  </div>
                </article>
              ))}
            </div>
          </div>
        </section>

        {/* 4. Full-bleed mint marquee of large bold engineering guarantee cards */}
        <section className="band-mint" aria-label="Garantías técnicas de CodeDesk">
          <div className="container band-mint-head">
            <Reveal>
              <h2>
                Hecho para fluidez.
                <br />
                No para prometer.
              </h2>
              <p>Arquitectura verificada con pruebas reales sobre hardware y loopback P2P.</p>
            </Reveal>
          </div>

          <div className="fact-marquee">
            <div className="fact-row move-left">
              {[...FACT_ROW_A, ...FACT_ROW_A].map((card, i) => (
                <div
                  key={`a-${i}`}
                  className="fact-card"
                  style={
                    {
                      '--f-bg': card.bg,
                      '--f-fg': card.fg,
                      '--f-tag': card.tagColor,
                    } as CSSProperties
                  }
                >
                  <p>{card.text}</p>
                  <span>{card.tag}</span>
                </div>
              ))}
            </div>

            <div className="fact-row move-right">
              {[...FACT_ROW_B, ...FACT_ROW_B].map((card, i) => (
                <div
                  key={`b-${i}`}
                  className="fact-card"
                  style={
                    {
                      '--f-bg': card.bg,
                      '--f-fg': card.fg,
                      '--f-tag': card.tagColor,
                    } as CSSProperties
                  }
                >
                  <p>{card.text}</p>
                  <span>{card.tag}</span>
                </div>
              ))}
            </div>
          </div>
        </section>

        {/* 5. Asymmetric flat solid benchmark blocks */}
        <section className="band-light">
          <div className="container">
            <Reveal className="band-light-head">
              <h2>
                Rápido de verdad.
                <br />
                Ligero al instalar.
              </h2>
            </Reveal>

            <div className="bench-grid">
              {BENCHMARKS.map((stat, idx) => (
                <Reveal key={stat.label} delay={idx * 90} className="bench-card">
                  <div
                    className={`bench-inner ${idx === 0 ? 'has-beam is-beam-lime' : ''}`}
                    style={
                      {
                        '--b-bg': stat.bg,
                        '--b-fg': stat.fg,
                        '--b-label': stat.labelColor,
                      } as CSSProperties
                    }
                  >
                    <span className="bench-label">{stat.label}</span>
                    <strong className="bench-num">
                      <Counter value={stat.value} decimals={stat.decimals} suffix={stat.suffix} />
                    </strong>
                  </div>
                </Reveal>
              ))}
            </div>
            <p className="bench-note">
              Medido en el binario release v0.1.0 (Intel UHD Graphics 630, captura → Present con
              patrón sintético). La latencia entrada → pantalla en red distinta se mide aparte.
            </p>
          </div>
        </section>

        {/* 6. Downloads & platform matrix */}
        <section id="descargas" className="band-downloads">
          <div className="container">
            <Reveal className="band-light-head">
              <h2>
                Windows y Android.
                <br />
                Tu PC, también desde el teléfono.
              </h2>
            </Reveal>

            <div className="platforms-grid">
              {PLATFORMS.filter(platform => platform.id !== 'ios').map((platform, idx) => {
                const group = downloadGroups.find(g => g.id === platform.id);
                const downloadItems =
                  group?.items.filter(item => item.action === 'download') ?? [];
                const isWin = platform.id === 'windows';
                const androidBuild = platform.id === 'android'
                  ? group?.items.find(item => item.action === 'external') : undefined;
                const isDisabled = Boolean(platform.disabled) || (!isWin && downloadItems.length === 0 && !androidBuild);
                const status = isWin ? `Disponible ${release.tagName}` : platform.status;
                const actionLabel = isWin ? `Descargar ${release.tagName}` : platform.actionLabel;
                const artifacts =
                  group && downloadItems.length > 0 && (isWin || platform.id === 'android')
                    ? downloadItems.map(item =>
                        item.size
                          ? `${item.label.replace(/^Instalador |^Versión |^Servidor /, '')} (${item.size})`
                          : item.label,
                      )
                    : platform.artifacts;
                return (
                  <Reveal
                    key={platform.id}
                    delay={idx * 75}
                    className={`platform-card ${platform.available ? 'is-primary' : ''} ${isDisabled ? 'is-disabled' : ''}`}
                  >
                    <div className="platform-top">
                      <span className="platform-icon">{platformIcon(platform.id)}</span>
                      <span className="platform-status">{status}</span>
                    </div>
                    <h3>{platform.name}</h3>
                    <p>{platform.description}</p>
                    <ul>
                      {artifacts.map(item => (
                        <li key={item}>{item}</li>
                      ))}
                    </ul>
                    {isDisabled ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="platform-btn"
                        disabled
                      >
                        {platform.actionLabel}
                      </Button>
                    ) : androidBuild ? (
                      <Button asChild size="sm" className="platform-btn">
                        <a href={androidBuild.href} target="_blank" rel="noopener noreferrer">
                          <ArrowUpRight size={15} aria-hidden="true" />
                          Obtener APK
                        </a>
                      </Button>
                    ) : group && downloadItems.length > 1 ? (
                      <DownloadCombobox
                        label={actionLabel}
                        tagName={release.tagName}
                        groups={[{ id: group.id, label: group.label, items: downloadItems }]}
                        size="sm"
                        variant={platform.available ? 'default' : 'outline'}
                        className="platform-btn"
                        triggerIcon={platformIcon(platform.id, 15)}
                        subtitle="Elige tu variante"
                        searchPlaceholder={`Buscar variante de ${platform.name}…`}
                        showFooterLink={false}
                        align={platform.id === 'macos' ? 'end' : 'start'}
                      />
                    ) : downloadItems.length === 1 ? (
                      <Button
                        asChild
                        variant={platform.available ? 'default' : 'outline'}
                        size="sm"
                        className="platform-btn"
                      >
                        <a href={downloadItems[0].href} download rel="noopener noreferrer">
                          <Download size={15} strokeWidth={2.5} aria-hidden="true" />
                          Descargar
                        </a>
                      </Button>
                    ) : (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="platform-btn"
                        disabled
                      >
                        Trabajando
                      </Button>
                    )}
                  </Reveal>
                );
              })}
            </div>
            <p className="platform-note">
              Android: abre una compilación correcta y descarga la APK en Artifacts (requiere cuenta de GitHub).
              iOS sigue en la hoja de ruta.
            </p>
          </div>
        </section>

        {/* 7. Full-bleed emerald FAQ */}
        <section id="faq" className="band-emerald">
          <div className="container faq-wrap">
            <Reveal className="faq-head">
              <h2>
                ¿Preguntas?
                <br />
                Bien.
              </h2>
            </Reveal>

            <div className="faq-list">
              {FAQS.map((faq, idx) => {
                const isOpen = openFaq === idx;
                return (
                  <Reveal key={faq.question} delay={idx * 45}>
                    <div className={`faq-item ${isOpen ? 'is-open' : ''}`}>
                      <button
                        type="button"
                        className="faq-trigger"
                        aria-expanded={isOpen}
                        onClick={() => setOpenFaq(isOpen ? null : idx)}
                      >
                        <span className="faq-num">{String(idx + 1).padStart(2, '0')}</span>
                        <span className="faq-q">{faq.question}</span>
                        <span className="faq-toggle" aria-hidden="true">
                          {isOpen ? <MinusIcon size={17} /> : <PlusIcon size={17} />}
                        </span>
                      </button>
                      <div className="faq-panel">
                        <div>
                          <p>{faq.answer}</p>
                        </div>
                      </div>
                    </div>
                  </Reveal>
                );
              })}
            </div>
          </div>
        </section>

        {/* 8. Giant scroll-expanding curved lime CTA slab into deep-pine footer */}
        <section className="cta-slab-wrap">
          <div className="cta-slab" ref={ctaRef}>
            <h2>Obtén CodeDesk</h2>
            <p>Gratis y abierto bajo AGPL-3.0. Disponible para Windows y como APK de pruebas para Android.</p>
            <div className="hero-ctas">
              <DownloadCombobox
                label={`Descargar ${release.tagName}`}
                tagName={release.tagName}
                groups={downloadGroups}
                size="lg"
                side="top"
                className="cta-dark-btn"
              />
              <Button asChild variant="outline" size="lg" className="cta-light-btn">
                <a href={DOCS_URL} target="_blank" rel="noreferrer">
                  Guía de pruebas
                  <ArrowRight size={18} strokeWidth={2.6} />
                </a>
              </Button>
            </div>
          </div>
        </section>
      </main>

      <footer className="footer">
        <div className="container">
          <div className="footer-top">
            <div className="footer-copy">
              <strong>
                ¿Listo para conectar?
                <br />
                Sin cuentas ni nube.
              </strong>
              <div className="footer-store-row">
                <a href={releaseUrl} target="_blank" rel="noreferrer" className="store-badge">
                  <WindowsIcon size={20} />
                  <span>
                    <small>Disponible en</small>
                    Windows x64
                  </span>
                </a>
                <a
                  href={REPO_URL}
                  target="_blank"
                  rel="noreferrer"
                  className="store-badge"
                  onClick={markOutboundClick}
                >
                  <GitHubIcon size={20} />
                  <span>
                    <small>{stars !== null ? `${formatStarCount(stars)} ${stars === 1 ? 'estrella' : 'estrellas'}` : 'Código en'}</small>
                    GitHub
                  </span>
                </a>
              </div>
            </div>

            <div className="footer-links">
              <div>
                <strong>Producto</strong>
                <a href="#funciones">Funciones</a>
                <a href="#como-funciona">Cómo funciona</a>
                <a href="#descargas">Descargas</a>
                <a href="#faq">FAQ</a>
              </div>
              <div>
                <strong>Proyecto</strong>
                <a href={REPO_URL} target="_blank" rel="noreferrer">Repositorio</a>
                <a href={RELEASES_URL} target="_blank" rel="noreferrer">Releases</a>
                <a href={SECURITY_URL} target="_blank" rel="noreferrer">Seguridad</a>
                <a href={LICENSE_URL} target="_blank" rel="noreferrer">AGPL-3.0</a>
              </div>
            </div>
          </div>

          <div
            className="footer-wordmark"
            onMouseMove={handleWordmarkMove}
            style={
              {
                '--mx': `${wordmarkPos.x}%`,
                '--my': `${wordmarkPos.y}%`,
              } as CSSProperties
            }
            aria-hidden="true"
          >
            CodeDesk.
          </div>

          <div className="footer-bottom">
            <span>© 2026 Naiker Codes · Licencia AGPL-3.0-only</span>
            <span>Implementación original · Sin código copiado de RustDesk</span>
          </div>
        </div>
      </footer>
    </div>
  );
}
