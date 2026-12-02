<script lang="ts">
  import { onMount } from 'svelte';
  import CollapsibleCard from './CollapsibleCard.svelte';
  import { testCloudConnection } from '../../lib/cloudConnection';
  import {
    DEFAULT_GOOGLE_TARGET_LANGUAGE,
    DEFAULT_TRANSLATOR_TARGET_LANGUAGE,
    GOOGLE_TRANSLATE_ONLY_TARGETS,
    fetchGoogleModelsViaServer,
    googleModelSupportsDirectS2tt,
    pickDefaultGoogleModel,
    sanitizeTranslatorTargetLanguage,
    type GoogleModelInfo,
  } from '../../lib/gemini';
  import { checkHuggingFaceModel, type HuggingFaceModelPreview } from '../../lib/huggingface';
  import {
    CLOUD_PROVIDERS,
    DEFAULT_DIARIZATION_MODEL,
    DEFAULT_ENDPOINT_MECHANISM,
    DEFAULT_SERVER_PORT,
    DEFAULT_SUBTITLE_STYLE,
    DEFAULT_TRANSLATOR_ENGINE,
    DEFAULT_VAD_MODEL,
    DIARIZATION_MODELS,
    ENDPOINT_MECHANISMS,
    VAD_MODELS,
    formatRunnerBackendLabel,
    hexToRgba,
    parsePortFromServerUrl,
    portToServerUrl,
    resolveEffectiveTranslatorEngine,
    sanitizeDiarizationModel,
    sanitizeEndpointMechanism,
    sanitizePort,
    sanitizeProvider,
    sanitizeRunnerBackend,
    sanitizeSubtitleStyle,
    sanitizeTranslatorEngine,
    sanitizeVadModel,
    type BackgroundBroadcastMessage,
    type CloudProvider,
    type DiarizationModel,
    type EndpointMechanism,
    type ExtensionState,
    type ModelCatalogUpdate,
    type ProviderKind,
    type RunnerBackend,
    type RunnerStatus,
    type SubtitleStyle,
    type TranslatorEngine,
    type VadModel,
  } from '../../lib/messages';
  import {
    BUILTIN_MODELS,
    DEFAULT_LANGUAGE,
    DEFAULT_MODEL_ID,
    DEFAULT_QUANT_ID,
    DEFAULT_SERVER_URL,
    DEFAULT_TARGET_LANGUAGE,
    LANGUAGES,
    buildAsrModelGroups,
    buildFilenameLabelMap,
    buildVisibleModels,
    conflictsWithBuiltinModel,
    filterAsrModelGroups,
    formatBytes,
    formatSpeedMBps,
    isValidCustomFilename,
    loadModelVariants,
    parseModelVariants,
    pickVariantForModel,
    resolveModelSource,
    type AsrDropdownOption,
    type CustomModelDefinition,
    type DiscoveredModelVariant,
    type ModelEntry,
  } from '../../lib/models';

  type ServerHealth = 'checking' | 'online' | 'offline';
  type LocalFileInfo = { filename: string; bytes: number; supportsDirectS2tt?: boolean };
  type PopupTab = 'model' | 'display' | 'settings';
  type TranslationDropdownOption = {
    id: TranslatorEngine;
    label: string;
    description: string;
    badge?: string;
    badgeTone?: 'ok' | 'live' | 'muted';
  };

  const appVersion = `v${chrome.runtime.getManifest().version || '0.1.0'}`;
  const apiKeyLinks: Record<CloudProvider, string> = {
    google: 'https://aistudio.google.com/apikey',
    soniox: 'https://console.soniox.com',
    elevenlabs: 'https://elevenlabs.io/app/developers/api-keys',
  };

  let statusState = $state<ExtensionState>({
    status: 'idle',
    provider: 'local',
    tabId: null,
    modelId: DEFAULT_MODEL_ID,
    quantId: DEFAULT_QUANT_ID,
    hiddenModelIds: [],
    customModels: [],
    geminiApiKey: '',
    speechApiKeys: { soniox: '', elevenlabs: '' },
    elevenLabsModels: [],
    elevenLabsModelId: '',
    googleModelId: '',
    googleModels: [],
    googleTargetLanguage: DEFAULT_GOOGLE_TARGET_LANGUAGE,
    translatorEngine: DEFAULT_TRANSLATOR_ENGINE,
    translatorTargetLanguage: DEFAULT_TRANSLATOR_TARGET_LANGUAGE,
    enableVadEndpointing: true,
    vadModel: DEFAULT_VAD_MODEL,
    endpointMechanism: DEFAULT_ENDPOINT_MECHANISM,
    diarizationModel: DEFAULT_DIARIZATION_MODEL,
    language: DEFAULT_LANGUAGE,
    targetLanguage: DEFAULT_TARGET_LANGUAGE,
    showFurigana: true,
    enableDiarization: false,
    subtitleStyle: { ...DEFAULT_SUBTITLE_STYLE },
    serverUrl: DEFAULT_SERVER_URL,
    device: null,
    activity: '',
    progress: null,
    progressLabel: '',
    progressSpeedBps: null,
    downloadingFilename: null,
    downloadProgress: null,
    downloadLabel: '',
    downloadSpeedBps: null,
    error: null,
    lastText: '',
  });

  let activeTab = $state<PopupTab>('model');
  let provider = $state<ProviderKind>('local');
  let selectedModelId = $state(DEFAULT_MODEL_ID);
  let selectedQuantId = $state(DEFAULT_QUANT_ID);
  let hiddenModelIds = $state<string[]>([]);
  let customModels = $state<CustomModelDefinition[]>([]);
  let settingsLoaded = $state(false);
  let quantizations = $state<Record<string, {
    variants: DiscoveredModelVariant[];
    error?: string;
  }>>({});
  let geminiApiKey = $state('');
  let settingsProvider = $state<CloudProvider>('google');
  let apiKeyInput = $state('');
  let showApiKey = $state(false);
  let googleModels = $state<GoogleModelInfo[]>([]);
  let selectedGoogleModelId = $state('');
  let translatorEngine = $state<TranslatorEngine>(DEFAULT_TRANSLATOR_ENGINE);
  let translatorTargetLanguage = $state(DEFAULT_TRANSLATOR_TARGET_LANGUAGE);
  let hyMt3Bytes = $state<number | null>(null);
  let hyMt3Ready = $state(false);
  let googleModelsLoading = $state(false);
  let googleModelsError = $state<string | null>(null);
  let elevenLabsModelsRequested = $state(false);
  let elevenLabsModelsLoading = $state(false);
  let elevenLabsModelsError = $state('');
  let savingElevenLabsModel = $state(false);
  let apiKeyStatus = $state('');
  let apiKeyError = $state('');
  let savingApiKey = $state(false);
  let testingApiKey = $state(false);
  const apiKeyPending = $derived(savingApiKey || testingApiKey || googleModelsLoading);
  let asrModelSearch = $state('');
  let translationModelSearch = $state('');
  let selectedLanguage = $state(DEFAULT_LANGUAGE);
  let showFurigana = $state(true);
  let enableDiarization = $state(false);
  let enableVadEndpointing = $state(true);
  let vadModel = $state<VadModel>(DEFAULT_VAD_MODEL);
  let endpointMechanism = $state<EndpointMechanism>(DEFAULT_ENDPOINT_MECHANISM);
  let diarizationModel = $state<DiarizationModel>(DEFAULT_DIARIZATION_MODEL);
  let subtitleStyle = $state<SubtitleStyle>({ ...DEFAULT_SUBTITLE_STYLE });
  let portInput = $state(String(DEFAULT_SERVER_PORT));
  let portError = $state<string | null>(null);
  let portSavedMsg = $state('');

  let newCustomLabel = $state('');
  let newCustomDesc = $state('');
  let newCustomRepo = $state('');
  let newCustomFilename = $state('');
  let customModelUrl = $state('');
  let huggingFacePreview = $state<HuggingFaceModelPreview | null>(null);
  let checkingModel = $state(false);
  let modelCheckError = $state('');
  let savingCatalog = $state(false);
  let catalogError = $state<string | null>(null);

  let localError = $state<string | null>(null);
  let deletingFilename = $state<string | null>(null);
  const deleting = $derived(deletingFilename !== null);
  let openSections = $state({
    features: false,
    subtitleStyle: false,
    cloudApi: false,
    serverConnection: false,
    modelRunners: false,
    modelList: false,
    downloadedModels: false,
  });
  let serverHealth = $state<ServerHealth>('checking');
  let nativeFiles = $state<Record<string, LocalFileInfo>>({});
  let nativeCacheDir = $state('');
  let runners = $state<RunnerStatus[]>([]);
  let selectedRunnerBackends = $state<Record<string, RunnerBackend>>({});

  let modelMenuOpen = $state(false);
  let dropdownRef = $state<HTMLDivElement | null>(null);
  let translationMenuOpen = $state(false);
  let translationDropdownRef = $state<HTMLDivElement | null>(null);

  const activePort = $derived(parsePortFromServerUrl(statusState.serverUrl || DEFAULT_SERVER_URL));
  const activeServerUrl = $derived(portToServerUrl(activePort));
  const builtinModels = $derived(BUILTIN_MODELS.map((model) => ({
    ...model,
    variants: parseModelVariants(model, [
      ...Object.values(nativeFiles),
      ...(quantizations[model.id]?.variants ?? []),
    ]),
  })));
  const visibleModels = $derived(buildVisibleModels(hiddenModelIds, customModels, builtinModels));
  const selectedModel = $derived(
    visibleModels.find((m) => m.id === selectedModelId) ?? visibleModels[0]!,
  );
  const activeVariant = $derived(pickVariantForModel(selectedModel, selectedQuantId));
  const selectedVariantIndex = $derived(selectedModel.variants.findIndex((v) => v.id === activeVariant?.id));
  const modelSource = $derived(
    resolveModelSource(selectedModel, selectedQuantId),
  );
  const localFileInfo = $derived(
    modelSource ? nativeFiles[modelSource.filename] : undefined,
  );
  const downloadedSize = $derived(localFileInfo?.bytes);
  const localFileList = $derived<LocalFileInfo[]>(
    Object.values(nativeFiles).sort((a, b) => a.filename.localeCompare(b.filename)),
  );
  const filenameLabelMap = $derived(buildFilenameLabelMap(customModels, builtinModels));
  const unlistedLocalFiles = $derived(
    localFileList.filter((file) => !filenameLabelMap.has(file.filename)),
  );
  const importedModelId = $derived(huggingFacePreview && `custom:${huggingFacePreview.repo.toLowerCase()}`);
  const addableVariants = $derived.by(() => {
    const preview = huggingFacePreview;
    if (!preview) return [];
    return preview.variants.filter(({ filename }) =>
      !customModels.some((model) =>
        model.filename === filename || model.variants?.some((variant) => variant.filename === filename),
      ) && !conflictsWithBuiltinModel(filename, preview.repo),
    );
  });
  const importUnavailable = $derived.by(() => {
    if (!huggingFacePreview) return '';
    if (huggingFacePreview.unavailableReason) return huggingFacePreview.unavailableReason;
    if (customModels.some((model) => model.id === importedModelId)) return 'This model is already in your list.';
    if (!addableVariants.length) return 'These model filenames are already used by other models.';
    return '';
  });
  const totalDownloadedBytes = $derived(
    localFileList.reduce((sum, file) => sum + file.bytes, 0),
  );
  const downloadedModelsMeta = $derived(
    serverHealth !== 'online'
      ? ''
      : localFileList.length === 0
        ? '0'
        : `${localFileList.length} · ${formatBytes(totalDownloadedBytes)}`,
  );
  const installedRunnerCount = $derived(runners.filter((r) => r.installed).length);
  const runnersMeta = $derived(
    serverHealth !== 'online' || runners.length === 0
      ? ''
      : `${installedRunnerCount}/${runners.length} ready`,
  );
  const isJapaneseOnly = $derived(Boolean(modelSource?.japaneseOnly ?? selectedModel.japaneseOnly));
  const supportsDirectS2tt = $derived.by(() => {
    if (
      selectedModel.isCustom &&
      localFileInfo &&
      typeof localFileInfo.supportsDirectS2tt === 'boolean'
    ) {
      return localFileInfo.supportsDirectS2tt;
    }
    return Boolean(modelSource?.supportsDirectS2tt ?? selectedModel.supportsDirectS2tt);
  });
  const isDownloading = $derived(statusState.downloadingFilename !== null);
  const isCapturingState = $derived(
    statusState.status === 'loading' || statusState.status === 'listening',
  );
  const isBusy = $derived(isCapturingState || isDownloading);

  const hasGeminiApiKey = $derived(geminiApiKey.trim().length > 0);
  const settingsKey = $derived(settingsProvider === 'google'
    ? geminiApiKey
    : statusState.speechApiKeys[settingsProvider]);
  const activeCloudProvider = $derived(CLOUD_PROVIDERS.find((option) => option.id === provider));
  const hasActiveCloudKey = $derived(provider === 'google'
    ? hasGeminiApiKey
    : provider !== 'local' && Boolean(statusState.speechApiKeys[provider]));
  const cloudModelsLoading = $derived(
    (provider === 'google' && googleModelsLoading) ||
      (provider === 'elevenlabs' && elevenLabsModelsLoading),
  );
  const selectedGoogleModel = $derived(
    pickDefaultGoogleModel(googleModels, selectedGoogleModelId),
  );
  const downloadedFilenameSet = $derived(new Set(Object.keys(nativeFiles)));
  const asrModelGroups = $derived(
    buildAsrModelGroups({
      localModels: visibleModels,
      downloadedFilenames: downloadedFilenameSet,
      googleModels,
      hasGeminiApiKey,
      elevenLabsModels: statusState.elevenLabsModels,
      hasElevenLabsApiKey: Boolean(statusState.speechApiKeys.elevenlabs),
      hasSonioxApiKey: Boolean(statusState.speechApiKeys.soniox),
    }),
  );
  const filteredAsrModelGroups = $derived(filterAsrModelGroups(asrModelGroups, asrModelSearch));
  const activeAsrOptionKey = $derived.by(() => {
    if (provider === 'google') {
      return selectedGoogleModel ? `google:${selectedGoogleModel.id}` : 'google:default';
    }
    if (provider === 'elevenlabs') {
      const id = statusState.elevenLabsModelId;
      return id && statusState.elevenLabsModels.some((m) => m.id === id)
        ? `elevenlabs:${id}`
        : 'elevenlabs:default';
    }
    if (provider === 'soniox') {
      return 'soniox:realtime';
    }
    return `local:${selectedModel.id}`;
  });
  const selectedAsrOption = $derived.by(() => {
    for (const group of asrModelGroups) {
      const match = group.options.find((option) => option.key === activeAsrOptionKey);
      if (match) return match;
    }
    return asrModelGroups[0]!.options[0]!;
  });
  const googleSupportsDirectS2tt = $derived(
    selectedGoogleModel ? googleModelSupportsDirectS2tt(selectedGoogleModel.kind) : false,
  );
  const activeAsrSupportsDirectS2tt = $derived(
    provider === 'local'
      ? supportsDirectS2tt
      : provider === 'google'
        ? googleSupportsDirectS2tt
        : false,
  );
  const isTranslateOnlyAsr = $derived(
    provider === 'google' && selectedGoogleModel?.kind === 'translate-live',
  );
  const effectiveTranslatorEngine = $derived(
    resolveEffectiveTranslatorEngine(translatorEngine, {
      supportsDirectS2tt: activeAsrSupportsDirectS2tt,
      translateOnly: isTranslateOnlyAsr,
    }),
  );
  const translationOptions = $derived.by<TranslationDropdownOption[]>(() => {
    const options: TranslationDropdownOption[] = [];
    if (!isTranslateOnlyAsr) {
      options.push({
        id: 'disabled',
        label: 'Disabled',
        description: 'Transcribe in the spoken language only.',
      });
    }
    if (activeAsrSupportsDirectS2tt) {
      options.push(
        provider === 'local'
          ? {
              id: 'asr',
              label: 'Built-in ASR',
              description: 'Translate directly with the active ASR model (English output only).',
              badge: 'Direct · EN',
              badgeTone: 'live',
            }
          : {
              id: 'asr',
              label: 'Built-in ASR',
              description: 'Translate directly inside the selected Gemini model.',
              badge: 'Direct',
              badgeTone: 'live',
            },
      );
    }
    if (!isTranslateOnlyAsr) {
      options.push({
        id: 'hy-mt3',
        label: 'Hy-MT3 (1.8B)',
        description: 'Local GGUF translator via llama.cpp for any target language.',
        badge: hyMt3Ready ? 'Ready' : '~1.3 GB',
        badgeTone: hyMt3Ready ? 'ok' : 'muted',
      });
    }
    return options;
  });
  const filteredTranslationOptions = $derived.by(() => {
    const query = translationModelSearch.trim().toLowerCase();
    if (!query) return translationOptions;
    return translationOptions.filter((option) => {
      const hay = `${option.label} ${option.description} ${option.badge ?? ''}`.toLowerCase();
      return hay.includes(query);
    });
  });
  const selectedTranslationOption = $derived(
    translationOptions.find((option) => option.id === effectiveTranslatorEngine) ??
      translationOptions[0]!,
  );

  const usesCloudEndpointing = $derived(provider === 'soniox' || provider === 'elevenlabs');
  const supportsLocalEndpointing = $derived(
    provider === 'local' || (provider === 'google' && selectedGoogleModel?.transport === 'generate'),
  );
  const hasAsrModel = $derived(
    provider === 'local' || (hasActiveCloudKey && (provider !== 'google' || Boolean(selectedGoogleModel))),
  );
  const supportsSpokenLanguage = $derived(
    provider === 'local'
      ? !isJapaneseOnly
      : provider !== 'google' || selectedGoogleModel?.transport === 'generate' ||
        selectedGoogleModel?.kind === 'transcribe-live',
  );
  const startBlocked = $derived(
    provider !== 'local'
      ? !isCapturingState &&
          (serverHealth !== 'online' ||
            !hasActiveCloudKey ||
            (provider === 'google' && (!selectedGoogleModel || googleModelsLoading)) ||
            (provider === 'elevenlabs' && savingElevenLabsModel))
      : !isCapturingState && (serverHealth !== 'online' || !modelSource),
  );
  const displayError = $derived(localError ?? statusState.error);

  const statusBadge = $derived.by(() => {
    if (statusState.status === 'listening') {
      const cloud = CLOUD_PROVIDERS.find((option) => option.id === statusState.device);
      if (cloud) return `Listening · ${cloud.label}`;
      return statusState.device === 'metal' ? 'Listening · METAL' : 'Listening · VULKAN';
    }
    if (statusState.status === 'loading' || isDownloading) {
      if (
        isDownloading ||
        statusState.progressLabel.toLowerCase().startsWith('downloading')
      ) {
        return 'Downloading';
      }
      return statusState.provider !== 'local' ? 'Connecting' : 'Loading';
    }
    if (statusState.status === 'error') return 'Error';
    return 'Idle';
  });

  const activeProgress = $derived(
    isDownloading
      ? statusState.downloadProgress
      : statusState.status === 'loading'
        ? statusState.progress
        : null,
  );
  const activeProgressLabel = $derived(
    isDownloading
      ? statusState.downloadLabel
      : statusState.status === 'loading'
        ? statusState.progressLabel
        : '',
  );
  const activeSpeedBps = $derived(
    isDownloading
      ? statusState.downloadSpeedBps
      : statusState.status === 'loading'
        ? statusState.progressSpeedBps
        : null,
  );
  const activeSpeedLabel = $derived(
    activeSpeedBps !== null && activeSpeedBps > 0 ? formatSpeedMBps(activeSpeedBps) : '',
  );
  const showProgress = $derived(isDownloading || statusState.status === 'loading');

  async function loadQuantizations(model: ModelEntry) {
    quantizations[model.id] = { variants: [] };
    try {
      quantizations[model.id] = { variants: await loadModelVariants(model) };
    } catch (err) {
      quantizations[model.id] = {
        variants: [],
        error: err instanceof Error ? err.message : String(err),
      };
    }
  }

  $effect(() => {
    if (settingsLoaded && provider === 'local' && !selectedModel.isCustom && !quantizations[selectedModel.id]) {
      void loadQuantizations(selectedModel);
    }
  });

  function applyModelsPayload(data: {
    cacheDir?: string;
    files?: LocalFileInfo[];
    hyMt3Bytes?: number;
    hyMt3Ready?: boolean;
    runners?: RunnerStatus[];
  }) {
    if (data.cacheDir) nativeCacheDir = data.cacheDir;
    if (Array.isArray(data.files)) {
      const next: Record<string, LocalFileInfo> = {};
      for (const file of data.files) {
        next[file.filename] = file;
      }
      nativeFiles = next;
    }
    hyMt3Bytes = typeof data.hyMt3Bytes === 'number' ? data.hyMt3Bytes : null;
    hyMt3Ready = Boolean(data.hyMt3Ready);
    if (Array.isArray(data.runners)) {
      runners = data.runners;
      const nextBackends: Record<string, RunnerBackend> = { ...selectedRunnerBackends };
      for (const runner of data.runners) {
        if (!runner.bundled && !nextBackends[runner.id]) {
          nextBackends[runner.id] = sanitizeRunnerBackend(runner.activeBackend);
        }
      }
      selectedRunnerBackends = nextBackends;
    }
  }

  function pingServer(url = activeServerUrl, silent = false) {
    if (!silent) {
      serverHealth = 'checking';
    }
    const markOffline = () => {
      serverHealth = 'offline';
      nativeFiles = {};
      nativeCacheDir = '';
      hyMt3Bytes = null;
      hyMt3Ready = false;
      runners = [];
    };
    try {
      const ws = new WebSocket(url);
      let gotPong = false;
      let gotModels = false;
      const timer = setTimeout(() => {
        ws.close();
        if (!gotPong) markOffline();
      }, 1500);

      ws.onopen = () => {
        ws.send(JSON.stringify({ type: 'ping' }));
        ws.send(JSON.stringify({ type: 'listModels' }));
      };
      ws.onmessage = (ev) => {
        try {
          const data = JSON.parse(String(ev.data)) as {
            type?: string;
            cacheDir?: string;
            files?: LocalFileInfo[];
            hyMt3Bytes?: number;
            hyMt3Ready?: boolean;
            runners?: RunnerStatus[];
          };
          if (data.type === 'pong') {
            gotPong = true;
            serverHealth = 'online';
          } else if (data.type === 'models') {
            gotModels = true;
            applyModelsPayload(data);
          }
          if (gotPong && gotModels) {
            clearTimeout(timer);
            ws.close();
          }
        } catch {
          // Ignore malformed messages
        }
      };
      ws.onerror = () => {
        clearTimeout(timer);
        markOffline();
      };
    } catch {
      markOffline();
    }
  }

  function switchTab(tab: PopupTab) {
    activeTab = tab;
    modelMenuOpen = false;
    asrModelSearch = '';
    translationMenuOpen = false;
    translationModelSearch = '';
    portSavedMsg = '';
    if (tab === 'settings' && !apiKeyPending) {
      selectSettingsProvider(provider === 'local' ? settingsProvider : provider);
    }
  }

  function selectSettingsProvider(next: CloudProvider) {
    settingsProvider = next;
    apiKeyInput = next === 'google' ? geminiApiKey : statusState.speechApiKeys[next];
    showApiKey = false;
    apiKeyStatus = '';
    apiKeyError = '';
  }

  $effect(() => {
    if (settingsLoaded && provider === 'elevenlabs' && hasActiveCloudKey &&
        serverHealth === 'online' && statusState.elevenLabsModels.length === 0 &&
        !elevenLabsModelsRequested) {
      void refreshElevenLabsModels();
    }
  });

  function refreshServerStatus() {
    if (serverHealth === 'online' && hasActiveCloudKey) {
      if (provider === 'google') {
        void refreshGoogleModels();
        return;
      }
      if (provider === 'elevenlabs') {
        void refreshElevenLabsModels();
        return;
      }
    }
    pingServer();
  }

  async function refreshElevenLabsModels() {
    elevenLabsModelsRequested = true;
    elevenLabsModelsLoading = true;
    elevenLabsModelsError = '';
    try {
      const result = await chrome.runtime.sendMessage({ type: 'REFRESH_ELEVENLABS_MODELS' });
      if (!result?.ok) throw new Error(result?.error ?? 'Could not load ElevenLabs models.');
    } catch (err) {
      elevenLabsModelsError = err instanceof Error ? err.message : String(err);
    } finally {
      elevenLabsModelsLoading = false;
    }
  }

  async function selectElevenLabsModel(modelId: string) {
    savingElevenLabsModel = true;
    try {
      const result = await chrome.runtime.sendMessage({
        type: 'SET_ELEVENLABS_MODEL',
        modelId,
      });
      if (!result?.ok) throw new Error(result?.error ?? 'Could not save the ElevenLabs model.');
      localError = null;
    } catch (err) {
      localError = err instanceof Error ? err.message : String(err);
    } finally {
      savingElevenLabsModel = false;
    }
  }

  async function refreshGoogleModels(key = geminiApiKey) {
    const trimmed = key.trim();
    if (!trimmed) {
      googleModelsError = 'Enter a Google Gemini API key first.';
      return;
    }
    googleModelsLoading = true;
    googleModelsError = null;
    try {
      const fetched = await fetchGoogleModelsViaServer(activeServerUrl, trimmed);
      serverHealth = 'online';
      googleModels = fetched;
      const picked = pickDefaultGoogleModel(fetched, selectedGoogleModelId);
      selectedGoogleModelId = picked?.id ?? '';
      if (fetched.length === 0) {
        googleModelsError = 'No speech-capable Gemini models were returned for this key.';
      }
      chrome.runtime.sendMessage(
        {
          type: 'SET_GOOGLE_MODELS',
          models: fetched,
          googleModelId: selectedGoogleModelId,
        },
        () => {
          void chrome.runtime.lastError;
        },
      );
    } catch (err) {
      googleModelsError = err instanceof Error ? err.message : String(err);
    } finally {
      googleModelsLoading = false;
    }
  }

  async function handleTestConnection() {
    const key = apiKeyInput.trim();
    if (!settingsLoaded || !key || apiKeyPending || isBusy || deleting) return;
    testingApiKey = true;
    apiKeyStatus = '';
    apiKeyError = '';
    try {
      await testCloudConnection(activeServerUrl, settingsProvider, key, statusState.elevenLabsModelId);
      apiKeyStatus = 'Connection successful';
    } catch (err) {
      apiKeyError = err instanceof Error ? err.message : 'Could not test the connection.';
    } finally {
      testingApiKey = false;
    }
  }

  async function updateApiKey(clear = false) {
    if (apiKeyPending || isBusy || deleting) return;
    const key = clear ? '' : apiKeyInput.trim();
    if (!clear && !key) return;
    const selected = settingsProvider;
    savingApiKey = true;
    apiKeyStatus = '';
    apiKeyError = '';
    try {
      if (selected === 'google') {
        const models = clear ? [] : await fetchGoogleModelsViaServer(activeServerUrl, key);
        const modelId = pickDefaultGoogleModel(models, selectedGoogleModelId)?.id ?? '';
        const result = await chrome.runtime.sendMessage({
          type: 'SET_GEMINI_API_KEY',
          apiKey: key,
          models,
          googleModelId: modelId,
        });
        if (!result?.ok) throw new Error(result?.error ?? 'Could not update the API key.');
        if (!clear) serverHealth = 'online';
        googleModelsError = !clear && models.length === 0 ? 'No speech-capable Gemini models were found.' : null;
        apiKeyStatus = clear ? 'Key cleared' : `Saved · ${models.length} models`;
      } else {
        const result = await chrome.runtime.sendMessage({
          type: 'SET_SPEECH_API_KEY',
          provider: selected,
          apiKey: key,
        });
        if (!result?.ok) throw new Error(result?.error ?? 'Could not update the API key.');
        apiKeyStatus = clear ? 'Key cleared' : 'Key saved';
      }
      apiKeyInput = key;
    } catch (err) {
      apiKeyError = err instanceof Error ? err.message : String(err);
    } finally {
      savingApiKey = false;
    }
  }

  function handleLanguageChange(lang: string) {
    selectedLanguage = lang;
    chrome.runtime.sendMessage({ type: 'SET_LANGUAGE', language: lang }, () => {
      void chrome.runtime.lastError;
    });
  }

  function handleTranslatorEngineChange(rawEngine: string) {
    const clean = sanitizeTranslatorEngine(rawEngine);
    translatorEngine = clean;
    chrome.runtime.sendMessage(
      { type: 'SET_TRANSLATOR_ENGINE', translatorEngine: clean },
      () => {
        void chrome.runtime.lastError;
      },
    );
  }

  function handleTranslatorTargetLanguageChange(rawTarget: string) {
    const clean = sanitizeTranslatorTargetLanguage(rawTarget);
    translatorTargetLanguage = clean;
    chrome.runtime.sendMessage(
      { type: 'SET_TRANSLATOR_TARGET_LANGUAGE', targetLanguage: clean },
      () => {
        void chrome.runtime.lastError;
      },
    );
  }

  function applyPort(rawPort: string | number) {
    const validPort = sanitizePort(rawPort);
    if (validPort === null) {
      portError = 'Enter a valid port between 1 and 65535.';
      portSavedMsg = '';
      return;
    }

    portError = null;
    const nextUrl = portToServerUrl(validPort);
    portInput = String(validPort);
    statusState = { ...statusState, serverUrl: nextUrl };
    portSavedMsg = 'Saved';
    chrome.runtime.sendMessage({ type: 'SET_SERVER_URL', serverUrl: nextUrl }, () => {
      void chrome.runtime.lastError;
    });
    pingServer(nextUrl);
  }

  function resetPort() {
    applyPort(DEFAULT_SERVER_PORT);
  }

  function toggleMenu() {
    if (isBusy || deleting) return;
    translationMenuOpen = false;
    translationModelSearch = '';
    modelMenuOpen = !modelMenuOpen;
    if (!modelMenuOpen) {
      asrModelSearch = '';
      return;
    }
    if (serverHealth === 'online') {
      if (hasGeminiApiKey && googleModels.length === 0 && !googleModelsLoading) {
        void refreshGoogleModels();
      }
      if (
        Boolean(statusState.speechApiKeys.elevenlabs) &&
        statusState.elevenLabsModels.length === 0 &&
        !elevenLabsModelsRequested
      ) {
        void refreshElevenLabsModels();
      }
    }
  }

  function selectAsrOption(option: AsrDropdownOption) {
    if (isBusy || deleting) return;
    if (provider !== option.provider) {
      provider = option.provider;
      chrome.runtime.sendMessage({ type: 'SET_PROVIDER', provider: option.provider }, () => {
        void chrome.runtime.lastError;
      });
    }
    if (option.provider === 'local' && option.modelId) {
      selectedModelId = option.modelId;
      const nextModel = visibleModels.find((m) => m.id === option.modelId) ?? visibleModels[0]!;
      selectedQuantId = pickVariantForModel(nextModel, selectedQuantId)?.id ?? selectedQuantId;
    } else if (option.provider === 'google') {
      if (option.modelId) {
        selectedGoogleModelId = option.modelId;
        chrome.runtime.sendMessage({ type: 'SET_GOOGLE_MODEL', googleModelId: option.modelId }, () => {
          void chrome.runtime.lastError;
        });
      } else if (serverHealth === 'online' && hasGeminiApiKey && googleModels.length === 0 && !googleModelsLoading) {
        void refreshGoogleModels();
      }
    } else if (option.provider === 'elevenlabs') {
      if (option.modelId && option.modelId !== statusState.elevenLabsModelId) {
        void selectElevenLabsModel(option.modelId);
      } else if (
        serverHealth === 'online' &&
        Boolean(statusState.speechApiKeys.elevenlabs) &&
        statusState.elevenLabsModels.length === 0 &&
        !elevenLabsModelsRequested
      ) {
        void refreshElevenLabsModels();
      }
    }
    modelMenuOpen = false;
    asrModelSearch = '';
    localError = null;
  }

  function toggleTranslationMenu() {
    if (isBusy || isTranslateOnlyAsr) return;
    modelMenuOpen = false;
    asrModelSearch = '';
    translationMenuOpen = !translationMenuOpen;
    if (!translationMenuOpen) {
      translationModelSearch = '';
    }
  }

  function selectTranslationOption(option: TranslationDropdownOption) {
    if (isBusy || isTranslateOnlyAsr) return;
    handleTranslatorEngineChange(option.id);
    translationMenuOpen = false;
    translationModelSearch = '';
    localError = null;
  }

  async function saveModelCatalog(
    update: ModelCatalogUpdate,
    nextModelId = selectedModelId,
  ) {
    if (savingCatalog) return false;
    savingCatalog = true;
    catalogError = null;
    try {
      const result = await chrome.runtime.sendMessage({
        type: 'SET_MODEL_CATALOG',
        update,
      });
      if (!result?.ok) throw new Error(result?.error ?? 'Could not save the model list.');
      hiddenModelIds = result.hiddenModelIds;
      customModels = result.customModels;
      const nextVisible = buildVisibleModels(hiddenModelIds, customModels, builtinModels);
      const active = nextVisible.find((m) => m.id === nextModelId) ?? nextVisible[0]!;
      selectedModelId = active.id;
      selectedQuantId = pickVariantForModel(active, selectedQuantId)?.id ?? selectedQuantId;
      return true;
    } catch (err) {
      catalogError = err instanceof Error ? err.message : String(err);
      return false;
    } finally {
      savingCatalog = false;
    }
  }

  function toggleBuiltinVisibility(id: string) {
    const visible = hiddenModelIds.includes(id);
    if (!visible && visibleModels.length <= 1) return;
    void saveModelCatalog({ action: 'set-builtin-visibility', id, visible });
  }

  function clearModelPreview() {
    huggingFacePreview = null;
    modelCheckError = '';
    catalogError = null;
  }

  async function handleCheckCustomModel(event: SubmitEvent) {
    event.preventDefault();
    const url = customModelUrl.trim();
    if (!url || checkingModel || isBusy || deleting || savingCatalog) return;
    clearModelPreview();
    checkingModel = true;
    try {
      const preview = await checkHuggingFaceModel(url);
      if (url === customModelUrl.trim()) huggingFacePreview = preview;
    } catch (err) {
      if (url === customModelUrl.trim()) {
        modelCheckError = err instanceof Error ? err.message : String(err);
      }
    } finally {
      checkingModel = false;
    }
  }

  async function handleAddHuggingFaceModel() {
    const preview = huggingFacePreview;
    const id = importedModelId;
    const variants = [...addableVariants];
    const firstVariant = variants[0];
    if (!preview || !id || !firstVariant || importUnavailable || isBusy || deleting) return;
    const created: CustomModelDefinition = {
      id,
      label: preview.label,
      description: preview.description,
      repo: preview.repo,
      filename: firstVariant.filename,
      variants,
    };
    if (await saveModelCatalog({ action: 'add', model: created }, id)) {
      customModelUrl = '';
      clearModelPreview();
    }
  }

  async function handleAddModelByFilename(event: SubmitEvent) {
    event.preventDefault();
    const filename = newCustomFilename.trim();
    if (!isValidCustomFilename(filename)) {
      catalogError = 'Enter a valid .bin filename (for example ggml-large-v3-q8_0.bin).';
      return;
    }
    if (filenameLabelMap.has(filename)) {
      catalogError = `"${filename}" is already in your model list.`;
      return;
    }
    const label = newCustomLabel.trim() || filename.replace(/\.bin$/i, '');
    const description = newCustomDesc.trim() || 'Custom GGML model.';
    const created: CustomModelDefinition = {
      id: `custom:${filename}`,
      label,
      description,
      repo: newCustomRepo.trim() || undefined,
      filename,
    };

    if (await saveModelCatalog({ action: 'add', model: created }, created.id)) {
      newCustomLabel = '';
      newCustomDesc = '';
      newCustomRepo = '';
      newCustomFilename = '';
    }
  }

  function handleRemoveCustomModel(id: string) {
    void saveModelCatalog({ action: 'remove', id });
  }

  function handleWindowClick(e: MouseEvent) {
    const target = e.target as Node;
    if (modelMenuOpen && dropdownRef && !dropdownRef.contains(target)) {
      modelMenuOpen = false;
      asrModelSearch = '';
    }
    if (translationMenuOpen && translationDropdownRef && !translationDropdownRef.contains(target)) {
      translationMenuOpen = false;
      translationModelSearch = '';
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    if (modelMenuOpen) {
      modelMenuOpen = false;
      asrModelSearch = '';
    }
    if (translationMenuOpen) {
      translationMenuOpen = false;
      translationModelSearch = '';
    }
  }

  onMount(() => {
    chrome.runtime.sendMessage({ type: 'GET_STATE' }, (res: ExtensionState | undefined) => {
      settingsLoaded = true;
      if (chrome.runtime.lastError || !res) {
        pingServer();
        return;
      }
      statusState = res;
      provider = sanitizeProvider(res.provider);
      hiddenModelIds = res.hiddenModelIds ?? [];
      customModels = res.customModels ?? [];
      selectedModelId = res.modelId || DEFAULT_MODEL_ID;
      selectedQuantId = res.quantId || DEFAULT_QUANT_ID;
      geminiApiKey = res.geminiApiKey ?? '';
      if (activeTab === 'settings') {
        selectSettingsProvider(provider === 'local' ? settingsProvider : provider);
      }
      googleModels = res.googleModels ?? [];
      selectedGoogleModelId = res.googleModelId || '';
      translatorEngine = sanitizeTranslatorEngine(res.translatorEngine);
      translatorTargetLanguage = sanitizeTranslatorTargetLanguage(res.translatorTargetLanguage);
      selectedLanguage = res.language || DEFAULT_LANGUAGE;
      showFurigana = res.showFurigana !== false;
      diarizationModel = sanitizeDiarizationModel(
        res.diarizationModel,
        Boolean(res.enableDiarization),
      );
      enableDiarization = diarizationModel !== 'disabled';
      enableVadEndpointing = res.enableVadEndpointing !== false;
      vadModel = sanitizeVadModel(res.vadModel);
      endpointMechanism = sanitizeEndpointMechanism(res.endpointMechanism);
      subtitleStyle = sanitizeSubtitleStyle(res.subtitleStyle);
      const url = res.serverUrl || DEFAULT_SERVER_URL;
      portInput = String(parsePortFromServerUrl(url));
      pingServer(url);
      if (
        provider === 'google' &&
        geminiApiKey.trim().length > 0 &&
        googleModels.length === 0
      ) {
        void refreshGoogleModels(geminiApiKey);
      }
    });

    const onMessage = (msg: BackgroundBroadcastMessage) => {
      if (msg.type === 'STATE_CHANGED') {
        const prevStatus = statusState.status;
        const prevDownloading = statusState.downloadingFilename;
        if (msg.state.modelId !== statusState.modelId || msg.state.quantId !== statusState.quantId) {
          selectedModelId = msg.state.modelId;
          selectedQuantId = msg.state.quantId;
        }
        statusState = msg.state;
        provider = sanitizeProvider(msg.state.provider);
        hiddenModelIds = msg.state.hiddenModelIds ?? [];
        customModels = msg.state.customModels ?? [];
        geminiApiKey = msg.state.geminiApiKey ?? '';
        googleModels = msg.state.googleModels ?? [];
        selectedGoogleModelId = msg.state.googleModelId ?? '';
        selectedLanguage = msg.state.language || DEFAULT_LANGUAGE;
        translatorEngine = sanitizeTranslatorEngine(msg.state.translatorEngine);
        translatorTargetLanguage = sanitizeTranslatorTargetLanguage(
          msg.state.translatorTargetLanguage,
        );
        showFurigana = msg.state.showFurigana !== false;
        diarizationModel = sanitizeDiarizationModel(
          msg.state.diarizationModel,
          Boolean(msg.state.enableDiarization),
        );
        enableDiarization = diarizationModel !== 'disabled';
        enableVadEndpointing = msg.state.enableVadEndpointing !== false;
        vadModel = sanitizeVadModel(msg.state.vadModel);
        endpointMechanism = sanitizeEndpointMechanism(msg.state.endpointMechanism);
        if (msg.state.subtitleStyle) {
          subtitleStyle = sanitizeSubtitleStyle(msg.state.subtitleStyle);
        }
        if (!portError && msg.state.serverUrl) {
          portInput = String(parsePortFromServerUrl(msg.state.serverUrl));
        }
        if (
          (prevStatus !== 'listening' && msg.state.status === 'listening') ||
          (prevStatus === 'loading' &&
            (msg.state.status === 'idle' || msg.state.status === 'error')) ||
          (prevDownloading !== null && msg.state.downloadingFilename === null)
        ) {
          pingServer(msg.state.serverUrl || activeServerUrl, true);
        }
      }
    };
    chrome.runtime.onMessage.addListener(onMessage);
    return () => chrome.runtime.onMessage.removeListener(onMessage);
  });

  function handleCancelDownload() {
    localError = null;
    chrome.runtime.sendMessage({ type: 'CANCEL_DOWNLOAD' }, (res: ExtensionState | undefined) => {
      if (chrome.runtime.lastError) {
        localError = chrome.runtime.lastError.message ?? 'Failed to cancel download';
        return;
      }
      if (res) statusState = res;
    });
  }

  function handleDelete(filename = modelSource?.filename) {
    if (isBusy || deleting || !filename) return;
    localError = null;
    deletingFilename = filename;

    const ws = new WebSocket(activeServerUrl);
    ws.onopen = () => {
      ws.send(JSON.stringify({ type: 'deleteModel', filename }));
    };
    ws.onmessage = (ev) => {
      try {
        const data = JSON.parse(String(ev.data)) as {
          type?: string;
          error?: string;
          cacheDir?: string;
          files?: LocalFileInfo[];
          hyMt3Bytes?: number;
          hyMt3Ready?: boolean;
          runners?: RunnerStatus[];
        };
        if (data.type === 'models') {
          applyModelsPayload(data);
          deletingFilename = null;
          ws.close();
        } else if (data.type === 'error') {
          localError = data.error ?? 'Delete failed';
          deletingFilename = null;
          ws.close();
        }
      } catch {
        // Ignore parse failures
      }
    };
    ws.onerror = () => {
      localError = 'Server offline — could not delete local model.';
      deletingFilename = null;
    };
  }

  function handleDeleteTranslator() {
    if (isBusy || deleting) return;
    localError = null;
    deletingFilename = 'hy-mt3-1.8b.gguf';

    const ws = new WebSocket(activeServerUrl);
    ws.onopen = () => {
      ws.send(JSON.stringify({ type: 'deleteTranslator' }));
    };
    ws.onmessage = (ev) => {
      try {
        const data = JSON.parse(String(ev.data)) as {
          type?: string;
          error?: string;
          cacheDir?: string;
          files?: LocalFileInfo[];
          hyMt3Bytes?: number;
          hyMt3Ready?: boolean;
          runners?: RunnerStatus[];
        };
        if (data.type === 'models') {
          applyModelsPayload(data);
          deletingFilename = null;
          ws.close();
        } else if (data.type === 'error') {
          localError = data.error ?? 'Delete failed';
          deletingFilename = null;
          ws.close();
        }
      } catch {
        // Ignore parse failures
      }
    };
    ws.onerror = () => {
      localError = 'Server offline — could not delete Hy-MT3.';
      deletingFilename = null;
    };
  }

  function handleInstallRunner(runner: RunnerStatus) {
    if (isBusy || deleting) return;
    localError = null;
    const backend = selectedRunnerBackends[runner.id] ?? 'auto';
    chrome.runtime.sendMessage(
      {
        type: 'INSTALL_RUNNER',
        runner: runner.id,
        backend,
        serverUrl: activeServerUrl,
      },
      (res: ExtensionState | undefined) => {
        if (chrome.runtime.lastError) {
          localError = chrome.runtime.lastError.message ?? `Failed to start ${runner.label} install`;
          return;
        }
        if (res) statusState = res;
      },
    );
  }

  function handleDeleteRunner(runner: RunnerStatus) {
    if (isBusy || deleting) return;
    localError = null;
    deletingFilename = `runner:${runner.id}`;

    const ws = new WebSocket(activeServerUrl);
    ws.onopen = () => {
      ws.send(JSON.stringify({ type: 'deleteRunner', runner: runner.id }));
    };
    ws.onmessage = (ev) => {
      try {
        const data = JSON.parse(String(ev.data)) as {
          type?: string;
          error?: string;
          cacheDir?: string;
          files?: LocalFileInfo[];
          hyMt3Bytes?: number;
          hyMt3Ready?: boolean;
          runners?: RunnerStatus[];
        };
        if (data.type === 'models') {
          applyModelsPayload(data);
          deletingFilename = null;
          ws.close();
        } else if (data.type === 'error') {
          localError = data.error ?? 'Delete failed';
          deletingFilename = null;
          ws.close();
        }
      } catch {
        // Ignore parse failures
      }
    };
    ws.onerror = () => {
      localError = `Server offline — could not delete ${runner.label}.`;
      deletingFilename = null;
    };
  }

  async function handleStart() {
    localError = null;
    const selectedProvider = provider;

    if (selectedProvider !== 'local') {
      if (serverHealth !== 'online') {
        localError = `Native server is offline on port ${activePort}. Start it first before capturing.`;
        return;
      }
      if (!hasActiveCloudKey) {
        localError = `Set your ${activeCloudProvider?.label} API key in Settings first.`;
        return;
      }
      const googleModel = selectedProvider === 'google' ? selectedGoogleModel : undefined;
      if (selectedProvider === 'google' && !googleModel) {
        localError = 'No Gemini model selected. Click Refresh or check your API key.';
        return;
      }

      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      if (!tab?.id || (tab.url && /^(chrome|chrome-extension|edge|about):/i.test(tab.url))) {
        localError = 'Open a standard webpage (e.g. YouTube or Twitch) before starting.';
        return;
      }

      chrome.runtime.sendMessage(
        {
          type: 'START_CAPTURE',
          provider: selectedProvider,
          tabId: tab.id,
          modelId: googleModel?.id ?? '',
          quantId: '',
          googleModel,
          language: selectedLanguage,
          googleTargetLanguage:
            effectiveTranslatorEngine === 'asr' ? translatorTargetLanguage : 'same',
          translatorEngine: effectiveTranslatorEngine,
          translatorTargetLanguage,
          enableVadEndpointing,
          vadModel,
          endpointMechanism,
          diarizationModel,
          enableDiarization,
          serverUrl: activeServerUrl,
        },
        (res: ExtensionState | undefined) => {
          if (chrome.runtime.lastError) {
            localError = chrome.runtime.lastError.message ?? 'Failed to start capture';
            return;
          }
          if (res) statusState = res;
        },
      );
      return;
    }

    if (serverHealth !== 'online') {
      localError = `Native server is offline on port ${activePort}. Start it first before capturing.`;
      return;
    }
    if (!modelSource || !activeVariant) {
      localError = 'Select an available quantization before starting.';
      return;
    }

    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab?.id || (tab.url && /^(chrome|chrome-extension|edge|about):/i.test(tab.url))) {
      localError = 'Open a standard webpage (e.g. YouTube or Twitch) before starting.';
      return;
    }

    const effectiveLanguage = isJapaneseOnly ? 'ja' : selectedLanguage;

    chrome.runtime.sendMessage(
      {
        type: 'START_CAPTURE',
        provider: 'local',
        tabId: tab.id,
        modelId: selectedModel.id,
        quantId: activeVariant.id,
        source: { ...modelSource, supportsDirectS2tt },
        language: effectiveLanguage,
        targetLanguage: effectiveTranslatorEngine === 'asr' ? 'en' : 'same',
        translatorEngine: effectiveTranslatorEngine,
        translatorTargetLanguage,
        enableVadEndpointing,
        vadModel,
        endpointMechanism,
        diarizationModel,
        enableDiarization,
        serverUrl: activeServerUrl,
      },
      (res: ExtensionState | undefined) => {
        if (chrome.runtime.lastError) {
          localError = chrome.runtime.lastError.message ?? 'Failed to start capture';
          return;
        }
        if (res) statusState = res;
      },
    );
  }

  function handleToggleFurigana(enabled: boolean) {
    showFurigana = enabled;
    chrome.runtime.sendMessage({ type: 'SET_FURIGANA', enabled }, () => {
      void chrome.runtime.lastError;
    });
  }

  function handleSpeechDetectionChange(raw: string) {
    const model = raw === 'disabled' ? 'disabled' : sanitizeVadModel(raw);
    enableVadEndpointing = model !== 'disabled';
    if (model !== 'disabled') vadModel = model;
    chrome.runtime.sendMessage({ type: 'SET_SPEECH_DETECTION', model }, () => {
      void chrome.runtime.lastError;
    });
  }

  function handleEndpointMechanismChange(raw: string) {
    const clean = sanitizeEndpointMechanism(raw);
    endpointMechanism = clean;
    chrome.runtime.sendMessage(
      { type: 'SET_ENDPOINT_MECHANISM', endpointMechanism: clean },
      () => {
        void chrome.runtime.lastError;
      },
    );
  }

  function handleDiarizationModelChange(raw: string) {
    const clean = sanitizeDiarizationModel(raw, false);
    diarizationModel = clean;
    enableDiarization = clean !== 'disabled';
    chrome.runtime.sendMessage(
      { type: 'SET_DIARIZATION_MODEL', diarizationModel: clean },
      () => {
        void chrome.runtime.lastError;
      },
    );
  }

  function updateStyle(patch: Partial<SubtitleStyle>) {
    subtitleStyle = sanitizeSubtitleStyle({ ...subtitleStyle, ...patch });
    chrome.runtime.sendMessage({ type: 'SET_STYLE', style: subtitleStyle }, () => {
      void chrome.runtime.lastError;
    });
  }

  function resetStyle() {
    updateStyle(DEFAULT_SUBTITLE_STYLE);
  }

  function commitStyleInt(key: 'maxLines' | 'lineExpireSec', input: HTMLInputElement) {
    const parsed = Number.parseInt(input.value.trim(), 10);
    if (Number.isFinite(parsed)) {
      updateStyle({ [key]: parsed });
    }
    input.value = String(subtitleStyle[key]);
  }

  function handleStop() {
    localError = null;
    chrome.runtime.sendMessage({ type: 'STOP_CAPTURE' }, (res: ExtensionState | undefined) => {
      if (res) statusState = res;
    });
  }
