import { DEFAULT_BACKEND_URL, createApplicationDraft, downloadResumePdfDataUrl, getContext, login, register } from './api';
import type { ContentRequest, DetectedForm, ExtensionSettings, RuntimeRequest } from './types';

chrome.runtime.onInstalled.addListener(async () => {
  const settings = await getSettings();
  if (!settings.backendUrl) {
    await saveSettings({ backendUrl: DEFAULT_BACKEND_URL });
  }
});

chrome.runtime.onMessage.addListener((message: RuntimeRequest, _sender, sendResponse) => {
  handleMessage(message)
    .then((payload) => sendResponse({ ok: true, ...payload }))
    .catch((error) => sendResponse({ ok: false, error: error instanceof Error ? error.message : String(error) }));
  return true;
});

async function handleMessage(message: RuntimeRequest): Promise<Record<string, unknown>> {
  if (message.type === 'GET_SETTINGS') {
    return { settings: await getSettings() };
  }
  if (message.type === 'SAVE_SETTINGS') {
    await saveSettings(message.settings);
    return { settings: await getSettings() };
  }
  if (message.type === 'LOGIN') {
    const settings = await getSettings();
    const auth = await login(settings, message.email, message.password);
    await saveSettings({ ...settings, token: auth.token });
    return { auth, settings: await getSettings() };
  }
  if (message.type === 'REGISTER') {
    const settings = await getSettings();
    const auth = await register(settings, message.email, message.password, message.displayName);
    await saveSettings({ ...settings, token: auth.token });
    return { auth, settings: await getSettings() };
  }
  if (message.type === 'LOGOUT') {
    const settings = await getSettings();
    await saveSettings({ backendUrl: settings.backendUrl });
    return { settings: await getSettings() };
  }
  if (message.type === 'GET_CONTEXT') {
    return { context: await getContext(await requireTokenSettings()) };
  }
  if (message.type === 'DETECT_ACTIVE_TAB') {
    return { detected: await detectActiveTab() };
  }
  if (message.type === 'REQUEST_DRAFT') {
    const settings = await requireTokenSettings();
    const detected = await detectActiveTab();
    const draft = await createApplicationDraft(settings, {
      page_url: detected.page_url,
      page_title: detected.page_title,
      page_text: detected.page_text,
      adapter: detected.adapter,
      automation_stage: message.stage,
      use_ai_fallback: message.useAiFallback,
      fields: detected.fields
    });
    return { detected, draft };
  }
  if (message.type === 'FILL_ACTIVE_TAB') {
    const tabId = await activeTabId();
    const response = await sendToTab<{ applied: number }>(tabId, { type: 'APPLY_DRAFT', draft: message.draft });
    return response;
  }
  if (message.type === 'DOWNLOAD_RESUME') {
    return downloadResumePdfDataUrl(await requireTokenSettings(), message.compiledPdfUrl, message.filename);
  }
  return {};
}

async function getSettings(): Promise<ExtensionSettings> {
  const stored = await chrome.storage.local.get(['backendUrl', 'token']);
  const settings: ExtensionSettings = {
    backendUrl: typeof stored.backendUrl === 'string' ? stored.backendUrl : DEFAULT_BACKEND_URL
  };
  if (typeof stored.token === 'string') {
    settings.token = stored.token;
  }
  return settings;
}

async function saveSettings(settings: ExtensionSettings): Promise<void> {
  const next: Record<string, string> = { backendUrl: settings.backendUrl || DEFAULT_BACKEND_URL };
  if (settings.token) {
    next.token = settings.token;
  }
  await chrome.storage.local.clear();
  await chrome.storage.local.set(next);
}

async function requireTokenSettings(): Promise<ExtensionSettings> {
  const settings = await getSettings();
  if (!settings.token) {
    throw new Error('Login required before using OhJob autofill.');
  }
  return settings;
}

async function detectActiveTab(): Promise<DetectedForm> {
  const tabId = await activeTabId();
  return sendToTab<DetectedForm>(tabId, { type: 'DETECT_FIELDS' });
}

async function activeTabId(): Promise<number> {
  const tabs = await chrome.tabs.query({ active: true, currentWindow: true });
  const tabId = tabs[0]?.id;
  if (typeof tabId !== 'number') {
    throw new Error('No active tab available.');
  }
  return tabId;
}

async function sendToTab<T>(tabId: number, message: ContentRequest): Promise<T> {
  const response = await chrome.tabs.sendMessage(tabId, message) as { ok?: boolean; error?: string } & T;
  if (!response?.ok) {
    throw new Error(response?.error ?? 'Content script did not respond.');
  }
  const { ok: _ok, error: _error, ...payload } = response;
  return payload as T;
}
