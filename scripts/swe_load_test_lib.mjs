const SWE_TITLE_REGEX = /(software|staff|principal|senior|sr\.?|lead|backend|front\s*end|frontend|full\s*stack|fullstack|platform|infrastructure|site reliability|sre|devops|machine learning|ml|ai|security|mobile|ios|android|data)\s+(engineer|developer)|\bsoftware engineer\b|\bdeveloper\b/i;

export function bucketSourcesByAdapter(sources) {
  const buckets = new Map();
  for (const source of sources || []) {
    const adapter = source.adapter || 'unknown';
    if (!buckets.has(adapter)) {
      buckets.set(adapter, []);
    }
    buckets.get(adapter).push(source);
  }
  return buckets;
}

export function isSweTitle(title) {
  return SWE_TITLE_REGEX.test(String(title || '').trim());
}

export function summarizeProgress({ target, matchedSwe, totalPostings, processedSources, totalSources, providerStats }) {
  const providers = Object.fromEntries(
    Object.entries(providerStats || {})
      .sort(([left], [right]) => left.localeCompare(right))
      .map(([adapter, stats]) => [adapter, {
        completed: stats.completed || 0,
        total: stats.total || 0,
        matched_swe: stats.matchedSwe || 0,
        total_postings: stats.totalPostings || 0,
        errors: stats.errors || 0,
      }]),
  );
  return {
    target,
    matched_swe: matchedSwe,
    total_postings: totalPostings,
    processed_sources: processedSources,
    total_sources: totalSources,
    providers,
  };
}
