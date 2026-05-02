import { detectAdapter } from './adapters';
import type { DetectedForm, FormFieldDescriptor, FormFillDraftResponse, FormFillSuggestion } from './types';

type FillableElement = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;

type DocumentContext = {
  documentRef: Document;
  keyPrefix: string;
};

const BLOCKED_INPUT_TYPES = new Set(['button', 'checkbox', 'color', 'hidden', 'image', 'radio', 'range', 'reset', 'submit']);
const MAX_PAGE_TEXT_CHARS = 30_000;

export function collectFields(documentRef: Document = document, urlText = location.href): DetectedForm {
  const contexts = collectDocumentContexts(documentRef);
  const fields = contexts.flatMap(({ documentRef: currentDocument, keyPrefix }) =>
    Array.from(currentDocument.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>('input, select, textarea'))
      .filter(isFillableElement)
      .map((element, index) => descriptorForElement(currentDocument, element, index, keyPrefix))
  );

  return {
    adapter: detectAdapter(urlText),
    page_url: urlText,
    page_title: documentRef.title ?? '',
    page_text: collectPageText(contexts),
    fields
  };
}

export function applyDraft(documentRef: Document, draft: FormFillDraftResponse): number {
  const contexts = collectDocumentContexts(documentRef);
  let applied = 0;
  for (const suggestion of draft.suggestions) {
    if (!shouldApplySuggestion(suggestion)) {
      continue;
    }
    const element = findElementByFieldKey(contexts, suggestion.field_key);
    if (!element || !isFillableElement(element)) {
      continue;
    }
    if (isInputElement(element) && element.type.toLowerCase() === 'file') {
      continue;
    }
    setElementValue(element, suggestion.value);
    applied += 1;
  }
  return applied;
}

function shouldApplySuggestion(suggestion: FormFillSuggestion): boolean {
  // The extension never submits forms. Stage 1 requires explicit user click in the popup,
  // and low-confidence values stay out of the page even after review.
  return suggestion.confidence >= 0.8 && suggestion.value.trim().length > 0;
}

function descriptorForElement(documentRef: Document, element: FillableElement, index: number, keyPrefix: string): FormFieldDescriptor {
  const label = labelForElement(documentRef, element);
  const fieldKey = stableFieldKey(element, label, index, keyPrefix);
  element.dataset.ohjobFieldKey = fieldKey;

  const options = isSelectElement(element)
    ? Array.from(element.options).map((option) => option.text.trim()).filter(Boolean)
    : [];

  const descriptor: FormFieldDescriptor = {
    field_key: fieldKey,
    label,
    name: element.getAttribute('name') ?? '',
    input_type: isInputElement(element) ? element.type : element.tagName.toLowerCase(),
    options
  };
  const autocomplete = element.getAttribute('autocomplete');
  if (autocomplete) descriptor.autocomplete = autocomplete;
  if (element.value) descriptor.current_value = element.value;
  return descriptor;
}

function findElementByFieldKey(contexts: DocumentContext[], fieldKey: string): FillableElement | null {
  for (const { documentRef } of contexts) {
    const element = documentRef.querySelector('[data-ohjob-field-key="' + cssEscape(fieldKey) + '"]');
    if (element && isFillableElement(element)) {
      return element;
    }
  }
  return null;
}

function collectDocumentContexts(rootDocument: Document): DocumentContext[] {
  const out: DocumentContext[] = [{ documentRef: rootDocument, keyPrefix: '' }];
  const seen = new Set<Document>([rootDocument]);

  function visit(currentDocument: Document, prefix: string): void {
    const frames = Array.from(currentDocument.querySelectorAll('iframe'));
    frames.forEach((frame, index) => {
      if (!isVisible(frame)) {
        return;
      }
      const frameDocument = readableFrameDocument(frame);
      if (!frameDocument || seen.has(frameDocument)) {
        return;
      }
      seen.add(frameDocument);
      const nextPrefix = `${prefix}frame${index}_`;
      out.push({ documentRef: frameDocument, keyPrefix: nextPrefix });
      visit(frameDocument, nextPrefix);
    });
  }

  visit(rootDocument, '');
  return out;
}

