import type { AtsAdapter } from './types';
import { detectAdapterId } from './atsRegistry';

export function detectAdapter(urlText: string): AtsAdapter {
  const detected = detectAdapterId(urlText);
  if (!detected) {
    return 'generic';
  }
  return detected as AtsAdapter;
}
