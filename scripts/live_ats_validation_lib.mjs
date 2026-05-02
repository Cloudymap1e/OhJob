export function buildValidationSamples(manifest, adapterFilter = new Set(), sampleLimit = 3) {
  const perAdapter = new Map();
  const out = [];

  for (const sample of manifest.sources || []) {
    if (adapterFilter.size > 0 && !adapterFilter.has(sample.adapter)) {
      continue;
    }
    const count = perAdapter.get(sample.adapter) || 0;
    if (count >= sampleLimit) {
      continue;
    }
    perAdapter.set(sample.adapter, count + 1);
    out.push(sample);
  }

  return out;
}

export function buildSyncPayload(sample, mode = 'manifest') {
  if (mode === 'resolver' && sample.website_hint) {
    return {
      companies: [{ company: sample.company, website_hint: sample.website_hint }],
      sources: [],
      indeed_searches: [],
    };
  }

  if (sample.adapter === 'indeed') {
    if (!sample.indeed_query) {
      throw new Error('Indeed manifest entries require indeed_query');
    }
    return {
      companies: [],
      sources: [],
      indeed_searches: [
        {
          query: sample.indeed_query,
          location: sample.indeed_location || '',
        },
      ],
    };
  }

  if (!sample.source_url) {
    throw new Error(`validation sample for ${sample.company} is missing source_url`);
  }

  return {
    companies: [],
    sources: [{ company: sample.company, url: sample.source_url }],
    indeed_searches: [],
  };
}

export function classifyBlocker({ errorMessage = '', pageTitle = '' } = {}) {
  const haystack = `${errorMessage} ${pageTitle}`.toLowerCase();
  if (haystack.includes('datadome_captcha') || haystack.includes('captcha-delivery.com') || haystack.includes('datadome captcha')) {
    return 'datadome_captcha';
  }
  if (haystack.includes('cloudflare_verification_required') || haystack.includes('just a moment')) {
    return 'cloudflare_verification_required';
  }
  if (haystack.includes('no posting apply url discovered')) {
    return 'no_postings_discovered';
  }
  if (haystack.includes('no form fields detected')) {
    return 'no_form_fields_detected';
  }
  if (haystack.includes('401') || haystack.includes('unauthorized')) {
    return 'unauthorized_board';
  }
  if (haystack.includes('404') || haystack.includes('not found')) {
    return 'not_found';
  }
  if (haystack.includes('source fetch failed')) {
    return 'source_fetch_failed';
  }
  return null;
}

export function selectPostingForSample(sync, sample) {
  const matches = (sync?.postings || []).filter(
    (posting) => posting.source_url === sample.source_url && posting.adapter === sample.adapter,
  );
  const jobLike = matches.filter((posting) => isJobLikeApplyUrl(sample.adapter, posting.apply_url || ''));
  return sortNewest(jobLike.length > 0 ? jobLike : matches)[0];
}

function sortNewest(postings) {
  return [...postings].sort((left, right) => {
    const leftSeen = left.last_seen_at || left.updated_at || left.created_at || '';
    const rightSeen = right.last_seen_at || right.updated_at || right.created_at || '';
    return rightSeen.localeCompare(leftSeen);
  });
}

function isJobLikeApplyUrl(adapter, urlText) {
  try {
    const url = new URL(urlText);
    const path = url.pathname.toLowerCase();
    switch (adapter) {
      case 'greenhouse':
        return path.includes('/jobs/');
      case 'lever':
        return path.includes('/apply') || path.split('/').filter(Boolean).length >= 2;
      case 'ashby':
        return path.includes('/application') || path.split('/').filter(Boolean).length >= 2;
      case 'indeed':
        return url.searchParams.has('jk');
      case 'workday':
        return path.includes('/job/');
      case 'smartrecruiters':
        return path.includes('/oneclick-ui/') || path.includes('/jobs/');
      case 'icims':
        return /\/jobs\/\d+\/.+\/job/.test(path);
      case 'jobvite':
        return path.includes('/job/');
      case 'workable':
        return path.includes('/j/');
      case 'recruitee':
        return path.includes('/o/');
      case 'teamtailor':
        return /\/jobs\/\d+/i.test(path);
      case 'personio':
        return path.includes('/job/');
      default:
        return true;
    }
  } catch {
    return false;
  }
}