function readableFrameDocument(frame: HTMLIFrameElement): Document | null {
  try {
    return frame.contentDocument;
  } catch {
    return null;
  }
}

function isFillableElement(element: Element): element is FillableElement {
  if (!(isInputElement(element) || isTextAreaElement(element) || isSelectElement(element))) {
    return false;
  }
  if (isInputElement(element) && BLOCKED_INPUT_TYPES.has(element.type.toLowerCase())) {
    return false;
  }
  const readOnly = isSelectElement(element) ? false : element.readOnly;
  return !element.disabled && !readOnly && isVisible(element);
}


function isInputElement(element: Element): element is HTMLInputElement {
  const view = element.ownerDocument.defaultView;
  return Boolean(view) && element instanceof view!.HTMLInputElement;
}

function isTextAreaElement(element: Element): element is HTMLTextAreaElement {
  const view = element.ownerDocument.defaultView;
  return Boolean(view) && element instanceof view!.HTMLTextAreaElement;
}

function isSelectElement(element: Element): element is HTMLSelectElement {
  const view = element.ownerDocument.defaultView;
  return Boolean(view) && element instanceof view!.HTMLSelectElement;
}

function isVisible(element: Element): boolean {
  const htmlElement = element as HTMLElement;
  return htmlElement.offsetParent !== null || htmlElement.getClientRects().length > 0 || htmlElement.dataset.testVisible === 'true';
}

function labelForElement(documentRef: Document, element: FillableElement): string {
  const ariaLabel = element.getAttribute('aria-label');
  if (ariaLabel?.trim()) {
    return ariaLabel.trim();
  }
  const labelledBy = element.getAttribute('aria-labelledby');
  if (labelledBy) {
    const text = labelledBy
      .split(/\s+/)
      .map((id) => documentRef.getElementById(id)?.textContent?.trim() ?? '')
      .filter(Boolean)
      .join(' ');
    if (text) return text;
  }
  if (element.id) {
    const label = documentRef.querySelector<HTMLLabelElement>(`label[for="${cssEscape(element.id)}"]`);
    if (label?.textContent?.trim()) {
      return label.textContent.trim();
    }
  }
  const wrappingLabel = element.closest('label');
  if (wrappingLabel?.textContent?.trim()) {
    return wrappingLabel.textContent.trim();
  }
  return element.getAttribute('placeholder')?.trim() ?? element.getAttribute('name') ?? '';
}

function stableFieldKey(element: FillableElement, label: string, index: number, keyPrefix: string): string {
  const raw = element.id || element.getAttribute('name') || label || `field-${index}`;
  const normalized = raw
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '') || `field_${index}`;
  return `${keyPrefix}${normalized}`;
}

function setElementValue(element: FillableElement, value: string): void {
  if (isInputElement(element) && element.type.toLowerCase() === 'file') {
    return;
  }
  if (isSelectElement(element)) {
    const normalized = value.trim().toLowerCase();
    const option = Array.from(element.options).find((candidate) =>
      candidate.value.toLowerCase() === normalized || candidate.text.trim().toLowerCase() === normalized
    );
    if (option) {
      element.value = option.value;
    } else {
      return;
    }
  } else {
    element.value = value;
  }
  element.dispatchEvent(new Event('input', { bubbles: true }));
  element.dispatchEvent(new Event('change', { bubbles: true }));
}

function collectPageText(contexts: DocumentContext[]): string {
  const text = contexts
    .map(({ documentRef }) => documentRef.body?.innerText ?? documentRef.documentElement?.textContent ?? '')
    .join(' ');
  return text.replace(/\s+/g, ' ').trim().slice(0, MAX_PAGE_TEXT_CHARS);
}

function cssEscape(value: string): string {
  if (globalThis.CSS?.escape) {
    return globalThis.CSS.escape(value);
  }
  return value.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
}
