import { expect, test } from '@playwright/test';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const extensionRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const contentBundle = path.join(extensionRoot, 'dist', 'content.js');

const atsMatrix = [
  { adapter: 'greenhouse', url: 'https://boards.greenhouse.io/acme/jobs/1' },
  { adapter: 'lever', url: 'https://jobs.lever.co/acme/123' },
  { adapter: 'ashby', url: 'https://jobs.ashbyhq.com/acme/123' },
  { adapter: 'indeed', url: 'https://www.indeed.com/viewjob?jk=abc123' },
  { adapter: 'workday', url: 'https://acme.wd1.myworkdayjobs.com/en-US/Careers/job/NY/Platform-Engineer_JR-1' },
  { adapter: 'smartrecruiters', url: 'https://jobs.smartrecruiters.com/Acme/743999999999999' },
  { adapter: 'icims', url: 'https://careers-acme.icims.com/jobs/1234/backend-engineer/job' },
  { adapter: 'jobvite', url: 'https://jobs.jobvite.com/acme/job/o123abc' },
  { adapter: 'workable', url: 'https://apply.workable.com/acme/j/ABC123' },
  { adapter: 'recruitee', url: 'https://acme.recruitee.com/o/backend-engineer' },
  { adapter: 'teamtailor', url: 'https://jobs.acme.teamtailor.com/jobs/12345-backend-engineer' },
  { adapter: 'personio', url: 'https://acme.jobs.personio.de/job/123456' }
] as const;

for (const { adapter, url } of atsMatrix) {
  test(`detects and fills ${adapter} forms without submitting`, async ({ page }) => {
    await bootstrapPage(page);
    await renderFixtureAt(page, url, `
      <main>
        <h1>${adapter} apply fixture</h1>
        <form id="application">
          <label for="name">Full name</label>
          <input id="name" name="applicant.name" data-test-visible="true" />
          <label for="email">Email address</label>
          <input id="email" name="applicant.email" type="email" data-test-visible="true" />
          <label for="phone">Phone number</label>
          <input id="phone" name="applicant.phone" data-test-visible="true" />
          <label for="sponsor">Will you now or in the future require visa sponsorship?</label>
          <select id="sponsor" name="questions.sponsorship" data-test-visible="true">
            <option value="">Select</option>
            <option value="yes">Yes</option>
            <option value="no">No</option>
          </select>
          <label for="resume">Resume</label>
          <input id="resume" name="resume" type="file" data-test-visible="true" />
          <button id="submit" type="submit">Submit application</button>
        </form>
        <script>
          window.__submitted = false;
          document.getElementById('application').addEventListener('submit', (event) => {
            window.__submitted = true;
            event.preventDefault();
          });
        </script>
      </main>
    `);
    await page.addScriptTag({ path: contentBundle, type: 'module' });

    const detected = await sendContentMessage(page, { type: 'DETECT_FIELDS' });
    expect(detected.ok).toBe(true);
    expect(detected.detected.adapter).toBe(adapter);
    expect(detected.detected.fields).toHaveLength(5);

    const applied = await sendContentMessage(page, {
      type: 'APPLY_DRAFT',
      draft: {
        automation_stage: 1,
        policy: 'stage_1_review_before_fill_default',
        skipped: [{ field_key: 'gender', reason: 'sensitive_requires_explicit_answer', sensitive: true }],
        suggestions: [
          {
            field_key: 'name',
            value: 'Alex Morgan',
            confidence: 0.95,
            source: 'profile',
            requires_review: true,
            reason: 'matched name field',
            sensitive: false
          },
          {
            field_key: 'email',
            value: 'ryan@example.com',
            confidence: 0.98,
            source: 'profile',
            requires_review: true,
            reason: 'matched email field',
            sensitive: false
          },
          {
            field_key: 'sponsor',
            value: 'No',
            confidence: 0.95,
            source: 'explicit_common_answer',
            requires_review: true,
            reason: 'explicit sensitive answer',
            sensitive: true
          },
          {
            field_key: 'phone',
            value: '+1 555 0100',
            confidence: 0.4,
            source: 'ai',
            requires_review: true,
            reason: 'low confidence should not fill',
            sensitive: false
          }
        ]
      }
    });

    expect(applied.ok).toBe(true);
    expect(applied.applied).toBe(3);
    await expect(page.locator('#name')).toHaveValue('Alex Morgan');
    await expect(page.locator('#email')).toHaveValue('ryan@example.com');
    await expect(page.locator('#sponsor')).toHaveValue('no');
    await expect(page.locator('#phone')).toHaveValue('');
    await expect(page.locator('#resume')).toHaveValue('');
    expect(await page.evaluate(() => (window as unknown as { __submitted: boolean }).__submitted)).toBe(false);
  });
}

test('collects only the current visible step in a multi-step form', async ({ page }) => {
  await bootstrapPage(page);
  await renderFixtureAt(page, 'https://apply.workable.com/acme/j/ABC123', `
    <main>
      <form>
        <section id="step-one">
          <label for="summary">Professional summary</label>
          <textarea id="summary" name="summary" data-test-visible="true"></textarea>
        </section>
        <section id="step-two" style="display:none">
          <label for="secret">Hidden follow-up</label>
          <input id="secret" name="secret" />
        </section>
      </form>
    </main>
  `);
  await page.addScriptTag({ path: contentBundle, type: 'module' });

  const detected = await sendContentMessage(page, { type: 'DETECT_FIELDS' });
  expect(detected.detected.fields).toHaveLength(1);
  expect(detected.detected.fields[0].field_key).toBe('summary');
});


async function renderFixtureAt(page: Parameters<Parameters<typeof test>[1]>[0]['page'], url: string, body: string) {
  await page.route(url, async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'text/html',
      body
    });
  });
  await page.goto(url, { waitUntil: 'domcontentloaded' });
}

async function bootstrapPage(page: Parameters<Parameters<typeof test>[1]>[0]['page']) {
  await page.addInitScript(() => {
    (window as unknown as { chrome: unknown; __resumeWorkListeners: unknown[] }).__resumeWorkListeners = [];
    (window as unknown as { chrome: unknown }).chrome = {
      runtime: {
        onMessage: {
          addListener(listener: unknown) {
            (window as unknown as { __resumeWorkListeners: unknown[] }).__resumeWorkListeners.push(listener);
          }
        }
      }
    };
  });
}

async function sendContentMessage(page: Parameters<Parameters<typeof test>[1]>[0]['page'], message: unknown) {
  return page.evaluate((payload) => {
    const listeners = (window as unknown as { __resumeWorkListeners: Array<(message: unknown, sender: unknown, sendResponse: (value: unknown) => void) => void> }).__resumeWorkListeners;
    return new Promise<Record<string, unknown>>((resolve) => {
      listeners[0](payload, {}, (value) => resolve(value as Record<string, unknown>));
    });
  }, message);
}
