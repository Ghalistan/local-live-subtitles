import { expect, spyOn, test } from 'bun:test';
import { checkHuggingFaceModel } from './huggingface';

test('validates the model page URL before contacting Hugging Face', async () => {
  const fetchModel = spyOn(globalThis, 'fetch').mockRejectedValue(new Error('unexpected request'));
  try {
    for (const url of [
      'owner/model',
      'http://huggingface.co/owner/model',
      'https://huggingface.co.evil.example/owner/model',
      'https://user@huggingface.co/owner/model',
      'https://huggingface.co/owner/model/tree/main',
      'https://huggingface.co/owner/model%2Ffile',
      'https://huggingface.co/owner/model..file',
    ]) {
      await expect(checkHuggingFaceModel(url)).rejects.toThrow('Hugging Face model page URL');
    }
    expect(fetchModel).not.toHaveBeenCalled();
  } finally {
    fetchModel.mockRestore();
  }
});

test('previews compatible root files with stable IDs, precision, and download sizes', async () => {
  const fetchModel = spyOn(globalThis, 'fetch').mockResolvedValue(Response.json({
    id: 'Owner/Whisper',
    cardData: { model_name: 'My Whisper', description: 'Speech model', language: 'ja' },
    tags: ['whisper.cpp', 'license:mit'],
    siblings: [
      { rfilename: 'ggml-whisper.bin', size: 8192 },
      { rfilename: 'ggml-whisper-q5_0.bin', size: 4096 },
      { rfilename: 'ggml-whisper-alt-q5_0.bin', size: 6144 },
      { rfilename: 'nested/ggml-whisper-q6_k.bin', size: 512 },
      { rfilename: 'ggml-whisper..q8_0.bin', size: 512 },
      { rfilename: 'ggml-whisper#q8_0.bin', size: 512 },
      { rfilename: 'ggml-silero-v5.1.2.bin', size: 512 },
      { rfilename: 'pytorch_model.bin', size: 8192 },
    ],
  }));
  try {
    const preview = await checkHuggingFaceModel(' https://huggingface.co/owner/whisper/?foo=1#model-card ');
    expect(fetchModel.mock.calls[0]?.[0]).toBe('https://huggingface.co/api/models/owner/whisper?blobs=true');
    expect(preview).toMatchObject({
      repo: 'Owner/Whisper', label: 'My Whisper', description: 'Speech model', license: 'mit',
      languages: ['ja'], formats: ['GGML', '.bin'],
    });
    expect(preview.unavailableReason).toBeUndefined();
    expect(preview.variants).toEqual([
      { id: 'ggml-whisper-q5_0.bin', label: 'Q5_0', filename: 'ggml-whisper-q5_0.bin', sizeLabel: '4.0 KB' },
      { id: 'ggml-whisper-alt-q5_0.bin', label: 'Q5_0', filename: 'ggml-whisper-alt-q5_0.bin', sizeLabel: '6.0 KB' },
      { id: 'ggml-whisper.bin', label: 'FP16', filename: 'ggml-whisper.bin', sizeLabel: '8.0 KB' },
    ]);
  } finally {
    fetchModel.mockRestore();
  }
});

test('reports published model details when the format is unsupported', async () => {
  const fetchModel = spyOn(globalThis, 'fetch').mockResolvedValue(Response.json({
    id: 'OpenMOSS-Team/MOSS-Transcribe-Diarize',
    pipeline_tag: 'audio-text-to-text',
    library_name: 'transformers',
    cardData: { license: 'apache-2.0', language: ['en', 'zh'] },
    safetensors: { parameters: { BF16: 908513280 }, total: 908513280 },
    siblings: [{ rfilename: 'model-00000-of-00001.safetensors', size: 1817113576 }],
  }));
  try {
    const preview = await checkHuggingFaceModel('https://huggingface.co/OpenMOSS-Team/MOSS-Transcribe-Diarize');
    expect(preview).toMatchObject({
      repo: 'OpenMOSS-Team/MOSS-Transcribe-Diarize', label: 'MOSS-Transcribe-Diarize',
      task: 'audio-text-to-text', library: 'transformers', license: 'apache-2.0',
      languages: ['en', 'zh'], formats: ['Safetensors'], precisions: ['BF16'], parameters: 908513280,
      variants: [],
    });
    expect(preview.unavailableReason).toContain('GGML .bin');
  } finally {
    fetchModel.mockRestore();
  }
});

test('reports gated files and rejects inaccessible repositories', async () => {
  const fetchModel = spyOn(globalThis, 'fetch')
    .mockResolvedValueOnce(Response.json({
      gated: 'manual',
      siblings: [{ rfilename: 'ggml-model-q8_0.bin', size: 8192 }],
    }))
    .mockResolvedValueOnce(new Response(null, { status: 401 }));
  try {
    const url = 'https://huggingface.co/owner/gated-whisper';
    const preview = await checkHuggingFaceModel(url);
    expect(preview.variants).toHaveLength(1);
    expect(preview.unavailableReason).toContain('requires Hugging Face authorization');
    await expect(checkHuggingFaceModel(url)).rejects.toThrow('could not find a public model');
  } finally {
    fetchModel.mockRestore();
  }
});
