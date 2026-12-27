// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { Component, type ErrorInfo, type ReactNode } from 'react';
import { AlertTriangle, RotateCcw } from 'lucide-react';
import { Button } from './button';
import './error-boundary.css';

interface ErrorBoundaryProps {
  children: ReactNode;
  title?: string;
  description?: string;
  compact?: boolean;
  resetKey?: string | number | boolean;
}

interface ErrorBoundaryState {
  error: Error | null;
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('ErrorBoundary capturó un error de render:', error, info.componentStack);
  }

  componentDidUpdate(prevProps: ErrorBoundaryProps) {
    if (this.state.error && prevProps.resetKey !== this.props.resetKey) {
      this.setState({ error: null });
    }
  }

  private handleRetry = () => {
    this.setState({ error: null });
  };

  private handleReload = () => {
    window.location.reload();
  };

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;

    const {
      compact = false,
      title = 'Algo no se pudo mostrar.',
      description = 'Ocurrió un error inesperado en esta vista. Puedes reintentar sin perder tus datos guardados.',
    } = this.props;

    const card = (
      <div className={`error-boundary-card dotted ${compact ? 'is-compact' : ''}`} role="alert">
        <span className="error-boundary-icon" aria-hidden="true">
          <AlertTriangle size={19} />
        </span>
        <h2>{title}</h2>
        <p>{description}</p>
        {error.message && (
          <code className="error-boundary-detail">{error.message.slice(0, 180)}</code>
        )}
        <div className="error-boundary-actions">
          <Button variant="outline" size="sm" onClick={this.handleRetry}>
            <RotateCcw size={14} />
            Reintentar
          </Button>
          {!compact && (
            <Button size="sm" onClick={this.handleReload}>
              Recargar app
            </Button>
          )}
        </div>
      </div>
    );

    if (compact) return card;
    return <div className="error-boundary-shell">{card}</div>;
  }
}
