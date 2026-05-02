import type { ApplicationDraftResponse, AutomationStage, RuntimeRequest } from './types';

let lastDraft: ApplicationDraftResponse | undefined;

const statusEl = mustElement<HTMLParagraphElement>('status');
const backendUrlEl = mustElement<HTMLInputElement>('backendUrl');
const emailEl = mustElement<HTMLInputElement>('email');
const passwordEl = mustElement<HTMLInputElement>('password');
const stageEl = mustElement<HTMLSelectElement>('stage');
const aiFallbackEl = mustElement<HTMLInputElement>('aiFallback');
const draftMetaEl = mustElement<HTMLDivElement>('draftMeta');
const downloadResumeEl = mustElement<HTMLButtonElement>('downloadResume');
const suggestionsEl = mustElement<HTMLUListElement>('suggestions');
const skippedEl = mustElement<HTMLUListElement>('skipped');

mustElement<HTMLButtonElement>('login').addEventListener('click', () => loginOrRegister('LOGIN'));
mustElement<HTMLButtonElement>('register').addEventListener('click', () => loginOrRegister('REGISTER'));
mustElement<HTMLButtonElement>('detect').addEventListener('click', detectFields);
mustElement<HTMLButtonElement>('draft').addEventListener('click', requestDraft);
mustElement<HTMLButtonElement>('fill').addEventListener('click', fillReviewed);
downloadResumeEl.addEventListener('click', downloadResume);
backendUrlEl.addEventListener('change', saveBackendUrl);

void init();

async function init(): Promise<void> {
  const response = await send({ type: 'GET_SETTINGS' });
  const settings = response.settings as { backendUrl?: string; token?: string };
  backendUrlEl.value = settings.backendUrl ?? 'http://localhost:3000';
  setStatus(settings.token ? 'Logged in. Ready to detect application fields.' : 'Login to OhJob backend.');
}

async function saveBackendUrl(): Promise<void> {
  await send({ type: 'SAVE_SETTINGS', settings: { backendUrl: backendUrlEl.value.trim() } });
  setStatus('Backend URL saved.');
}

async function loginOrRegister(type: 'LOGIN' | 'REGISTER'): Promise<void> {
  try {
    await saveBackendUrl();
    const email = emailEl.value.trim();
    const password = passwordEl.value;
    if (!email || !password) throw new Error('Email and password are required.');
    if (type === 'LOGIN') {
      await send({ type: 'LOGIN', email, password });
    } else {
      await send({ type: 'REGISTER', email, password, displayName: email.split('@')[0] ?? email });
    }
    setStatus(type === 'LOGIN' ? 'Logged in.' : 'Registered and logged in.');
  } catch (error) {
    setStatus(errorMessage(error));
  }
}

async function detectFields(): Promise<void> {
  try {
    const response = await send({ type: 'DETECT_ACTIVE_TAB' });
    const detected = response.detected as { adapter: string; fields: unknown[]; page_text?: string };
    setStatus(`Detected ${detected.fields.length} fields via ${detected.adapter} adapter. Captured ${detected.page_text?.length ?? 0} JD characters.`);
  } catch (error) {
    setStatus(errorMessage(error));
  }
}

async function requestDraft(): Promise<void> {
  try {
    const response = await send({
      type: 'REQUEST_DRAFT',
      stage: Number(stageEl.value) as AutomationStage,
      useAiFallback: aiFallbackEl.checked
    });
    lastDraft = response.draft as ApplicationDraftResponse;
    renderDraft(lastDraft);
    setStatus(`Drafted ${lastDraft.form_fill.suggestions.length} fill suggestions from ${lastDraft.selected_evidence.length} selected evidence items. Review before filling.`);
  } catch (error) {
    setStatus(errorMessage(error));
  }
}

async function fillReviewed(): Promise<void> {
  try {
    if (!lastDraft) throw new Error('Generate a draft first.');
    const response = await send({ type: 'FILL_ACTIVE_TAB', draft: lastDraft.form_fill });
    setStatus(`Filled ${String(response.applied ?? 0)} reviewed fields. Submit is never automatic.`);
  } catch (error) {
    setStatus(errorMessage(error));
  }
}

async function downloadResume(): Promise<void> {
  try {
    if (!lastDraft) throw new Error('Generate a draft first.');
    const response = await send({
      type: 'DOWNLOAD_RESUME',
      compiledPdfUrl: lastDraft.resume.compiled_pdf_url,
      filename: lastDraft.resume.filename_hint
    });
    const dataUrl = response.dataUrl;
    const filename = response.filename;
    if (typeof dataUrl !== 'string' || typeof filename !== 'string') {
      throw new Error('Resume download response was invalid.');
    }
    const link = document.createElement('a');
    link.href = dataUrl;
    link.download = filename;
    link.click();
    setStatus(`Downloaded ${filename}. Manually upload it to resume file fields.`);
  } catch (error) {
    setStatus(errorMessage(error));
  }
}

function renderDraft(draft: ApplicationDraftResponse): void {
  draftMetaEl.innerHTML = [
    `<div><strong>Preset:</strong> ${escapeHtml(draft.preset)}</div>`,
    `<div><strong>Snapshot:</strong> ${escapeHtml(draft.snapshot_id)}</div>`,
    `<div><strong>Selected evidence:</strong> ${draft.selected_evidence.length}</div>`,
    `<div><strong>Resume upload:</strong> ${escapeHtml(draft.resume.upload_policy)}</div>`
  ].join('');
  downloadResumeEl.disabled = false;

  suggestionsEl.replaceChildren(
    ...draft.form_fill.suggestions.map((suggestion) => {
      const li = document.createElement('li');
      li.innerHTML = `<strong>${escapeHtml(suggestion.field_key)}</strong>: ${escapeHtml(suggestion.value)}<br><span class="meta">${Math.round(
        suggestion.confidence * 100
      )}% · ${escapeHtml(suggestion.source)} · ${escapeHtml(suggestion.reason)}</span>${
        suggestion.sensitive ? '<br><span class="sensitive">sensitive explicit answer</span>' : ''
      }`;
      return li;
    })
  );
  skippedEl.replaceChildren(
    ...draft.form_fill.skipped.map((skipped) => {
      const li = document.createElement('li');
      li.innerHTML = `<strong>${escapeHtml(skipped.field_key)}</strong>: ${escapeHtml(skipped.reason)}${
        skipped.sensitive ? ' <span class="sensitive">sensitive</span>' : ''
      }`;
      return li;
    })
  );
}

async function send(message: RuntimeRequest): Promise<Record<string, unknown>> {
  const response = await chrome.runtime.sendMessage(message) as { ok?: boolean; error?: string } & Record<string, unknown>;
  if (!response?.ok) {
    throw new Error(response?.error ?? 'Extension request failed.');
  }
  return response;
}

function mustElement<T extends HTMLElement>(id: string): T {
  const element = document.getElementById(id);
  if (!element) throw new Error(`Missing popup element #${id}`);
  return element as T;
}

function setStatus(value: string): void {
  statusEl.textContent = value;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function escapeHtml(value: string): string {
  return value.replace(/[&<>'"]/g, (char) => {
    const entities: Record<string, string> = {
      '&': '&amp;',
      '<': '&lt;',
      '>': '&gt;',
      "'": '&#39;',
      '"': '&quot;'
    };
    return entities[char] ?? char;
  });
}
