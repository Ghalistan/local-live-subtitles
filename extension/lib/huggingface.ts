import { formatBytes, isValidCustomFilename, type ModelQuantOption } from './models';

const HUB_ORIGIN = 'https://huggingface.co';
const REPO_ID = /^[a-z0-9_][a-z0-9._-]*\/[a-z0-9_][a-z0-9._-]*$/i;
const GGML_FILENAME = /^ggml-[a-z0-9._-]+\.bin$/i;
const PRECISION_SUFFIX = /[-_.](q\d+(?:_[a-z0-9]+)*|bf16|f(?:p)?(?:16|32)|u?int(?:4|8))\.[^.]+$/i;
const WEIGHT_FORMATS = new Map([
  ['safetensors', 'Safetensors'], ['gguf', 'GGUF'], ['onnx', 'ONNX'], ['bin', '.bin'],
]);

export interface HuggingFaceModelPreview {
  repo: string;
  label: string;
  description: string;
  task?: string;
  library?: string;
  license?: string;
  parameters?: number;
  languages: string[];
  formats: string[];
  precisions: string[];
  variants: ModelQuantOption[];
  unavailableReason?: string;
}

function isRepoId(repo: string): boolean {
  return REPO_ID.test(repo) && !repo.includes('..');
}

function repoFromUrl(input: string): string {
  let url: URL | undefined;
  try {
    url = new URL(input.trim());
  } catch {
    // Use the same input error for malformed and unsupported URLs.
  }
  const repo = url?.pathname.slice(1).replace(/\/$/, '') ?? '';
  if (url?.origin !== HUB_ORIGIN || url.username || url.password || !isRepoId(repo)) {
    throw new Error('Enter a Hugging Face model page URL, such as https://huggingface.co/owner/model.');
  }
  return repo;
}

function stringValue(value: unknown): string | undefined {
  return typeof value === 'string' && value.trim() ? value.trim() : undefined;
}

function stringList(value: unknown): string[] {
  if (Array.isArray(value)) return value.map(stringValue).filter((item) => item !== undefined);
  const single = stringValue(value);
  return single ? [single] : [];
}

function precisionLabel(value: string): string {
  return value.toUpperCase().replace(/^F(16|32)$/, 'FP$1');
}

export async function checkHuggingFaceModel(input: string): Promise<HuggingFaceModelPreview> {
  const requestedRepo = repoFromUrl(input);
  const response = await fetch(`${HUB_ORIGIN}/api/models/${requestedRepo}?blobs=true`, {
    signal: AbortSignal.timeout(8000),
  });
  if (response.status === 401 || response.status === 403 || response.status === 404) {
    throw new Error('Hugging Face could not find a public model at that URL.');
  }
  if (!response.ok) throw new Error(`Hugging Face returned HTTP ${response.status}.`);

  const model = await response.json();
  if (!Array.isArray(model?.siblings)) throw new Error('Invalid Hugging Face model file listing.');

  const canonicalRepo = stringValue(model.id);
  const repo = canonicalRepo && isRepoId(canonicalRepo) ? canonicalRepo : requestedRepo;
  const name = repo.split('/')[1]!;
  const card = model.cardData;
  const task = stringValue(model.pipeline_tag) ?? stringValue(card?.pipeline_tag);
  const library = stringValue(model.library_name) ?? stringValue(card?.library_name);
  const tags = stringList(model.tags);
  const isWhisper = model.config?.model_type === 'whisper' || library === 'whisper.cpp' || /whisper/i.test(name)
    || tags.some((tag) => tag === 'whisper' || tag === 'whisper.cpp' || /^base_model:.*whisper/i.test(tag));
  const formats = new Set<string>();
  const precisions = new Set<string>();
  const variants = new Map<string, ModelQuantOption & { bytes: number }>();

  for (const sibling of model.siblings) {
    const filename = sibling?.rfilename;
    if (typeof filename !== 'string' || !filename) continue;
    const basename = filename.split('/').at(-1)!;
    const ggml = GGML_FILENAME.test(basename);
    const whisperWeights = ggml && isWhisper && !/^ggml-(?:silero|vad)[._-]/i.test(basename);
    const extension = basename.split('.').at(-1)?.toLowerCase();
    const format = ggml ? 'GGML' : WEIGHT_FORMATS.get(extension ?? '');
    if (!format) continue;
    formats.add(format);

    // whisper.cpp releases without a precision suffix conventionally use FP16.
    const suffix = PRECISION_SUFFIX.exec(basename)?.[1];
    const precision = suffix ? precisionLabel(suffix) : whisperWeights ? 'FP16' : undefined;
    if (precision) precisions.add(precision);

    if (!whisperWeights || filename !== basename || filename !== filename.trim() || !isValidCustomFilename(filename)) {
      continue;
    }
    const bytes = Number.isSafeInteger(sibling.size) && sibling.size > 0 ? sibling.size : undefined;
    variants.set(filename, {
      id: filename,
      filename,
      label: precision ?? 'GGML',
      bytes: bytes ?? Infinity,
      sizeLabel: bytes === undefined ? 'Size unknown' : formatBytes(bytes),
    });
  }

  for (const dtype of Object.keys(model.safetensors?.parameters ?? {})) {
    precisions.add(precisionLabel(dtype));
  }
  const quantization = stringValue(model.config?.quantization_config?.quant_method);
  if (quantization) precisions.add(quantization.toUpperCase());
  const parameters = model.safetensors?.total ?? model.gguf?.total;
  const gated = model.gated === true || model.gated === 'auto' || model.gated === 'manual' || model.private === true;
  const unavailableReason = gated ? 'This model requires Hugging Face authorization. The local downloader supports public models.'
    : model.disabled === true ? 'This model is disabled on Hugging Face.'
    : !variants.size ? 'Local Whisper requires a whisper.cpp GGML .bin file in the repository root.'
    : undefined;

  return {
    repo,
    label: stringValue(card?.model_name) ?? name,
    description: stringValue(card?.description) ?? 'Custom model from Hugging Face.',
    task,
    library,
    license: stringValue(card?.license) ?? tags.find((tag) => tag.startsWith('license:'))?.slice(8),
    parameters: Number.isSafeInteger(parameters) && parameters > 0 ? parameters : undefined,
    languages: stringList(card?.language),
    formats: [...formats],
    precisions: [...precisions],
    variants: [...variants.values()]
      .sort((a, b) => a.bytes - b.bytes || a.filename.localeCompare(b.filename))
      .map(({ bytes: _, ...variant }) => variant),
    unavailableReason,
  };
}
