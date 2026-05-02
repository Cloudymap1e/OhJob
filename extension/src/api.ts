import type { ApplicationDraftResponse, AuthResponse, ExtensionContextResponse, ExtensionSettings, FormFillDraftResponse } from './types';

export const DEFAULT_BACKEND_URL = 'http://localhost:3000';

export async function apiFetch<T>(
  settings: ExtensionSettings,
  path: string,
  init: RequestInit = {}
): Promise<T> {
  const backendUrl = (settings.backendUrl || DEFAULT_BACKEND_URL).replace(/\/$/, '');
  const headers = new Headers(init.headers);
  headers.set('content-type', headers.get('content-type') ?? 'application/json');
  if (settings.token) {
    headers.set('authorization', `Bearer ${settings.token}`);
  }

  const response = await fetch(`${backendUrl}${path}`, { ...init, headers });
  if (!response.ok) {
    const text = await response.text();
    throw new Error(text || `Request failed with ${response.status}`);
  }
  return (await response.json()) as T;
}

export async function login(settings: ExtensionSettings, email: string, password: string): Promise<AuthResponse> {
  return apiFetch<AuthResponse>(settings, '/auth/login', {
    method: 'POST',
    body: JSON.stringify({ email, password })
  });
}

export async function register(
  settings: ExtensionSettings,
  email: string,
  password: string,
  displayName?: string
): Promise<AuthResponse> {
  return apiFetch<AuthResponse>(settings, '/auth/register', {
    method: 'POST',
    body: JSON.stringify({ email, password, display_name: displayName })
  });
}

export async function getContext(settings: ExtensionSettings): Promise<ExtensionContextResponse> {
  return apiFetch<ExtensionContextResponse>(settings, '/api/extension/context');
}

export async function draftFormFill(
  settings: ExtensionSettings,
  input: {
    page_url: string;
    adapter: string;
    automation_stage: number;
    use_ai_fallback: boolean;
    fields: unknown[];
  }
): Promise<FormFillDraftResponse> {
  return apiFetch<FormFillDraftResponse>(settings, '/api/form-fill/draft', {
    method: 'POST',
    body: JSON.stringify(input)
  });
}

export async function createApplicationDraft(
  settings: ExtensionSettings,
  input: {
    page_url: string;
    page_title: string;
    page_text: string;
    adapter: string;
    automation_stage: number;
    use_ai_fallback: boolean;
    fields: unknown[];
  }
): Promise<ApplicationDraftResponse> {
  return apiFetch<ApplicationDraftResponse>(settings, '/api/application-drafts', {
    method: 'POST',
    body: JSON.stringify(input)
  });
}

export async function downloadResumePdfDataUrl(
  settings: ExtensionSettings,
  compiledPdfUrl: string,
  filename: string
): Promise<{ filename: string; dataUrl: string }> {
  const backendUrl = (settings.backendUrl || DEFAULT_BACKEND_URL).replace(/\/$/, '');
  const headers = new Headers();
  if (settings.token) {
    headers.set('authorization', `Bearer ${settings.token}`);
  }
  const response = await fetch(`${backendUrl}${compiledPdfUrl}`, {
    headers
  });
  if (!response.ok) {
    const text = await response.text();
    throw new Error(text || `Resume download failed with ${response.status}`);
  }
  const buffer = await response.arrayBuffer();
  const base64 = arrayBufferToBase64(buffer);
  return { filename, dataUrl: `data:application/pdf;base64,${base64}` };
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  let binary = '';
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  return btoa(binary);
}
