# OhJob Chrome Extension

Manifest V3 companion for the OhJob backend.

Supported dry-run adapters: Greenhouse, Lever, Ashby, Indeed, Workday, SmartRecruiters, iCIMS, Jobvite, Workable, Recruitee, Teamtailor, and Personio.

## Development

```bash
cd extension
npm install
npm run typecheck
npm test
npm run test:e2e
npm run build
```

## Load locally

1. Start the OhJob backend on `http://localhost:3000`.
2. Run `npm run build` in this directory.
3. Open `chrome://extensions`, enable Developer mode, and load this repository's `extension/` directory.
4. Login/register from the popup.

## Autofill stages

- Stage 0 detects fields only.
- Stage 1 is the default review-before-fill mode.
- Stage 2/3 are represented in the UI/API as future elevation levels, but the extension never submits forms automatically in this MVP.
- Same-origin iframes are scanned when they are visible, but hidden/off-step controls stay excluded from the dry run.
- Sensitive fields are filled only from explicit saved answers in the backend info pool.
