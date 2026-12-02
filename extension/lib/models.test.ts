import { describe, expect, spyOn, test } from 'bun:test';
import {
  BUILTIN_MODELS,
  DEFAULT_MODEL_ID,
  DEFAULT_QUANT_ID,
  buildAsrModelGroups,
  buildFilenameLabelMap,
  buildVisibleModels,
  conflictsWithBuiltinModel,
  filterAsrModelGroups,
  findModelEntry,
  formatBytes,
  formatSpeedMBps,
  inferCustomDirectS2tt,
  loadModelVariants,
  migrateLegacyModelSelection,
  parseModelVariants,
  pickVariantForModel,
  resolveModelSource,
  sanitizeCustomModels,
  sanitizeHiddenModelIds,
  sanitizeTargetLanguage,
  type CustomModelDefinition,
} from './models';

describe('model catalog and quantization variants', () => {
  const large = findModelEntry('whisper-large-v3');
  const kotoba = findModelEntry('kotoba-v2.2');
  const files = [
    { filename: 'ggml-large-v3.bin', bytes: 8192 },
    { filename: 'ggml-large-v3-q5_0.bin', bytes: 4096 },
  ];
  const hydratedLarge = { ...large, variants: parseModelVariants(large, files) };

  test('offers exactly two families and waits for a discovered filename', () => {
    expect(DEFAULT_MODEL_ID).toBe('whisper-large-v3');
    expect(DEFAULT_QUANT_ID).toBe('q5_0');
    expect(BUILTIN_MODELS.map((model) => model.id)).toEqual(['whisper-large-v3', 'kotoba-v2.2']);
    expect(resolveModelSource(large, DEFAULT_QUANT_ID)).toBeUndefined();
    expect(large.supportsDirectS2tt).toBe(true);
    expect(kotoba.japaneseOnly).toBe(true);
    expect(kotoba.supportsDirectS2tt).toBe(false);
  });

  test('filters local and remote files by family, deduplicates, and sorts by size', () => {
    const variants = parseModelVariants(large, [
      ...files,
      { filename: 'ggml-large-v3-turbo-q5_0.bin', bytes: 100 },
      { filename: 'subdir/ggml-large-v3-q8_0.bin', bytes: 100 },
      { filename: 'ggml-large-v3-q8_0.bin', bytes: 0 },
      { filename: 'ggml-large-v3-f16.bin', bytes: 9999 },
    ]);
    expect(variants).toEqual([
      { id: 'q5_0', label: 'Q5_0', filename: files[1]!.filename, bytes: 4096, sizeLabel: '4.0 KB' },
      { id: 'f16', label: 'FP16', filename: files[0]!.filename, bytes: 8192, sizeLabel: '8.0 KB' },
    ]);
    expect(parseModelVariants(kotoba, [
      ...files,
      { filename: 'ggml-kotoba-v2.2-f32.bin', bytes: 2048 },
      { filename: 'ggml-kotoba-v2.2-q6_k.bin', bytes: 512 },
    ]).map((variant) => variant.label)).toEqual(['Q6_K', 'FP32']);
    expect(pickVariantForModel(hydratedLarge, 'q5_1')?.id).toBe('q5_0');
    expect(pickVariantForModel(hydratedLarge, 'q8_0')?.id).toBe('q5_0');
  });

  test('caches listings per family, refreshes after a day, and reuses stale data on error', async () => {
    const stored: Record<string, unknown> = {};
    const previousChrome = Object.getOwnPropertyDescriptor(globalThis, 'chrome');
    const local = {
      get: async (key: string) => ({ [key]: stored[key] }),
      set: async (entries: Record<string, unknown>) => Object.assign(stored, entries),
    };
    Object.defineProperty(globalThis, 'chrome', { configurable: true, value: { storage: { local } } });
    const fetchListing = spyOn(globalThis, 'fetch').mockRejectedValue(new Error('unexpected request'));
    const now = Date.now();
    const clock = spyOn(Date, 'now').mockReturnValue(now);
    try {
      fetchListing.mockResolvedValueOnce(Response.json({
        siblings: files.map(({ filename, bytes }) => ({ rfilename: filename, size: bytes })),
      }));
      expect(await loadModelVariants(large)).toEqual(hydratedLarge.variants);
      expect(await loadModelVariants(large)).toEqual(hydratedLarge.variants);
      expect(fetchListing).toHaveBeenCalledTimes(1);
      expect(fetchListing.mock.calls[0]?.[0]).toBe(`https://huggingface.co/api/models/${large.repo}?blobs=true`);

      clock.mockReturnValue(now + 24 * 60 * 60 * 1000);
      fetchListing.mockResolvedValueOnce(Response.json({
        siblings: [{ rfilename: 'ggml-large-v3-q8_0.bin', size: 6144 }],
      }));
      const refreshed = await loadModelVariants(large);
      expect(refreshed.map((variant) => variant.id)).toEqual(['q8_0']);
      expect(fetchListing).toHaveBeenCalledTimes(2);

      clock.mockReturnValue(now + 48 * 60 * 60 * 1000);
      fetchListing.mockRejectedValueOnce(new Error('offline'));
      expect(await loadModelVariants(large)).toEqual(refreshed);
      fetchListing.mockResolvedValueOnce(new Response(null, { status: 503 }));
      await expect(loadModelVariants(kotoba)).rejects.toThrow('503');
      expect(fetchListing).toHaveBeenCalledTimes(4);
    } finally {
      clock.mockRestore();
      fetchListing.mockRestore();
      if (previousChrome) Object.defineProperty(globalThis, 'chrome', previousChrome);
      else Reflect.deleteProperty(globalThis, 'chrome');
    }
  });

  test('hides built-in models safely and appends valid custom models', () => {
    const allIds = BUILTIN_MODELS.map((m) => m.id);
    const clampedHidden = sanitizeHiddenModelIds(allIds, []);
    expect(clampedHidden).not.toContain(DEFAULT_MODEL_ID);
    expect(buildVisibleModels(clampedHidden, []).length).toBe(1);

    const custom = sanitizeCustomModels([
      {
        id: 'custom:my-ja',
        label: 'My Custom',
        description: '',
        repo: ' ggerganov/whisper.cpp ',
        filename: ' ggml-large-v3-q8_0.bin ',
      },
      { id: 'invalid', filename: '../evil.onnx' },
      { id: 'dup', filename: 'ggml-large-v3-q8_0.bin' },
    ]);

    expect(custom).toEqual([
      {
        id: 'custom:my-ja',
        label: 'My Custom',
        description: 'Custom GGML model.',
        repo: 'ggerganov/whisper.cpp',
        filename: 'ggml-large-v3-q8_0.bin',
      },
    ]);

    const visible = buildVisibleModels([large.id], custom);
    expect(visible.some((m) => m.id === large.id)).toBe(false);
    expect(visible.at(-1)?.isCustom).toBe(true);
  });

  test('resolves built-in and custom sources and migrates legacy selections', () => {
    const custom: CustomModelDefinition[] = [
      {
        id: 'custom:kotoba-test',
        label: 'Custom Kotoba',
        description: 'Japanese test build',
        filename: 'my-kotoba-custom.bin',
      },
    ];

    expect(resolveModelSource(hydratedLarge, 'q5_0')).toEqual({
      filename: 'ggml-large-v3-q5_0.bin',
      repo: 'ggerganov/whisper.cpp',
      japaneseOnly: undefined,
      supportsDirectS2tt: true,
    });

    expect(resolveModelSource(findModelEntry('custom:kotoba-test', custom), 'custom')).toEqual({
      filename: 'my-kotoba-custom.bin',
      repo: undefined,
      japaneseOnly: true,
      supportsDirectS2tt: false,
    });

    const migratedPreset = migrateLegacyModelSelection('kotoba-v2.2-q8', undefined, '', '', []);
    expect(migratedPreset).toEqual({ modelId: 'kotoba-v2.2', quantId: 'q8_0', customModels: [] });
    expect(migrateLegacyModelSelection('kotoba-v2.2', 'q6_k', '', '', custom))
      .toEqual({ modelId: 'kotoba-v2.2', quantId: 'q6_k', customModels: custom });
    expect(migrateLegacyModelSelection('whisper-small-q8', undefined, '', '', custom))
      .toEqual({ modelId: DEFAULT_MODEL_ID, quantId: DEFAULT_QUANT_ID, customModels: custom });

    const migratedCustom = migrateLegacyModelSelection(
      'custom',
      undefined,
      'ggerganov/whisper.cpp',
      'ggml-large-v3-q8_0.bin',
      [],
    );
    expect(migratedCustom.modelId).toBe('custom:ggml-large-v3-q8_0.bin');
    expect(migratedCustom.customModels[0]?.filename).toBe('ggml-large-v3-q8_0.bin');

    const labels = buildFilenameLabelMap(custom, [hydratedLarge]);
    expect(labels.get('ggml-large-v3-q5_0.bin')).toBe('Whisper Large v3 (Q5_0)');
    expect(labels.get('my-kotoba-custom.bin')).toBe('Custom Kotoba');
  });

  test('restores a grouped custom model, its selected file, and per-file capabilities', () => {
    const variants = [
      { id: 'ggml-small.en.bin', filename: 'ggml-small.en.bin', label: 'FP16', sizeLabel: '200 MB' },
      { id: 'ggml-kotoba-q5_0.bin', filename: 'ggml-kotoba-q5_0.bin', label: 'Q5_0', sizeLabel: '50 MB' },
      { id: 'ggml-small-q8_0.bin', filename: 'ggml-small-q8_0.bin', label: 'Q8_0', sizeLabel: '90 MB' },
    ];
    const custom = {
      id: 'custom:owner/whisper-ggml',
      label: 'Whisper GGML',
      description: 'Custom GGML models.',
      repo: 'owner/whisper-ggml',
      filename: variants[0]!.filename,
      variants,
    };
    const restored = sanitizeCustomModels(JSON.parse(JSON.stringify([custom])));
    expect(restored).toEqual([custom]);
    const model = findModelEntry(custom.id, restored);
    expect(model.defaultVariantId).toBe(variants[0]!.id);
    expect(resolveModelSource(model, variants[1]!.id)).toEqual({
      filename: variants[1]!.filename,
      repo: custom.repo,
      japaneseOnly: true,
      supportsDirectS2tt: false,
    });
    expect(resolveModelSource(model, variants[2]!.id)?.supportsDirectS2tt).toBe(true);
    expect(migrateLegacyModelSelection(custom.id, variants[2]!.id, '', '', restored).quantId)
      .toBe(variants[2]!.id);
    expect(migrateLegacyModelSelection('custom', undefined, '', variants[1]!.filename, restored).quantId)
      .toBe(variants[1]!.id);
    expect(buildFilenameLabelMap(restored).get(variants[2]!.filename)).toBe('Whisper GGML (Q8_0)');

    const legacy = { id: 'custom:existing', filename: variants[1]!.filename };
    expect(sanitizeCustomModels([legacy, custom]).map((entry) => entry.id)).toEqual([legacy.id]);
    expect(sanitizeCustomModels([custom, legacy])).toEqual([custom]);
    expect(sanitizeCustomModels([{ ...custom, variants: [] }])).toEqual([]);
    expect(conflictsWithBuiltinModel('ggml-large-v3-q8_0.bin', custom.repo)).toBe(true);
    expect(conflictsWithBuiltinModel('ggml-large-v3-q8_0.bin', large.repo!)).toBe(false);
    expect(conflictsWithBuiltinModel('ggml-large-v3-turbo-q8_0.bin', custom.repo)).toBe(false);
  });

  test('validates direct s2tt heuristics, target language, and byte formatting', () => {
    expect(inferCustomDirectS2tt('ggml-large-v3-q5_0.bin')).toBe(true);
    expect(inferCustomDirectS2tt('ggml-large-v3-turbo-q8_0.bin')).toBe(false);
    expect(inferCustomDirectS2tt('ggml-kotoba-v2.2-q8_0.bin')).toBe(false);
    expect(inferCustomDirectS2tt('distil-large-v3.bin')).toBe(false);
    expect(inferCustomDirectS2tt('ggml-small.en.bin')).toBe(false);

    expect(sanitizeTargetLanguage('en')).toBe('en');
    expect(sanitizeTargetLanguage('ja')).toBe('same');

    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1024 * 15)).toBe('15.0 KB');
    expect(formatBytes(1024 * 1024 * 820)).toBe('820.0 MB');
    expect(formatBytes(1024 ** 3 * 1.5)).toBe('1.50 GB');

    expect(formatSpeedMBps(0)).toBe('0.0 MB/s');
    expect(formatSpeedMBps(512 * 1024)).toBe('0.5 MB/s');
    expect(formatSpeedMBps(12.5 * 1024 * 1024)).toBe('12.5 MB/s');
    expect(formatSpeedMBps(120 * 1024 * 1024)).toBe('120 MB/s');
  });

  test('builds provider-grouped ASR options with Local first, A-Z sorting, and search filtering', () => {
    const groups = buildAsrModelGroups({
      localModels: [hydratedLarge, kotoba],
      downloadedFilenames: new Set(['ggml-large-v3-q5_0.bin']),
      googleModels: [
        {
          id: 'gemini-2.5-flash',
          name: 'models/gemini-2.5-flash',
          displayName: 'Gemini 2.5 Flash',
          description: 'Fast multimodal',
          supportedGenerationMethods: ['generateContent'],
          transport: 'generate',
          kind: 'multimodal',
        },
        {
          id: 'gemini-2.0-flash-live',
          name: 'models/gemini-2.0-flash-live',
          displayName: 'Alpha Live Audio',
          description: 'Realtime audio',
          supportedGenerationMethods: ['bidiGenerateContent'],
          transport: 'live',
          kind: 'transcribe-live',
        },
      ],
      hasGeminiApiKey: true,
      elevenLabsModels: [
        { id: 'scribe_v2_realtime', displayName: 'Scribe v2' },
        { id: 'scribe_v1', displayName: 'Archive Scribe' },
      ],
      hasElevenLabsApiKey: true,
      hasSonioxApiKey: false,
    });

    expect(groups.map((g) => g.label)).toEqual(['Local', 'ElevenLabs', 'Google Gemini', 'Soniox']);
    expect(groups[0]?.options.map((o) => o.label)).toEqual([
      'Kotoba Whisper v2.2',
      'Whisper Large v3',
    ]);
    expect(groups[0]?.options[1]?.badge).toBe('Downloaded');
    expect(groups[1]?.options.map((o) => o.label)).toEqual(['Archive Scribe', 'Scribe v2']);
    expect(groups[2]?.options.map((o) => o.label)).toEqual(['Alpha Live Audio', 'Gemini 2.5 Flash']);
    expect(groups[3]?.options[0]?.badge).toBe('API key');

    expect(filterAsrModelGroups(groups, '').length).toBe(4);
    expect(filterAsrModelGroups(groups, 'kotoba')).toMatchObject([
      { label: 'Local', options: [{ label: 'Kotoba Whisper v2.2' }] },
    ]);
    expect(filterAsrModelGroups(groups, 'gemini-2.5-flash')).toMatchObject([
      { label: 'Google Gemini', options: [{ modelId: 'gemini-2.5-flash' }] },
    ]);
    expect(filterAsrModelGroups(groups, 'soniox')).toMatchObject([
      { label: 'Soniox', options: [{ provider: 'soniox' }] },
    ]);
    expect(filterAsrModelGroups(groups, 'nonexistent-model')).toEqual([]);
  });
});
