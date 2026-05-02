import registryJson from '../../support/ats_registry.json';

export type AtsRegistryEntry = {
  id: string;
  label: string;
  posting_sync_supported: boolean;
  form_dry_run_supported: boolean;
  host_suffixes: string[];
  path_keywords: string[];
  example_source_urls: string[];
  slug_source_templates: string[];
  search_templates: string[];
};

export const atsRegistry = registryJson as {
  ats: AtsRegistryEntry[];
};

export function detectAdapterId(urlText: string): string | undefined {
  let url: URL | undefined;
  try {
    url = new URL(urlText);
  } catch {
    url = undefined;
  }

  const host = url?.hostname.toLowerCase() ?? '';
  const full = `${host}${url?.pathname ?? urlText.toLowerCase()}`;
  return atsRegistry.ats.find((entry) => {
    const hostMatch = entry.host_suffixes.some((suffix) => host === suffix || host.endsWith(`.${suffix}`));
    const pathMatch = entry.path_keywords.some((keyword) => full.includes(keyword.toLowerCase()));
    return hostMatch || pathMatch;
  })?.id;
}
