/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_LATEST_RELEASE?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
