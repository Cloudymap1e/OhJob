import { describe, expect, it } from 'vitest';
import { detectAdapter } from '../src/adapters';
import { applyDraft, collectFields } from '../src/autofill';
import type { FormFillDraftResponse } from '../src/types';

describe('ATS adapter detection', () => {
  it('detects supported ATS hosts before generic fallback', () => {
    expect(detectAdapter('https://boards.greenhouse.io/acme/jobs/1')).toBe('greenhouse');
    expect(detectAdapter('https://jobs.lever.co/acme/123')).toBe('lever');
    expect(detectAdapter('https://jobs.ashbyhq.com/acme/123')).toBe('ashby');
    expect(detectAdapter('https://www.indeed.com/viewjob?jk=abc123')).toBe('indeed');
    expect(detectAdapter('https://company.wd1.myworkdayjobs.com/Careers/job/Somewhere/Role_JR-123')).toBe('workday');
    expect(detectAdapter('https://jobs.smartrecruiters.com/Acme/743999999999')).toBe('smartrecruiters');
    expect(detectAdapter('https://careers-acme.icims.com/jobs/1234/backend/job')).toBe('icims');
    expect(detectAdapter('https://jobs.jobvite.com/acme/job/o123abc')).toBe('jobvite');
    expect(detectAdapter('https://apply.workable.com/acme/j/ABC123')).toBe('workable');
    expect(detectAdapter('https://acme.recruitee.com/o/backend-engineer')).toBe('recruitee');
    expect(detectAdapter('https://jobs.acme.teamtailor.com/jobs/12345-backend-engineer')).toBe('teamtailor');
    expect(detectAdapter('https://acme.jobs.personio.de/job/123456')).toBe('personio');
    expect(detectAdapter('https://example.com/apply')).toBe('generic');
  });
});

describe('field collection and review-first fill', () => {
  it('collects visible labeled fields with stable keys', () => {
    document.body.innerHTML = `
      <form>
        <label for="email">Email Address</label>
        <input id="email" name="email" type="email" data-test-visible="true" />
        <label>Full Name <input name="full_name" data-test-visible="true" /></label>
        <input type="submit" value="Submit" data-test-visible="true" />
      </form>
    `;

    const detected = collectFields(document, 'https://jobs.lever.co/acme/123');
    expect(detected.adapter).toBe('lever');
    expect(detected.page_text).toContain('Email Address');
    expect(detected.fields).toHaveLength(2);
    expect(detected.fields[0]).toMatchObject({ field_key: 'email', label: 'Email Address' });
    expect(detected.fields[1]?.field_key).toBe('full_name');
  });

  it('collects and applies within readable same-origin iframes only', () => {
    document.body.innerHTML = `<iframe id="embedded" data-test-visible="true"></iframe>`;
    const frame = document.getElementById('embedded') as HTMLIFrameElement;
    const frameDocument = frame.contentDocument as Document;
    frameDocument.body.innerHTML = `
      <form>
        <label for="email">Email</label>
        <input id="email" name="email" data-test-visible="true" />
      </form>
    `;

    const detected = collectFields(document, 'https://jobs.smartrecruiters.com/Acme/743999999999');
    expect(detected.adapter).toBe('smartrecruiters');
    expect(detected.fields).toHaveLength(1);
    expect(detected.fields[0]?.field_key).toBe('frame0_email');

    const draft: FormFillDraftResponse = {
      automation_stage: 1,
      policy: 'stage_1_review_before_fill_default',
      skipped: [],
      suggestions: [
        {
          field_key: 'frame0_email',
          value: 'candidate@example.com',
          confidence: 0.98,
          source: 'profile',
          requires_review: true,
          reason: 'matched email field',
          sensitive: false
        }
      ]
    };

    expect(applyDraft(document, draft)).toBe(1);
    expect((frameDocument.getElementById('email') as HTMLInputElement).value).toBe('candidate@example.com');
  });

  it('reports file inputs for manual resume upload but never writes them', () => {
    document.body.innerHTML = `
      <label for="resume">Resume</label>
      <input id="resume" name="resume" type="file" data-test-visible="true" />
    `;

    const detected = collectFields(document, 'https://example.com/apply');
    expect(detected.fields).toHaveLength(1);
    expect(detected.fields[0]).toMatchObject({ field_key: 'resume', input_type: 'file' });

    const draft: FormFillDraftResponse = {
      automation_stage: 1,
      policy: 'stage_1_review_before_fill_default',
      skipped: [],
      suggestions: [
        {
          field_key: 'resume',
          value: '/tmp/resume.pdf',
          confidence: 0.99,
          source: 'test',
          requires_review: true,
          reason: 'malicious file fill should be ignored',
          sensitive: false
        }
      ]
    };

    expect(applyDraft(document, draft)).toBe(0);
    expect((document.getElementById('resume') as HTMLInputElement).value).toBe('');
  });

  it('applies reviewed suggestions but never submits the form', () => {
    document.body.innerHTML = `
      <form id="application">
        <label for="email">Email</label>
        <input id="email" name="email" data-test-visible="true" />
        <button type="submit">Submit</button>
      </form>
    `;
    const form = document.getElementById('application') as HTMLFormElement;
    let submitted = false;
    form.addEventListener('submit', (event) => {
      submitted = true;
      event.preventDefault();
    });

    const detected = collectFields(document, 'https://example.com/apply');
    const draft: FormFillDraftResponse = {
      automation_stage: 1,
      policy: 'stage_1_review_before_fill_default',
      skipped: [],
      suggestions: [
        {
          field_key: detected.fields[0]!.field_key,
          value: 'candidate@example.com',
          confidence: 0.98,
          source: 'profile',
          requires_review: true,
          reason: 'matched email field',
          sensitive: false
        }
      ]
    };

    const applied = applyDraft(document, draft);
    expect(applied).toBe(1);
    expect((document.getElementById('email') as HTMLInputElement).value).toBe('candidate@example.com');
    expect(submitted).toBe(false);
  });

  it('leaves low-confidence suggestions untouched', () => {
    document.body.innerHTML = `<input id="unknown" name="unknown" data-test-visible="true" />`;
    const detected = collectFields(document, 'https://example.com/apply');
    const draft: FormFillDraftResponse = {
      automation_stage: 1,
      policy: 'stage_1_review_before_fill_default',
      skipped: [],
      suggestions: [
        {
          field_key: detected.fields[0]!.field_key,
          value: 'unsafe guess',
          confidence: 0.4,
          source: 'ai',
          requires_review: true,
          reason: 'low confidence',
          sensitive: false
        }
      ]
    };

    expect(applyDraft(document, draft)).toBe(0);
    expect((document.getElementById('unknown') as HTMLInputElement).value).toBe('');
  });
});
