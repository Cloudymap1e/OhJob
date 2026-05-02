import { applyDraft, collectFields } from './autofill';
import type { ContentRequest } from './types';

chrome.runtime.onMessage.addListener((message: ContentRequest, _sender, sendResponse) => {
  try {
    if (message.type === 'DETECT_FIELDS') {
      sendResponse({ ok: true, detected: collectFields(document, location.href) });
      return true;
    }
    if (message.type === 'APPLY_DRAFT') {
      const applied = applyDraft(document, message.draft);
      sendResponse({ ok: true, applied });
      return true;
    }
  } catch (error) {
    sendResponse({ ok: false, error: error instanceof Error ? error.message : String(error) });
    return true;
  }
  return false;
});
