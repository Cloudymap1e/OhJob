export type AtsAdapter = 'greenhouse' | 'lever' | 'ashby' | 'indeed' | 'workday' | 'smartrecruiters' | 'icims' | 'jobvite' | 'workable' | 'recruitee' | 'teamtailor' | 'personio' | 'generic';

export type AutomationStage = 0 | 1 | 2 | 3;

export interface ExtensionSettings {
  backendUrl: string;
  token?: string;
}

export interface AuthResponse {
  token: string;
  expires_at: string;
  user: {
    id: string;
    email: string;
    display_name: string;
  };
}

export interface FormFieldDescriptor {
  field_key: string;
  label: string;
  name: string;
  input_type: string;
  autocomplete?: string;
  options: string[];
  current_value?: string;
}

export interface DetectedForm {
  adapter: AtsAdapter;
  page_url: string;
  page_title: string;
  page_text: string;
  fields: FormFieldDescriptor[];
}

export interface FormFillSuggestion {
  field_key: string;
  value: string;
  confidence: number;
  source: string;
  requires_review: boolean;
  reason: string;
  sensitive: boolean;
}

export interface FormFillSkippedField {
  field_key: string;
  reason: string;
  sensitive: boolean;
}

export interface FormFillDraftResponse {
  automation_stage: AutomationStage;
  suggestions: FormFillSuggestion[];
  skipped: FormFillSkippedField[];
  policy: string;
}

export interface SelectedEvidence {
  profile_item_id: string;
  item_type: string;
  title: string;
  body: string;
  tags: string[];
  score: number;
  reason_codes: string[];
}

export interface ResumeArtifactMetadata {
  snapshot_id: string;
  compiled_pdf_url: string;
  filename_hint: string;
  upload_policy: string;
}

export interface ApplicationDraftResponse {
  job_id: string;
  snapshot_id: string;
  preset: string;
  selected_evidence: SelectedEvidence[];
  resume: ResumeArtifactMetadata;
  form_fill: FormFillDraftResponse;
}

export interface ExtensionContextResponse {
  user: AuthResponse['user'];
  profile_item_count: number;
  common_answers: Array<{
    id: string;
    key: string;
    label: string;
    answer: string;
    is_sensitive: boolean;
    tags: string[];
    updated_at: string;
  }>;
  documents: Array<{
    id: string;
    kind: string;
    name: string;
    url?: string;
    path?: string;
    mime_type?: string;
    size_bytes?: number;
    updated_at: string;
  }>;
}

export type RuntimeRequest =
  | { type: 'GET_SETTINGS' }
  | { type: 'SAVE_SETTINGS'; settings: ExtensionSettings }
  | { type: 'LOGIN'; email: string; password: string }
  | { type: 'REGISTER'; email: string; password: string; displayName?: string }
  | { type: 'LOGOUT' }
  | { type: 'GET_CONTEXT' }
  | { type: 'DETECT_ACTIVE_TAB' }
  | { type: 'REQUEST_DRAFT'; stage: AutomationStage; useAiFallback: boolean }
  | { type: 'FILL_ACTIVE_TAB'; draft: FormFillDraftResponse }
  | { type: 'DOWNLOAD_RESUME'; compiledPdfUrl: string; filename: string };

export type ContentRequest =
  | { type: 'DETECT_FIELDS' }
  | { type: 'APPLY_DRAFT'; draft: FormFillDraftResponse };