</script>

<svelte:window onclick={handleWindowClick} onkeydown={handleWindowKeydown} />

<main class="panel">
  <header class="header">
    <div class="title-wrap">
      <h1>Live Subtitles</h1>
      <span class="version-tag">{appVersion}</span>
    </div>
    <span class="badge" data-status={isDownloading ? 'loading' : statusState.status}>
      {statusBadge}
    </span>
  </header>

  <div class="server-row">
    <span
      class="server-pill"
      data-health={serverHealth === 'online' && cloudModelsLoading ? 'checking' : serverHealth}
    >
      <span class="server-dot" aria-hidden="true"></span>
      {#if serverHealth === 'checking'}
        Checking...
      {:else if serverHealth === 'offline'}
        Offline
      {:else if cloudModelsLoading}
        Loading models...
      {:else}
        {provider === 'local' ? 'Online' : 'Server online'}
      {/if}
    </span>
    <button
      type="button"
      class="secondary-btn"
      onclick={refreshServerStatus}
      disabled={isBusy || cloudModelsLoading || (provider === 'elevenlabs' && savingElevenLabsModel)}
    >
      Refresh
    </button>
  </div>

  <div class="tab-bar" role="tablist" aria-label="Popup sections">
    <button
      type="button"
      role="tab"
      aria-selected={activeTab === 'model'}
      class="tab-btn"
      data-active={activeTab === 'model'}
      onclick={() => switchTab('model')}
    >
      Model
    </button>
    <button
      type="button"
      role="tab"
      aria-selected={activeTab === 'display'}
      class="tab-btn"
      data-active={activeTab === 'display'}
      onclick={() => switchTab('display')}
    >
      Display
    </button>
    <button
      type="button"
      role="tab"
      aria-selected={activeTab === 'settings'}
      class="tab-btn"
      data-active={activeTab === 'settings'}
      onclick={() => switchTab('settings')}
    >
      Settings
    </button>
  </div>

  {#if activeTab === 'model'}
    <div class="field" bind:this={dropdownRef}>
      <span>ASR Model</span>
      <div class="dropdown">
        <button
          type="button"
          class="dropdown-trigger"
          aria-label={`ASR Model: ${selectedAsrOption.label}`}
          aria-expanded={modelMenuOpen}
          disabled={!settingsLoaded || isBusy || deleting}
          onclick={toggleMenu}
        >
          <span class="trigger-label">{selectedAsrOption.label}</span>
          <span class="trigger-meta">
            {#if provider !== 'local' && activeCloudProvider}
              <span class="pill-size">{activeCloudProvider.label}</span>
            {/if}
            {#if selectedAsrOption.badge}
              <span
                class={selectedAsrOption.badgeTone === 'ok'
                  ? 'pill-ok'
                  : selectedAsrOption.badgeTone === 'live'
                    ? 'pill-live'
                    : 'pill-size'}
              >
                {selectedAsrOption.badge}
              </span>
            {/if}
            <span class="caret">{modelMenuOpen ? '▲' : '▼'}</span>
          </span>
        </button>

        {#if modelMenuOpen}
          <div class="dropdown-menu" role="listbox">
            <div class="dropdown-search">
              <input
                type="text"
                bind:value={asrModelSearch}
                placeholder="Search models or providers..."
                aria-label="Search ASR models"
              />
            </div>
            <div class="option-list">
              {#if filteredAsrModelGroups.length === 0}
                <div class="option-empty">No matching models.</div>
              {:else}
                {#each filteredAsrModelGroups as group (group.provider)}
                  <div class="dropdown-group-label" role="presentation">{group.label}</div>
                  {#each group.options as option (option.key)}
                    <button
                      type="button"
                      role="option"
                      aria-selected={activeAsrOptionKey === option.key}
                      class="option-row"
                      data-selected={activeAsrOptionKey === option.key}
                      onclick={() => selectAsrOption(option)}
                    >
                      <div class="opt-main">
                        <span class="opt-name">{option.label}</span>
                        <span class="opt-right">
                          {#if option.badge}
                            <span
                              class={option.badgeTone === 'ok'
                                ? 'pill-ok'
                                : option.badgeTone === 'live'
                                  ? 'pill-live'
                                  : 'pill-size'}
                            >
                              {option.badge}
                            </span>
                          {/if}
                        </span>
                      </div>
                      <div class="opt-desc">
                        {#if option.code}
                          <code>{option.code}</code>{option.description ? ` — ${option.description}` : ''}
                        {:else}
                          {option.description}
                        {/if}
                      </div>
                    </button>
                  {/each}
                {/each}
              {/if}
            </div>
          </div>
        {/if}
      </div>
    </div>

    {#if provider === 'local'}
      {#if activeVariant && activeVariant.id !== 'custom'}
        <div class="quant-field">
          <div class="quant-head">
            <span>Quantization</span>
            <span class="style-val">
              {activeVariant.label} · {downloadedSize ? formatBytes(downloadedSize) : activeVariant.sizeLabel}
            </span>
          </div>
          {#if selectedModel.variants.length > 1 && selectedModel.isCustom}
            <select
              aria-label="Quantization"
              value={activeVariant.id}
              disabled={isBusy || deleting}
              onchange={(e) => (selectedQuantId = e.currentTarget.value)}
            >
              {#each selectedModel.variants as variant (variant.id)}
                <option value={variant.id}>{variant.filename} · {variant.sizeLabel}</option>
              {/each}
            </select>
          {:else if selectedModel.variants.length > 1}
            <input
              type="range"
              aria-label="Quantization"
              aria-valuetext={activeVariant.label}
              min="0"
              max={selectedModel.variants.length - 1}
              step="1"
              value={selectedVariantIndex}
              disabled={isBusy || deleting}
              oninput={(e) => {
                const chosen = selectedModel.variants[Number(e.currentTarget.value)];
                if (chosen) selectedQuantId = chosen.id;
              }}
            />
            <div class="quant-scale">
              <span>Smallest ({selectedModel.variants[0]!.label})</span>
              <span>Largest ({selectedModel.variants[selectedModel.variants.length - 1]!.label})</span>
            </div>
          {/if}
        </div>
      {/if}

      {#if quantizations[selectedModel.id]?.error}
        <div class="cache-row">
          <span class="hint" role="status">Couldn’t load quantizations. {quantizations[selectedModel.id]?.error}</span>
          <button class="secondary-btn" onclick={() => loadQuantizations(selectedModel)}>Retry</button>
        </div>
      {:else if !activeVariant}
        <span class="hint" role="status">Loading quantizations from Hugging Face…</span>
      {/if}

      <div class="cache-row">
        {#if serverHealth !== 'online'}
          <span class="hint">Start native server to manage models</span>
        {:else if downloadedSize}
          <span class="hint">On disk · {formatBytes(downloadedSize)}</span>
          <button
            class="secondary-btn danger"
            disabled={isBusy || deleting}
            onclick={() => handleDelete()}
          >
            {deletingFilename === modelSource?.filename ? 'Deleting...' : 'Delete'}
          </button>
        {:else if activeVariant}
          <span class="hint">
            Auto-downloads on start{activeVariant.id !== 'custom' ? ` (${activeVariant.sizeLabel})` : ''}
          </span>
        {/if}
      </div>
    {:else}
      {#if serverHealth !== 'online'}
        <span class="hint">Start the native server to use {activeCloudProvider?.label}.</span>
      {/if}

      {#if !hasActiveCloudKey}
        <div class="api-key-callout">
          <div class="callout-title">{activeCloudProvider?.label} API Key Required</div>
          <p class="hint callout-text">
            Add your API key in Settings to transcribe tab audio with {activeCloudProvider?.label}.
          </p>
          <button
            type="button"
            class="secondary-btn"
            onclick={() => {
              openSections.cloudApi = true;
              switchTab('settings');
            }}
          >
            Open Settings
          </button>
        </div>
      {:else if provider === 'google' && googleModelsError}
        <small class="port-error">{googleModelsError}</small>
      {:else if provider === 'elevenlabs' && elevenLabsModelsError}
        <small class="port-error" role="status">{elevenLabsModelsError}</small>
      {/if}
    {/if}

    {#if !usesCloudEndpointing}
      <label class="field">
        <span>Speech Detection</span>
        <select
          value={enableVadEndpointing ? vadModel : 'disabled'}
          onchange={(e) => handleSpeechDetectionChange(e.currentTarget.value)}
          disabled={!settingsLoaded || isBusy || deleting}
        >
          <option value="disabled">Disabled</option>
          {#each VAD_MODELS as item (item.id)}
            <option value={item.id}>{item.label}</option>
          {/each}
        </select>
      </label>
    {/if}

    {#if enableVadEndpointing && supportsLocalEndpointing}
      <label class="field">
        <span>Endpoint Detection</span>
        <select
          value={endpointMechanism}
          onchange={(e) => handleEndpointMechanismChange(e.currentTarget.value)}
          disabled={!settingsLoaded || isBusy || deleting}
        >
          {#each ENDPOINT_MECHANISMS as item (item.id)}
            <option value={item.id}>{item.label}</option>
          {/each}
        </select>
      </label>
    {/if}

    {#if hasAsrModel && supportsSpokenLanguage}
      <label class="field">
        <span>Spoken Language</span>
        <select
          value={selectedLanguage}
          onchange={(e) => handleLanguageChange(e.currentTarget.value)}
          disabled={isBusy}
        >
          {#each LANGUAGES as lang (lang.code)}
            <option value={lang.code}>{lang.label}</option>
          {/each}
        </select>
      </label>
    {/if}

    <label class="field">
      <span>Diarization Model</span>
      <select
        value={diarizationModel}
        onchange={(e) => handleDiarizationModelChange(e.currentTarget.value)}
        disabled={deleting || isDownloading || (usesCloudEndpointing && statusState.status === 'loading')}
      >
        {#each DIARIZATION_MODELS as item (item.id)}
          <option value={item.id}>{item.label}</option>
        {/each}
      </select>
    </label>

    {#if hasAsrModel}
      <div class="field" bind:this={translationDropdownRef}>
        <span>Translation Model</span>
        <div class="dropdown">
          <button
            type="button"
            class="dropdown-trigger"
            aria-label={`Translation Model: ${selectedTranslationOption.label}`}
            aria-expanded={translationMenuOpen}
            disabled={isBusy || isTranslateOnlyAsr}
            onclick={toggleTranslationMenu}
          >
            <span class="trigger-label">{selectedTranslationOption.label}</span>
            <span class="trigger-meta">
              {#if selectedTranslationOption.badge}
                <span
                  class={selectedTranslationOption.badgeTone === 'ok'
                    ? 'pill-ok'
                    : selectedTranslationOption.badgeTone === 'live'
                      ? 'pill-live'
                      : 'pill-size'}
                >
                  {selectedTranslationOption.badge}
                </span>
              {/if}
              <span class="caret">{translationMenuOpen ? '▲' : '▼'}</span>
            </span>
          </button>

          {#if translationMenuOpen}
            <div class="dropdown-menu" role="listbox">
              <div class="dropdown-search">
                <input
                  type="text"
                  bind:value={translationModelSearch}
                  placeholder="Search translation models..."
                  aria-label="Search translation models"
                />
              </div>
              <div class="option-list">
                {#if filteredTranslationOptions.length === 0}
                  <div class="option-empty">No matching translation models.</div>
                {:else}
                  {#each filteredTranslationOptions as option (option.id)}
                    <button
                      type="button"
                      role="option"
                      aria-selected={effectiveTranslatorEngine === option.id}
                      class="option-row"
                      data-selected={effectiveTranslatorEngine === option.id}
                      onclick={() => selectTranslationOption(option)}
                    >
                      <div class="opt-main">
                        <span class="opt-name">{option.label}</span>
                        <span class="opt-right">
                          {#if option.badge}
                            <span
                              class={option.badgeTone === 'ok'
                                ? 'pill-ok'
                                : option.badgeTone === 'live'
                                  ? 'pill-live'
                                  : 'pill-size'}
                            >
                              {option.badge}
                            </span>
                          {/if}
                        </span>
                      </div>
                      <div class="opt-desc">{option.description}</div>
                    </button>
                  {/each}
                {/if}
              </div>
            </div>
          {/if}
        </div>
      </div>

      {#if effectiveTranslatorEngine === 'asr'}
        <label class="field">
          <span>Target Language</span>
          {#if provider === 'local'}
            <select value="en" disabled>
              <option value="en">English</option>
            </select>
          {:else}
            <select
              value={translatorTargetLanguage}
              onchange={(e) => handleTranslatorTargetLanguageChange(e.currentTarget.value)}
              disabled={isBusy}
            >
              {#each GOOGLE_TRANSLATE_ONLY_TARGETS as target (target.code)}
                <option value={target.code}>{target.label}</option>
              {/each}
            </select>
          {/if}
        </label>
      {:else if effectiveTranslatorEngine === 'hy-mt3'}
        <label class="field">
          <span>Target Language</span>
          <select
            value={translatorTargetLanguage}
            onchange={(e) => handleTranslatorTargetLanguageChange(e.currentTarget.value)}
            disabled={isBusy}
          >
            {#each GOOGLE_TRANSLATE_ONLY_TARGETS as target (target.code)}
              <option value={target.code}>{target.label}</option>
            {/each}
          </select>
        </label>
        <div class="cache-row">
          {#if serverHealth !== 'online'}
            <span class="hint">Start native server to manage Hy-MT3</span>
          {:else if hyMt3Ready && hyMt3Bytes !== null}
            <span class="hint">On disk · {formatBytes(hyMt3Bytes)}</span>
            <button
              type="button"
              class="secondary-btn danger"
              disabled={isBusy || deleting}
              onclick={handleDeleteTranslator}
            >
              {deletingFilename === 'hy-mt3-1.8b.gguf' ? 'Deleting...' : 'Delete'}
            </button>
          {:else}
            <span class="hint">
              {hyMt3Bytes !== null ? 'Runtime auto-downloads on start (~40 MB)' : 'Auto-downloads on start (~1.3 GB)'}
            </span>
          {/if}
        </div>
      {/if}
    {/if}
  {:else if activeTab === 'display'}
    <CollapsibleCard title="Features" bind:open={openSections.features}>
      <label class="toggle-row">
        <span>Show Furigana (振り仮名)</span>
        <input
          type="checkbox"
          checked={showFurigana}
          disabled={deleting || isDownloading}
          onchange={(e) => handleToggleFurigana(e.currentTarget.checked)}
        />
      </label>
    </CollapsibleCard>

    <CollapsibleCard title="Subtitle Style" bind:open={openSections.subtitleStyle}>
      <div class="style-panel">
        <div class="style-row">
          <span>Font Size</span>
          <span class="style-val">{subtitleStyle.fontSize}px</span>
        </div>
        <input
          type="range"
          min="14"
          max="56"
          step="1"
          value={subtitleStyle.fontSize}
          oninput={(e) => updateStyle({ fontSize: Number(e.currentTarget.value) })}
        />

        <div class="color-grid">
          <label class="color-field">
            <span>Text Color</span>
            <input
              type="color"
              value={subtitleStyle.textColor}
              oninput={(e) => updateStyle({ textColor: e.currentTarget.value })}
            />
          </label>
          <label class="color-field">
            <span>Background</span>
            <input
              type="color"
              value={subtitleStyle.bgColor}
              oninput={(e) => updateStyle({ bgColor: e.currentTarget.value })}
            />
          </label>
        </div>

        <div class="style-row">
          <span>Background Opacity</span>
          <span class="style-val">{subtitleStyle.bgOpacity}%</span>
        </div>
        <input
          type="range"
          min="0"
          max="100"
          step="5"
          value={subtitleStyle.bgOpacity}
          oninput={(e) => updateStyle({ bgOpacity: Number(e.currentTarget.value) })}
        />

        <label class="style-row">
          <span>Max Rows</span>
          <span class="style-num-wrap">
            <input
              type="text"
              inputmode="numeric"
              class="style-num-input"
              aria-label="Max Rows"
              value={subtitleStyle.maxLines}
              onchange={(e) => commitStyleInt('maxLines', e.currentTarget)}
              onkeydown={(e) => {
                if (e.key === 'Enter') {
                  commitStyleInt('maxLines', e.currentTarget);
                  e.currentTarget.blur();
                }
              }}
            />
          </span>
        </label>

        <label class="style-row">
          <span>Row Duration</span>
          <span class="style-num-wrap">
            <input
              type="text"
              inputmode="numeric"
              class="style-num-input"
              aria-label="Row Duration"
              value={subtitleStyle.lineExpireSec}
              onchange={(e) => commitStyleInt('lineExpireSec', e.currentTarget)}
              onkeydown={(e) => {
                if (e.key === 'Enter') {
                  commitStyleInt('lineExpireSec', e.currentTarget);
                  e.currentTarget.blur();
                }
              }}
            />
            <span class="style-unit">s</span>
          </span>
        </label>

        <div class="style-preview-wrap">
          <span
            class="style-sample"
            style={`font-size:${Math.min(28, subtitleStyle.fontSize)}px;color:${subtitleStyle.textColor};background:${hexToRgba(subtitleStyle.bgColor, subtitleStyle.bgOpacity)};`}
          >
            今日 楽しい！
          </span>
          <button type="button" class="secondary-btn" onclick={resetStyle}>Reset</button>
        </div>
      </div>
    </CollapsibleCard>
  {:else}
    <CollapsibleCard title="Server Connection" bind:open={openSections.serverConnection}>
      <div class="server-row">
        <span class="server-pill" data-health={serverHealth}>
          {#if serverHealth === 'online'}
            Online on {activeServerUrl}
          {:else if serverHealth === 'checking'}
            Checking {activeServerUrl}...
          {:else}
            Offline on {activeServerUrl}
          {/if}
        </span>
        <button type="button" class="secondary-btn" onclick={() => pingServer()} disabled={isBusy}>
          Test
        </button>
      </div>

      <label class="field">
        <span>Listen Port</span>
        <div class="port-input-wrap">
          <span class="port-prefix">ws://127.0.0.1:</span>
          <input
            type="number"
            min="1"
            max="65535"
            inputmode="numeric"
            bind:value={portInput}
            disabled={isBusy || deleting}
            oninput={() => {
              portError = null;
              portSavedMsg = '';
            }}
            onkeydown={(e) => e.key === 'Enter' && applyPort(portInput)}
          />
        </div>
      </label>

      <div class="port-actions">
        <button
          type="button"
          class="secondary-btn"
          disabled={isBusy || deleting}
          onclick={() => applyPort(portInput)}
        >
          Apply Port
        </button>
        <button
          type="button"
          class="secondary-btn"
          disabled={isBusy || deleting || activePort === DEFAULT_SERVER_PORT}
          onclick={resetPort}
        >
          Reset ({DEFAULT_SERVER_PORT})
        </button>
        {#if portSavedMsg}
          <span class="pill-ok">{portSavedMsg}</span>
        {/if}
      </div>

      {#if portError}
        <small class="port-error">{portError}</small>
      {/if}

      {#if activePort === DEFAULT_SERVER_PORT}
        <small class="hint">Default port ({DEFAULT_SERVER_PORT}).</small>
      {:else}
        <small class="hint path-hint">
          Match this port in desktop app Settings (or launch with <code>LIVE_SUBTITLES_ADDR=127.0.0.1:{activePort}</code>).
        </small>
      {/if}
    </CollapsibleCard>

    <CollapsibleCard
      title="Cloud Provider"
      bind:open={openSections.cloudApi}
    >
      <label class="field">
        <span>Cloud Provider</span>
        <select
          value={settingsProvider}
          disabled={!settingsLoaded || apiKeyPending}
          onchange={(e) => selectSettingsProvider(e.currentTarget.value as CloudProvider)}
        >
          {#each CLOUD_PROVIDERS as option (option.id)}
            <option value={option.id}>{option.label}</option>
          {/each}
        </select>
      </label>

      <label class="field">
        <span>API Key</span>
        <div class="api-key-row">
          <input
            type={showApiKey ? 'text' : 'password'}
            bind:value={apiKeyInput}
            placeholder={settingsKey ? 'API key saved' : 'Enter API key'}
            autocomplete="off"
            spellcheck="false"
            disabled={!settingsLoaded || isBusy || deleting || apiKeyPending}
            oninput={() => {
              apiKeyStatus = '';
              apiKeyError = '';
            }}
            onkeydown={(e) => e.key === 'Enter' && updateApiKey()}
          />
          <button
            type="button"
            class="secondary-btn"
            onclick={() => (showApiKey = !showApiKey)}
          >
            {showApiKey ? 'Hide' : 'Show'}
          </button>
        </div>
      </label>

      <div class="port-actions api-key-actions">
        <button
          type="button"
          class="secondary-btn"
          disabled={!settingsLoaded || isBusy || deleting || apiKeyPending || !apiKeyInput.trim()}
          onclick={handleTestConnection}
        >
          {testingApiKey ? 'Testing…' : 'Test Connection'}
        </button>
        <button
          type="button"
          class="secondary-btn"
          disabled={isBusy || deleting || apiKeyPending || !apiKeyInput.trim()}
          onclick={() => updateApiKey()}
        >
          {savingApiKey ? 'Saving…' : settingsProvider === 'google' ? 'Save & Fetch Models' : 'Save Key'}
        </button>
        <button
          type="button"
          class="secondary-btn danger"
          disabled={isBusy || deleting || apiKeyPending || (!settingsKey && !apiKeyInput.trim())}
          onclick={() => updateApiKey(true)}
        >
          Clear
        </button>
      </div>

      {#if apiKeyError}
        <small class="port-error" role="alert">{apiKeyError}</small>
      {:else if apiKeyStatus}
        <small class="hint" role="status">{apiKeyStatus}</small>
      {/if}
      {#if settingsProvider === 'google' && googleModelsError}
        <small class="port-error">{googleModelsError}</small>
      {/if}

      <small class="hint">
        <a
          class="ext-link"
          href={apiKeyLinks[settingsProvider]}
          target="_blank"
          rel="noreferrer"
        >
          Get an API key
        </a>
        Keys are stored locally. Cloud providers receive tab audio during capture.
      </small>
    </CollapsibleCard>

    <CollapsibleCard
      title="Model Runners"
      meta={runnersMeta}
      bind:open={openSections.modelRunners}
    >
      {#if serverHealth !== 'online'}
        <span class="hint">Start native server to view or manage model runners.</span>
      {:else if runners.length === 0}
        <span class="hint">Rebuild and restart the native server to manage model runners.</span>
      {:else}
        <div class="downloaded-list">
          {#each runners as runner (runner.id)}
            {@const chosenBackend = selectedRunnerBackends[runner.id] ?? 'auto'}
            {@const installActionLabel = !runner.installed
              ? 'Install'
              : chosenBackend !== 'auto' && chosenBackend !== runner.activeBackend
                ? 'Switch'
                : 'Update'}
            <div class="runner-row">
              <div class="downloaded-row">
                <div class="downloaded-info">
                  <span class="downloaded-name" title={runner.id}>{runner.label}</span>
                  <span class="downloaded-sub">
                    {runner.roles.join(' · ')}
                    {#if runner.installed}
                      {#if runner.activeBackend}
                        · {formatRunnerBackendLabel(runner.activeBackend)}
                      {/if}
                      {#if runner.version}
                        · {runner.version}
                      {/if}
                      {#if typeof runner.bytes === 'number'}
                        · {formatBytes(runner.bytes)}
                      {/if}
                    {:else}
                      · Not installed
                    {/if}
                  </span>
                </div>
                {#if runner.bundled}
                  <span class="pill-ok">Bundled</span>
                {/if}
              </div>

              {#if !runner.bundled}
                <div class="runner-controls">
                  <select
                    class="runner-select"
                    aria-label={`${runner.label} backend`}
                    value={chosenBackend}
                    disabled={isBusy || deleting}
                    onchange={(e) => {
                      selectedRunnerBackends = {
                        ...selectedRunnerBackends,
                        [runner.id]: sanitizeRunnerBackend(e.currentTarget.value),
                      };
                    }}
                  >
                    {#each runner.supportedBackends as backend (backend)}
                      <option value={backend}>{formatRunnerBackendLabel(backend)}</option>
                    {/each}
                  </select>
                  <button
                    type="button"
                    class="secondary-btn"
                    disabled={isBusy || deleting}
                    onclick={() => handleInstallRunner(runner)}
                  >
                    {installActionLabel}
                  </button>
                  {#if runner.installed && runner.managed}
                    <button
                      type="button"
                      class="secondary-btn danger"
                      disabled={isBusy || deleting}
                      onclick={() => handleDeleteRunner(runner)}
                    >
                      {deletingFilename === `runner:${runner.id}` ? 'Deleting...' : 'Delete'}
                    </button>
                  {/if}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </CollapsibleCard>

    <CollapsibleCard
      title="Model List"
      meta={`${visibleModels.length} shown`}
      bind:open={openSections.modelList}
    >
      <div class="catalog-list">
        {#each BUILTIN_MODELS as model (model.id)}
          {@const isVisible = !hiddenModelIds.includes(model.id)}
          <label class="catalog-row">
            <div class="catalog-info">
              <span class="downloaded-name">{model.label}</span>
              <span class="catalog-desc">{model.description}</span>
            </div>
            <input
              type="checkbox"
              class="catalog-toggle"
              checked={isVisible}
              disabled={isBusy || deleting || savingCatalog || (isVisible && visibleModels.length <= 1)}
              onchange={(event) => {
                event.currentTarget.checked = isVisible;
                toggleBuiltinVisibility(model.id);
              }}
            />
          </label>
        {/each}
      </div>

      {#if customModels.length > 0}
        <div class="catalog-subhead">Custom Models</div>
        <div class="catalog-list">
          {#each customModels as custom (custom.id)}
            <div class="catalog-row">
              <div class="catalog-info">
                <span class="downloaded-name">{custom.label}</span>
                <span class="downloaded-sub">
                  {#if custom.variants}
                    {custom.repo} · {custom.variants.length} {custom.variants.length === 1 ? 'variant' : 'variants'}
                  {:else}
                    {custom.repo ? `${custom.repo} · ` : ''}{custom.filename}
                  {/if}
                </span>
              </div>
              <button
                type="button"
                class="secondary-btn danger"
                disabled={isBusy || deleting || savingCatalog}
                onclick={() => handleRemoveCustomModel(custom.id)}
              >
                Remove
              </button>
            </div>
          {/each}
        </div>
      {/if}

      <div class="catalog-subhead">Add Custom Model</div>
      <form class="catalog-form" aria-busy={checkingModel} onsubmit={handleCheckCustomModel}>
        <label class="hint" for="custom-model-url">Hugging Face model URL</label>
        <div class="catalog-url">
          <input
            id="custom-model-url"
            type="text"
            inputmode="url"
            autocomplete="off"
            spellcheck={false}
            bind:value={customModelUrl}
            placeholder="https://huggingface.co/owner/model"
            disabled={isBusy || deleting || savingCatalog}
            oninput={clearModelPreview}
          />
          <button
            type="submit"
            class="secondary-btn"
            disabled={isBusy || deleting || savingCatalog || checkingModel || !customModelUrl.trim()}
          >
            {checkingModel ? 'Checking…' : 'Check'}
          </button>
        </div>
        {#if modelCheckError}
          <small class="port-error" role="alert">{modelCheckError}</small>
        {/if}
      </form>

      {#if huggingFacePreview}
        <div class="catalog-preview">
          <strong>{huggingFacePreview.repo}</strong>
          <dl class="catalog-details">
            {#if huggingFacePreview.task}
              <dt>Task</dt><dd>{huggingFacePreview.task.replaceAll('-', ' ')}</dd>
            {/if}
            {#if huggingFacePreview.library}
              <dt>Library</dt><dd>{huggingFacePreview.library}</dd>
            {/if}
            {#if huggingFacePreview.license}
              <dt>License</dt><dd>{huggingFacePreview.license}</dd>
            {/if}
            {#if huggingFacePreview.languages.length}
              <dt>Languages</dt><dd>{huggingFacePreview.languages.join(', ')}</dd>
            {/if}
            {#if huggingFacePreview.parameters}
              <dt>Parameters</dt>
              <dd>{new Intl.NumberFormat(undefined, { notation: 'compact' }).format(huggingFacePreview.parameters)}</dd>
            {/if}
            {#if huggingFacePreview.formats.length}
              <dt>Weights</dt><dd>{huggingFacePreview.formats.join(', ')}</dd>
            {/if}
            <dt>Quantization / precision</dt>
            <dd>{huggingFacePreview.precisions.join(', ') || 'Not reported by Hugging Face'}</dd>
          </dl>

          {#if huggingFacePreview.variants.length}
            <ul class="catalog-list catalog-variants" aria-label="Quantization files">
              {#each huggingFacePreview.variants as variant (variant.id)}
                <li>
                  <span title={variant.filename}>{variant.filename}</span>
                  <small class="hint">{variant.label} · {variant.sizeLabel}</small>
                </li>
              {/each}
            </ul>
          {/if}
          {#if importUnavailable}
            <small class="hint">{importUnavailable}</small>
          {:else if addableVariants.length < huggingFacePreview.variants.length}
            <small class="hint">Files whose names are already used in the model list will be skipped.</small>
          {/if}
          <button
            type="button"
            class="secondary-btn"
            disabled={isBusy || deleting || savingCatalog || Boolean(importUnavailable)}
            onclick={handleAddHuggingFaceModel}
          >
            {savingCatalog ? 'Saving…' : 'Add to List'}
          </button>
        </div>
      {/if}

      <details class="catalog-local">
        <summary class="hint">Add a model by filename</summary>
        <form class="catalog-form" onsubmit={handleAddModelByFilename}>
          <input
            type="text"
            bind:value={newCustomFilename}
            aria-label="Model .bin filename"
            placeholder="ggml-large-v3-q8_0.bin"
            disabled={isBusy || deleting || savingCatalog}
          />
          {#if unlistedLocalFiles.length > 0}
            <div class="chips">
              {#each unlistedLocalFiles as file (file.filename)}
                <button
                  type="button"
                  class="chip"
                  data-selected={newCustomFilename.trim() === file.filename}
                  disabled={isBusy || deleting || savingCatalog}
                  onclick={() => (newCustomFilename = file.filename)}
                >
                  {file.filename} ({formatBytes(file.bytes)})
                </button>
              {/each}
            </div>
          {/if}
          <input
            type="text"
            bind:value={newCustomRepo}
            aria-label="Hugging Face repo (optional)"
            placeholder="Hugging Face repo (optional)"
            disabled={isBusy || deleting || savingCatalog}
          />
          <input
            type="text"
            bind:value={newCustomLabel}
            aria-label="Display name (optional)"
            placeholder="Display name (optional)"
            disabled={isBusy || deleting || savingCatalog}
          />
          <input
            type="text"
            bind:value={newCustomDesc}
            aria-label="Description (optional)"
            placeholder="Description (optional)"
            disabled={isBusy || deleting || savingCatalog}
          />
          <div>
            <button
              type="submit"
              class="secondary-btn"
              disabled={isBusy || deleting || savingCatalog || !newCustomFilename.trim()}
            >
              Add model
            </button>
          </div>
        </form>
      </details>
      {#if catalogError}
        <small class="port-error" role="alert">{catalogError}</small>
      {/if}
    </CollapsibleCard>

    <CollapsibleCard
      title="Downloaded Models"
      meta={downloadedModelsMeta}
      bind:open={openSections.downloadedModels}
    >
      {#if serverHealth !== 'online'}
        <span class="hint">Start native server to view or delete downloaded models.</span>
      {:else if localFileList.length === 0}
        <span class="hint">No models downloaded yet.</span>
      {:else}
        <div class="downloaded-list">
          {#each localFileList as file (file.filename)}
            {@const presetLabel = filenameLabelMap.get(file.filename)}
            <div class="downloaded-row">
              <div class="downloaded-info">
                <span class="downloaded-name" title={file.filename}>
                  {presetLabel ?? file.filename}
                </span>
                <span class="downloaded-sub">
                  {#if presetLabel}
                    {file.filename} · {formatBytes(file.bytes)}
                  {:else}
                    {formatBytes(file.bytes)}
                  {/if}
                </span>
              </div>
              <button
                type="button"
                class="secondary-btn danger"
                disabled={isBusy || deleting}
                onclick={() => handleDelete(file.filename)}
              >
                {deletingFilename === file.filename ? 'Deleting...' : 'Delete'}
              </button>
            </div>
          {/each}
        </div>
      {/if}

      {#if nativeCacheDir}
        <small class="hint path-hint">Folder: {nativeCacheDir}</small>
      {/if}
    </CollapsibleCard>
  {/if}

  {#if showProgress}
    <div class="progress-wrap">
      <div class="progress-bar-row">
        <div class="progress-bar">
          <div
            class="progress-fill"
            style={`width: ${activeProgress ?? 15}%`}
          ></div>
        </div>
        {#if isDownloading}
          <button
            type="button"
            class="secondary-btn danger cancel-dl-btn"
            onclick={handleCancelDownload}
          >
            Cancel
          </button>
        {/if}
      </div>
      <div class="progress-text">
        <span class="progress-label">{activeProgressLabel || 'Preparing...'}</span>
        {#if activeSpeedLabel || activeProgress !== null}
          <span class="progress-meta">
            {#if activeSpeedLabel}
              <span class="progress-speed">{activeSpeedLabel}</span>
            {/if}
            {#if activeProgress !== null}
              <span>{activeProgress}%</span>
            {/if}
          </span>
        {/if}
      </div>
    </div>
  {/if}

  {#if displayError}
    <p class="error">{displayError}</p>
  {/if}

  <button
    class="action-btn"
    data-stop={isCapturingState}
    data-blocked={startBlocked}
    aria-disabled={startBlocked || deleting || isDownloading}
    disabled={deleting || isDownloading}
    onclick={isCapturingState ? handleStop : handleStart}
  >
    {statusState.status === 'loading'
      ? 'Cancel'
      : isCapturingState
        ? 'Stop Subtitles'
        : 'Start Subtitles on Active Tab'}
  </button>
</main>

<style>
  :global(body) {
    margin: 0;
    background: #111318;
    color: #eef1f6;
    font-family: system-ui, -apple-system, sans-serif;
  }

  .panel {
    width: 356px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    box-sizing: border-box;
  }

  .header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .title-wrap {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
  }

  h1 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }

  .version-tag {
    font-size: 11px;
    font-weight: 500;
    color: #8c95a6;
    font-variant-numeric: tabular-nums;
  }

  .badge {
    font-size: 11px;
    padding: 3px 8px;
    border-radius: 999px;
    background: #232734;
    color: #b4bccb;
  }

  .badge[data-status='listening'] {
    background: #163826;
    color: #6ee7a8;
  }

  .badge[data-status='loading'] {
    background: #352b14;
    color: #fcd34d;
  }

  .badge[data-status='error'] {
    background: #3c191d;
    color: #fda4af;
  }

  .tab-bar {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 4px;
    padding: 3px;
    border-radius: 7px;
    border: 1px solid #252b3b;
    background: #151821;
  }

  .tab-btn {
    padding: 6px 8px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: #9ba3b4;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .tab-btn[data-active='true'] {
    background: #233049;
    color: #ffffff;
    font-weight: 600;
  }

  .downloaded-list {
    max-height: 210px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .downloaded-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 6px;
    border: 1px solid #222838;
    background: #11151d;
  }

  .runner-row {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 6px 8px;
    border-radius: 6px;
    border: 1px solid #222838;
    background: #11151d;
  }

  .runner-row .downloaded-row {
    padding: 0;
    border: none;
    background: transparent;
  }

  .runner-controls {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .runner-select {
    flex: 1;
    min-width: 0;
    padding: 4px 7px;
    font-size: 11px;
  }

  .downloaded-info {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .downloaded-name {
    font-size: 11px;
    font-weight: 500;
    color: #e2e8f0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .downloaded-sub {
    font-size: 10px;
    color: #8c95a6;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .server-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .server-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 500;
    color: #8c95a6;
    line-height: 1.3;
  }

  .server-dot {
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: #8c95a6;
    flex-shrink: 0;
  }

  .server-pill[data-health='online'] {
    color: #6ee7a8;
  }

  .server-pill[data-health='online'] .server-dot {
    background: #4ade80;
  }

  .server-pill[data-health='offline'] {
    color: #fca5a5;
  }

  .server-pill[data-health='offline'] .server-dot {
    background: #f87171;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: #b4bccb;
  }

  .dropdown {
    position: relative;
  }

  .dropdown-trigger {
    width: 100%;
    padding: 7px 9px;
    border-radius: 6px;
    border: 1px solid #2b3140;
    background: #181b22;
    color: #eef1f6;
    font-size: 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    cursor: pointer;
    text-align: left;
  }

  .dropdown-trigger:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .trigger-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .trigger-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .caret {
    font-size: 9px;
    color: #8c95a6;
  }

  .dropdown-menu {
    margin-top: 4px;
    border-radius: 7px;
    border: 1px solid #30384c;
    background: #141821;
    overflow: hidden;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
  }

  .option-list {
    max-height: 236px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
  }

  .option-row {
    width: 100%;
    padding: 7px 9px;
    border: none;
    border-bottom: 1px solid #1e2330;
    background: transparent;
    color: #dbe2f0;
    font-size: 11px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 2px;
    text-align: left;
    cursor: pointer;
  }

  .option-row:hover {
    background: #1d2434;
  }

  .option-row[data-selected='true'] {
    background: #233049;
    color: #ffffff;
    font-weight: 600;
  }

  .opt-main {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .opt-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .opt-right {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .opt-desc {
    font-size: 10px;
    font-weight: 400;
    color: #94a3b8;
    line-height: 1.3;
  }

  .pill-ok {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 999px;
    background: #163826;
    color: #6ee7a8;
  }

  .pill-size {
    font-size: 10px;
    color: #8c95a6;
  }

  .quant-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 8px 9px;
    border-radius: 6px;
    border: 1px solid #252b3b;
    background: #151821;
  }

  .quant-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    color: #b4bccb;
  }

  .quant-field input[type='range'] {
    width: 100%;
    margin: 0;
    accent-color: #3b82f6;
    cursor: pointer;
  }

  .quant-field input[type='range']:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .quant-scale {
    display: flex;
    justify-content: space-between;
    font-size: 10px;
    color: #8c95a6;
  }

  .catalog-list {
    max-height: 185px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .catalog-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 6px;
    border: 1px solid #222838;
    background: #11151d;
    cursor: pointer;
  }

  .catalog-info {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .catalog-desc {
    font-size: 10px;
    color: #8c95a6;
    line-height: 1.3;
  }

  .catalog-toggle {
    width: 15px;
    height: 15px;
    flex-shrink: 0;
    accent-color: #3b82f6;
    cursor: pointer;
  }

  .catalog-subhead {
    font-size: 10px;
    font-weight: 600;
    color: #93c5fd;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    margin-top: 2px;
  }

  .catalog-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .catalog-url {
    display: flex;
    gap: 6px;
  }

  .catalog-url button {
    flex: none;
  }

  .catalog-preview {
    display: grid;
    justify-items: start;
    gap: 6px;
    padding: 8px;
    border: 1px solid #222838;
    border-radius: 6px;
    background: #11151d;
    font-size: 11px;
    overflow-wrap: anywhere;
  }

  .catalog-details {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 3px 8px;
    margin: 0;
  }

  .catalog-details dt {
    color: #8c95a6;
  }

  .catalog-details dd {
    margin: 0;
  }

  .catalog-variants {
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .catalog-variants li {
    display: grid;
  }

  .catalog-local summary {
    cursor: pointer;
  }

  .catalog-local form {
    margin-top: 6px;
  }

  select,
  input[type='text'],
  input[type='password'] {
    width: 100%;
    padding: 7px 9px;
    border-radius: 6px;
    border: 1px solid #2b3140;
    background: #181b22;
    color: #eef1f6;
    font-size: 12px;
    box-sizing: border-box;
  }

  select:disabled,
  input[type='text']:disabled,
  input[type='password']:disabled {
    opacity: 0.6;
  }

  .api-key-callout {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 7px;
    padding: 10px 11px;
    border-radius: 7px;
    border: 1px solid #2b3347;
    background: #151923;
  }

  .callout-title {
    font-size: 12px;
    font-weight: 600;
    color: #e2e8f0;
  }

  .callout-text {
    margin: 0;
  }

  .api-key-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .dropdown-search {
    padding: 6px;
    border-bottom: 1px solid #1e2330;
    background: #11151d;
  }

  .dropdown-group-label {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 5px 9px 4px;
    border-bottom: 1px solid #1e2330;
    background: #11151d;
    font-size: 10px;
    font-weight: 600;
    color: #93c5fd;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .option-empty {
    padding: 12px 9px;
    text-align: center;
    font-size: 11px;
    color: #8c95a6;
  }

  .pill-live {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 999px;
    background: #1d2d4a;
    color: #93c5fd;
  }

  .ext-link {
    color: #93c5fd;
    text-decoration: none;
  }

  .ext-link:hover {
    text-decoration: underline;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .chip {
    padding: 3px 7px;
    border-radius: 5px;
    border: 1px solid #2b3140;
    background: #161a22;
    color: #cbd5e1;
    font-size: 10px;
    cursor: pointer;
  }

  .chip[data-selected='true'] {
    border-color: #60a5fa;
    background: #22304a;
    color: #fff;
  }

  .hint {
    color: #8c95a6;
    font-size: 11px;
    line-height: 1.3;
  }

  .toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
    color: #b4bccb;
    cursor: pointer;
  }

  .toggle-row input[type='checkbox'] {
    width: 15px;
    height: 15px;
    accent-color: #3b82f6;
    cursor: pointer;
  }

  .style-panel {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .port-input-wrap {
    display: flex;
    align-items: center;
    border: 1px solid #2b3140;
    border-radius: 6px;
    background: #181b22;
    overflow: hidden;
  }

  .port-prefix {
    padding: 7px 6px 7px 9px;
    font-family: ui-monospace, SFMono-Regular, monospace;
    font-size: 11px;
    color: #8c95a6;
    background: #14171f;
    border-right: 1px solid #252b3b;
    white-space: nowrap;
  }

  .port-input-wrap input[type='number'] {
    width: 100%;
    padding: 7px 9px;
    border: none;
    background: transparent;
    color: #eef1f6;
    font-family: ui-monospace, SFMono-Regular, monospace;
    font-size: 12px;
    box-sizing: border-box;
    outline: none;
  }

  .port-input-wrap input[type='number']:disabled {
    opacity: 0.6;
  }

  .port-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .api-key-actions {
    flex-wrap: wrap;
  }

  .port-error {
    color: #fca5a5;
    font-size: 11px;
  }

  code {
    font-family: ui-monospace, SFMono-Regular, monospace;
    font-size: 10px;
    color: #cbd5e1;
  }

  .style-panel input[type='range'] {
    width: 100%;
    margin: 0;
    accent-color: #3b82f6;
    cursor: pointer;
  }

  .style-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    color: #b4bccb;
  }

  .style-val {
    color: #93c5fd;
    font-variant-numeric: tabular-nums;
  }

  .style-num-wrap {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 7px;
    border: 1px solid #2b3140;
    border-radius: 6px;
    background: #181b22;
  }

  .style-num-wrap:focus-within {
    border-color: #60a5fa;
  }

  .style-num-wrap input[type='text'].style-num-input {
    width: 28px;
    padding: 0;
    border: none;
    border-radius: 0;
    background: transparent;
    color: #eef1f6;
    font-size: 11px;
    text-align: right;
    font-variant-numeric: tabular-nums;
    outline: none;
  }

  .style-unit {
    font-size: 11px;
    color: #8c95a6;
  }

  .color-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .color-field {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 4px 7px;
    border: 1px solid #2b3140;
    border-radius: 6px;
    background: #181b22;
    font-size: 11px;
    color: #b4bccb;
    cursor: pointer;
  }

  .color-field input[type='color'] {
    width: 24px;
    height: 20px;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
  }

  .style-preview-wrap {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-top: 2px;
  }

  .style-sample {
    padding: 4px 10px;
    border-radius: 6px;
    font-weight: 600;
    line-height: 1.3;
    text-shadow: 0 1px 3px rgba(0, 0, 0, 0.9);
  }

  .path-hint {
    word-break: break-all;
  }

  .cache-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .secondary-btn {
    flex-shrink: 0;
    padding: 4px 9px;
    border-radius: 5px;
    border: 1px solid #2b3140;
    background: #1b202b;
    color: #dbe2f0;
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
  }

  .secondary-btn.danger {
    border-color: #5b262d;
    color: #fda4af;
  }

  .secondary-btn:disabled,
  .action-btn:disabled,
  .action-btn[data-blocked='true'] {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .progress-wrap {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .progress-bar-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .progress-bar {
    flex: 1;
    height: 6px;
    background: #232734;
    border-radius: 999px;
    overflow: hidden;
  }

  .cancel-dl-btn {
    padding: 2px 7px;
    font-size: 10px;
  }

  .progress-fill {
    height: 100%;
    background: #60a5fa;
    transition: width 0.2s ease;
  }

  .progress-text {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: 11px;
    color: #9ba3b4;
  }

  .progress-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .progress-meta {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }

  .progress-speed {
    color: #93c5fd;
  }

  .error {
    margin: 0;
    padding: 8px 10px;
    border-radius: 6px;
    background: #3c191d;
    color: #fecdd3;
    font-size: 12px;
    line-height: 1.35;
  }

  .action-btn {
    width: 100%;
    padding: 9px 12px;
    border: none;
    border-radius: 7px;
    background: #3b82f6;
    color: #fff;
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }

  .action-btn[data-stop='true'] {
    background: #dc2626;
  }
</style>
